use crate::commands::Editor;
use crate::{canvas::*, model::*};
use windows::{
    Foundation::{Numerics::*, Size},
    Graphics::DirectX::*,
    UI::{
        Composition::{Desktop::*, *},
        ViewManagement::UISettings,
    },
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::*,
            Direct3D11::*,
            DirectWrite::*,
            Dxgi::*,
        },
        System::WinRT::Composition::*,
    },
    core::*,
};
fn color(v: u32, a: f32) -> D2D1_COLOR_F {
    let ch = |s: u32| ((v >> s) & 255) as f32 / 255.;
    D2D1_COLOR_F {
        r: ch(16),
        g: ch(8),
        b: ch(0),
        a,
    }
}
fn pt((x, y): P) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}
fn rect((left, top): P, (w, h): P) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right: left + w,
        bottom: top + h,
    }
}
fn device(driver: D3D_DRIVER_TYPE) -> Result<ID2D1Device> {
    unsafe {
        let mut d = None;
        D3D11CreateDevice(
            None,
            driver,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut d),
            None,
            None,
        )
        .inspect_err(|e| eprintln!("D3D11CreateDevice {driver:?}: {e:?}"))?;
        D2D1CreateDevice(&d.unwrap().cast::<IDXGIDevice>()?, None)
    }
}
struct Layer {
    visual: SpriteVisual,
    surface: ICompositionDrawingSurfaceInterop,
    size: SIZE,
}
impl Layer {
    fn new(c: &Compositor, g: &CompositionGraphicsDevice, root: &ContainerVisual) -> Result<Self> {
        let visual = c.CreateSpriteVisual()?;
        let s = g.CreateDrawingSurface(
            Size {
                Width: 1.,
                Height: 1.,
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        visual.SetBrush(&c.CreateSurfaceBrushWithSurface(&s)?)?;
        root.Children()?.InsertAtTop(&visual)?;
        Ok(Self {
            visual,
            surface: s.cast()?,
            size: SIZE { cx: 1, cy: 1 },
        })
    }
    fn paint(
        &mut self,
        size: P,
        d: f32,
        f: impl FnOnce(&ID2D1DeviceContext) -> Result<()>,
    ) -> Result<()> {
        unsafe {
            let pixels = SIZE {
                cx: (size.0 * d).round() as i32,
                cy: (size.1 * d).round() as i32,
            };
            if pixels != self.size {
                self.surface.Resize(pixels)?;
                self.visual.SetSize(Vector2 {
                    X: pixels.cx as f32,
                    Y: pixels.cy as f32,
                })?;
                self.size = pixels
            }
            let mut o = POINT::default();
            let dc: ID2D1DeviceContext = self
                .surface
                .BeginDraw(None, &mut o)
                .inspect_err(|e| eprintln!("Composition BeginDraw: {e:?}"))?;
            dc.SetDpi(96. * d, 96. * d);
            dc.SetTransform(&Matrix3x2 {
                M11: 1.,
                M22: 1.,
                M31: o.x as f32 / d,
                M32: o.y as f32 / d,
                ..Default::default()
            });
            dc.Clear(None);
            let result = f(&dc);
            self.surface
                .EndDraw()
                .inspect_err(|e| eprintln!("Composition EndDraw: {e:?}"))?;
            result
        }
    }
}
pub struct Renderer {
    scratch: Option<ID2D1BitmapRenderTarget>,
    pub backend: &'static str,
    pub glass: bool,
    _target: DesktopWindowTarget,
    _graphics: CompositionGraphicsDevice,
    bg: Layer,
    graph: Layer,
    bar: Layer,
    clip: CompositionRoundedRectangleGeometry,
    fonts: Vec<IDWriteTextFormat>,
    pub light: bool,
    pub dirty: bool,
    last: Option<(P, f32)>,
}
impl Renderer {
    pub fn new(hwnd: HWND) -> Result<Self> {
        unsafe {
            let mut backend = "hardware";
            let dev = if std::env::args().any(|a| a == "--warp") {
                backend = "warp";
                device(D3D_DRIVER_TYPE_WARP)?
            } else {
                device(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| {
                    backend = "warp";
                    device(D3D_DRIVER_TYPE_WARP)
                })?
            };
            let c = Compositor::new()?;
            let target = c
                .cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(hwnd, false)
                .inspect_err(|e| eprintln!("CreateDesktopWindowTarget: {e:?}"))?;
            let root = c.CreateContainerVisual()?;
            target.SetRoot(&root)?;
            let g = c
                .cast::<ICompositorInterop>()?
                .CreateGraphicsDevice(&dev)
                .inspect_err(|e| eprintln!("CreateGraphicsDevice: {e:?}"))?;
            let bg = Layer::new(&c, &g, &root)?;
            let graph = Layer::new(&c, &g, &root)?;
            let bar = Layer::new(&c, &g, &root)?;
            let clip = c.CreateRoundedRectangleGeometry()?;
            bar.visual
                .SetClip(&c.CreateGeometricClipWithGeometry(&clip)?)?;
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut fonts = vec![];
            for (size, weight) in [
                (12., DWRITE_FONT_WEIGHT_SEMI_BOLD),
                (17., DWRITE_FONT_WEIGHT_SEMI_BOLD),
                (14., DWRITE_FONT_WEIGHT_NORMAL),
                (15., DWRITE_FONT_WEIGHT_SEMI_BOLD),
                (26., DWRITE_FONT_WEIGHT_SEMI_BOLD),
                (20., DWRITE_FONT_WEIGHT_SEMI_BOLD),
            ] {
                fonts.push(factory.CreateTextFormat(
                    w!("Segoe UI"),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("ru-RU"),
                )?)
            }
            Ok(Self {
                scratch: None,
                backend,
                glass: false,
                _target: target,
                _graphics: g,
                bg,
                graph,
                bar,
                clip,
                fonts,
                light: std::env::args().any(|a| a == "--light"),
                dirty: false,
                last: None,
            })
        }
    }
    pub fn theme(&mut self) {
        self.light = !self.light;
        self.last = None;
    }
    pub fn draw(&mut self, editor: &Editor, c: &Camera, size: P, d: f32) -> Result<()> {
        unsafe {
            let light = self.light;
            let ink = |dark, pale| if light { pale } else { dark };
            let (x, y) = panel(workspace(size, editor.inspector()));
            if self.last != Some((size, d)) {
                self.scratch = None;
                self.bg.paint(size, d, |dc| {
                    let rt: &ID2D1RenderTarget = dc;
                    let stops = rt.CreateGradientStopCollection(
                        &[
                            (0., ink(0x192743, 0xe0edff)),
                            (0.52, ink(0x10121f, 0xf5f6fc)),
                            (1., ink(0x281e41, 0xebe4ff)),
                        ]
                        .map(|(position, v)| D2D1_GRADIENT_STOP {
                            position,
                            color: color(v, 1.),
                        }),
                        D2D1_GAMMA_2_2,
                        D2D1_EXTEND_MODE_CLAMP,
                    )?;
                    let b = rt.CreateLinearGradientBrush(
                        &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                            startPoint: pt((0., 0.)),
                            endPoint: pt(size),
                        },
                        None,
                        &stops,
                    )?;
                    rt.FillRectangle(&rect((0., 0.), size), &b);
                    Ok(())
                })?;
                self.clip.SetSize(Vector2 {
                    X: PANEL.0 * d,
                    Y: PANEL.1 * d,
                })?;
                self.clip.SetCornerRadius(Vector2 {
                    X: 24. * d,
                    Y: 24. * d,
                })?;
                self.last = Some((size, d))
            }
            self.bar.visual.SetOffset(Vector3 {
                X: x * d,
                Y: y * d,
                Z: 0.,
            })?;
            let mut bitmap = None;
            let glass = !std::env::args().any(|a| a == "--solid")
                && UISettings::new()
                    .and_then(|u| u.AdvancedEffectsEnabled())
                    .unwrap_or(false);
            self.glass = glass;
            self.graph.paint(size, d, |dc| {
                let rt: &ID2D1RenderTarget = dc;
                if !glass {
                    scene(rt, editor, c, size, &self.fonts, light)?;
                    return overlay(rt, editor, size, &self.fonts, light, self.dirty, None);
                }
                // Sample this frame's graph for the panel without reading back GPU pixels.
                if self.scratch.is_none() {
                    self.scratch = match rt.CreateCompatibleRenderTarget(
                        Some(&D2D_SIZE_F {
                            width: size.0,
                            height: size.1,
                        }),
                        None,
                        None,
                        D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE,
                    ) {
                        Ok(tmp) => Some(tmp),
                        Err(e) => {
                            eprintln!("CreateCompatibleRenderTarget: {e:?}");
                            scene(rt, editor, c, size, &self.fonts, light)?;
                            return overlay(rt, editor, size, &self.fonts, light, self.dirty, None);
                        }
                    };
                }
                let tmp = self.scratch.as_ref().unwrap();
                tmp.BeginDraw();
                tmp.Clear(None);
                let result = scene(tmp, editor, c, size, &self.fonts, light);
                tmp.EndDraw(None, None)?;
                result?;
                let b = tmp.GetBitmap()?;
                rt.DrawBitmap(&b, None, 1., D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                let backdrop = dc
                    .CreateEffect(&CLSID_D2D1GaussianBlur)
                    .and_then(|effect| {
                        effect.SetInput(0, &b, true);
                        dc.CreateImageBrush(
                            &effect.GetOutput()?,
                            &D2D1_IMAGE_BRUSH_PROPERTIES {
                                sourceRectangle: rect((0., 0.), size),
                                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                                interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
                            },
                            None,
                        )
                    })
                    .inspect_err(|e| eprintln!("Backdrop brush: {e:?}"))
                    .ok();
                bitmap = Some(b);
                overlay(
                    rt,
                    editor,
                    size,
                    &self.fonts,
                    light,
                    self.dirty,
                    backdrop.as_ref(),
                )
            })?;
            self.bar.paint(PANEL, d, |dc| {
                let mut alpha: f32 = 1.;
                if let Some(b) = bitmap {
                    let blur = dc.CreateEffect(&CLSID_D2D1GaussianBlur).and_then(|e| {
                        e.SetInput(0, &b, true);
                        e.GetOutput()
                    });
                    match blur {
                        Ok(image) => {
                            dc.DrawImage(
                                &image,
                                Some(&pt((0., 0.))),
                                Some(&rect((x, y), PANEL)),
                                D2D1_INTERPOLATION_MODE_LINEAR,
                                D2D1_COMPOSITE_MODE_SOURCE_OVER,
                            );
                            alpha = 0.76
                        }
                        Err(e) => eprintln!("GaussianBlur: {e:?}"),
                    }
                }
                let rt: &ID2D1RenderTarget = dc;
                let b = rt.CreateSolidColorBrush(
                    &color(ink(0x282941, 0xffffff), alpha.max(0.84)),
                    None,
                )?;
                rt.FillRectangle(&rect((0., 0.), PANEL), &b);
                b.SetColor(&color(ink(0xb9b5ff, 0x7067ab), 0.55));
                rt.DrawRoundedRectangle(
                    &rounded_rect((0.7, 0.7), (PANEL.0 - 1.4, PANEL.1 - 1.4), 25.),
                    &b,
                    1.,
                    None,
                );
                let mut left = 0.;
                for (action, width, name) in DOCK {
                    let percent = format!("{:.0}%", c.z * 100.);
                    let title = if action == Tool::Reset {
                        &percent
                    } else {
                        name
                    };
                    let (pad, font) = match action {
                        Tool::Add => (16., 1),
                        Tool::Search => (10., 3),
                        Tool::Minus | Tool::Plus => (12., 1),
                        Tool::Reset => (if c.z >= 1. { 12. } else { 16. }, 0),
                        Tool::Fit => (13., 3),
                        _ => (5., 2),
                    };
                    if action == Tool::Add {
                        b.SetColor(&color(ink(0xb5a6ff, 0x5943ce), 1.));
                        rt.FillRoundedRectangle(&rounded_rect((7., 7.), (38., 38.), 19.), &b)
                    }
                    if matches!(action, Tool::Minus | Tool::Fit | Tool::Theme) {
                        b.SetColor(&color(ink(0xc5baff, 0x524989), 0.25));
                        rt.DrawLine(pt((left, 15.)), pt((left, 37.)), &b, 1., None)
                    }
                    b.SetColor(&color(
                        if action == Tool::Add {
                            ink(0x19142f, 0xffffff)
                        } else {
                            ink(0xf5f3ff, 0x28234a)
                        },
                        1.,
                    ));
                    label(
                        rt,
                        &b,
                        &self.fonts[font],
                        title,
                        (left + pad, if font == 0 { 17. } else { 14. }),
                        (width - pad, 26.),
                    );
                    left += width;
                }
                Ok(())
            })
        }
    }
}
fn rounded_rect(p: P, s: P, r: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: rect(p, s),
        radiusX: r,
        radiusY: r,
    }
}
fn label(
    rt: &ID2D1RenderTarget,
    b: &ID2D1SolidColorBrush,
    font: &IDWriteTextFormat,
    s: &str,
    p: P,
    size: P,
) {
    unsafe {
        rt.DrawText(
            &s.encode_utf16().collect::<Vec<_>>(),
            font,
            &rect(p, size),
            b,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        )
    }
}
fn scene(
    rt: &ID2D1RenderTarget,
    editor: &Editor,
    c: &Camera,
    size: P,
    fonts: &[IDWriteTextFormat],
    light: bool,
) -> Result<()> {
    unsafe {
        let ink = |dark, pale| if light { pale } else { dark };
        let m = &editor.map;
        let mut transform = Matrix3x2::default();
        rt.GetTransform(&mut transform);
        let b = rt.CreateSolidColorBrush(&color(ink(0x9ca9db, 0x6578ae), 0.26), None)?;
        let mut step = 24. * c.z;
        while step < 12. {
            step *= 2.
        }
        let mut x = c.offset.0.rem_euclid(step);
        while x < size.0 {
            let mut y = c.offset.1.rem_euclid(step);
            while y < size.1 {
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: pt((x, y)),
                        radiusX: 1.,
                        radiusY: 1.,
                    },
                    &b,
                );
                y += step
            }
            x += step
        }
        let origin = c.screen((0., 0.));
        rt.SetTransform(&Matrix3x2 {
            M11: c.z,
            M22: c.z,
            M31: transform.M31 + origin.0,
            M32: transform.M32 + origin.1,
            ..Default::default()
        });
        let factory = rt.GetFactory()?;
        let view = Viewport::new(c, size);
        for (name, ((x, y), (r, d))) in group_bounds(m) {
            let frame = rounded_rect((x - 12., y - 39.), (r - x + 24., d - y + 51.), 24.);
            let v = ink(0xa997ff, 0x5634ba);
            b.SetColor(&color(v, 0.065));
            rt.FillRoundedRectangle(&frame, &b);
            b.SetColor(&color(v, 0.52));
            rt.DrawRoundedRectangle(&frame, &b, 1.5, None);
            b.SetColor(&color(v, 1.));
            label(
                rt,
                &b,
                &fonts[2],
                name,
                (x + 6., y - 32.),
                (r - x - 12., 24.),
            );
        }
        let router = Router::new(m);
        let curve = |a: P, z: P, preview: bool, selected: bool| -> Result<()> {
            if !preview && !view.spans_x(a, z) {
                return Ok(());
            }
            let route = if preview {
                Route::Direct(a, z)
            } else {
                router.path(a, z)
            };
            if !route.visible(&view) {
                return Ok(());
            }
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(pt(a), D2D1_FIGURE_BEGIN_HOLLOW);
            route.segments(|[_, u, v, end]| {
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(u),
                    point2: pt(v),
                    point3: pt(end),
                })
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            b.SetColor(&color(
                if selected {
                    ink(0xffc17b, 0xa54a00)
                } else if preview {
                    ink(0x85e9ff, 0x00799d)
                } else {
                    ink(0xa698ff, 0x644acf)
                },
                1.,
            ));
            rt.DrawGeometry(&path, &b, if selected { 5. / c.z } else { 2.5 }, None);
            Ok(())
        };
        let index: std::collections::HashMap<_, _> =
            m.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
        let endpoint = |a: &Endpoint| index.get(a.node.as_str()).map(|n| port(n, &a.port));
        for (i, e) in m.edges.iter().enumerate() {
            let (Some(a), Some(z)) = (endpoint(&e.from), endpoint(&e.to)) else {
                continue;
            };
            curve(a, z, false, editor.edge == Some(i))?;
        }
        if let Some((i, key, p)) = editor.wire {
            curve(port(&m.nodes[i], key), p, true, false)?;
        }
        for (i, n) in m.nodes.iter().enumerate() {
            if !view.card(n) {
                continue;
            }
            let selected = editor.includes(i);
            let (x, y) = (n.x, n.y);
            let card = rounded_rect((x, y), (W, n.height()), 20.);
            let screen = n.r#type == "screen";
            let accent = match n.appearance.tint {
                Tint::Mint => ink(0x71e5bf, 0x006948),
                Tint::Gold => ink(0xffcb76, 0x844500),
                Tint::Rose => ink(0xff95bc, 0x9e2156),
                Tint::Blue => ink(0x79ceff, 0x005a99),
                Tint::Auto => {
                    if screen {
                        ink(0x90caff, 0x165a9e)
                    } else {
                        ink(0xb4a6ff, 0x6045ba)
                    }
                }
            };
            b.SetColor(&color(0x050611, if light { 0.08 } else { 0.35 }));
            rt.FillRoundedRectangle(&rounded_rect((x, y + 6.), (W, n.height()), 20.), &b);
            b.SetColor(&color(
                if screen {
                    ink(0x202c44, 0xf8fcff)
                } else {
                    ink(0x2a2542, 0xfffbff)
                },
                1.,
            ));
            rt.FillRoundedRectangle(&card, &b);
            b.SetColor(&if selected {
                color(ink(0xc5baff, 0x5030cd), 1.)
            } else {
                color(accent, 0.5)
            });
            rt.DrawRoundedRectangle(&card, &b, if selected { 3. } else { 1. }, None);
            let text = |i: usize, s: &str, dy: f32, h: f32, v: u32| {
                b.SetColor(&color(v, 1.));
                label(rt, &b, &fonts[i], s, (x + 16., y + dy), (232., h))
            };
            let kind = KINDS
                .iter()
                .find(|k| k.0 == n.r#type)
                .map_or("Узел", |k| k.1);
            let symbol = match n.appearance.icon {
                Icon::None => "",
                Icon::Star => "★ ",
                Icon::Flag => "⚑ ",
                Icon::Check => "✓ ",
                Icon::Diamond => "◆ ",
            };
            let mut heading = format!("{symbol}{}", kind.to_uppercase());
            if !n.appearance.group.is_empty() {
                heading.push_str("  ·  ");
                heading.push_str(&n.appearance.group);
            }
            if n.appearance.folded || n.appearance.compact {
                let branch = n.r#type == "condition";
                let w = if branch { 186. } else { 232. };
                b.SetColor(&color(accent, 1.));
                label(rt, &b, &fonts[0], &heading, (x + 16., y + 12.), (w, 19.));
                b.SetColor(&color(ink(0xf7f7ff, 0x151930), 1.));
                label(rt, &b, &fonts[1], &n.title, (x + 16., y + 35.), (w, 28.));
                if !n.appearance.folded {
                    b.SetColor(&color(ink(0xc3cae0, 0x424963), 1.));
                    label(
                        rt,
                        &b,
                        &fonts[2],
                        &n.description,
                        (x + 16., y + 64.),
                        (w, 40.),
                    );
                }
                if branch {
                    for (key, name) in [("yes", "Да"), ("no", "Нет")] {
                        b.SetColor(&color(accent, 1.));
                        label(
                            rt,
                            &b,
                            &fonts[0],
                            name,
                            (x + 220., port(n, key).1 - 9.),
                            (36., 19.),
                        );
                    }
                }
                continue;
            }
            if c.z < 0.65 {
                let branch = n.r#type == "condition";
                let warning = !m.missing(n).is_empty();
                text(
                    5,
                    &heading,
                    15.,
                    30.,
                    if warning {
                        ink(0xffc17b, 0x914b00)
                    } else {
                        accent
                    },
                );
                b.SetColor(&color(ink(0xf7f7ff, 0x151930), 1.));
                label(
                    rt,
                    &b,
                    &fonts[4],
                    &n.title,
                    (x + 16., y + 49.),
                    (if branch { 181. } else { 232. }, 92.),
                );
                if branch {
                    for (key, name) in [("yes", "Да"), ("no", "Нет")] {
                        let (_, py) = port(n, key);
                        b.SetColor(&color(accent, 1.));
                        label(rt, &b, &fonts[5], name, (x + 207., py - 14.), (48., 30.))
                    }
                }
                continue;
            }
            text(0, &heading, 14., 18., accent);
            let branch = n.r#type == "condition";
            let width = if branch { 188. } else { 232. };
            b.SetColor(&color(ink(0xf7f7ff, 0x151930), 1.));
            label(
                rt,
                &b,
                &fonts[1],
                &n.title,
                (x + 16., y + 36.),
                (width, 26.),
            );
            b.SetColor(&color(ink(0xc3cae0, 0x424963), 1.));
            label(
                rt,
                &b,
                &fonts[2],
                &n.description,
                (x + 16., y + 66.),
                (width, 40.),
            );
            if branch {
                for (key, name) in [("yes", "Да"), ("no", "Нет")] {
                    let (_, py) = port(n, key);
                    b.SetColor(&color(accent, 1.));
                    label(rt, &b, &fonts[0], name, (x + 220., py - 9.), (36., 19.))
                }
            }
            let warning = m.missing(n);
            if !warning.is_empty() {
                text(0, warning, 117., 20., ink(0xffc17b, 0x914b00))
            } else if selected && !editor.group.is_empty() {
                text(0, "В группе  ·  Ctrl+C — копировать", 117., 20., accent)
            } else if selected {
                text(0, "Выбрано  ·  F2 — название", 117., 20., accent)
            } else if n.r#type == "question" || !n.field(6).is_empty() {
                text(0, "Требует уточнения", 117., 20., ink(0xffc17b, 0x914b00))
            } else {
                text(0, "Готово", 117., 20., accent)
            }
        }
        for n in &m.nodes {
            if !view.card(n) {
                continue;
            }
            for &out in n.ports() {
                let p = pt(port(n, out));
                for (r, v) in [(8., ink(0x15162b, 0xffffff)), (5., ink(0xa698ff, 0x644acf))] {
                    b.SetColor(&color(v, 1.));
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: p,
                            radiusX: r,
                            radiusY: r,
                        },
                        &b,
                    )
                }
            }
        }
        rt.SetTransform(&transform);
        let size = workspace(size, editor.inspector());
        if let Some((a, z)) = editor.marquee {
            let r = rect(
                (a.0.min(z.0), a.1.min(z.1)),
                ((a.0 - z.0).abs(), (a.1 - z.1).abs()),
            );
            b.SetColor(&color(ink(0xb7a6ff, 0x5638df), 0.18));
            rt.FillRectangle(&r, &b);
            b.SetColor(&color(ink(0xb7a6ff, 0x5638df), 1.));
            rt.DrawRectangle(&r, &b, 1.5, None);
        }
        if editor.minimap && !m.nodes.is_empty() {
            let mini = mini_camera(m, c, size);
            let origin = mini_origin(size);
            let bg = rounded_rect(origin, MINI, 14.);
            b.SetColor(&color(ink(0x1d2037, 0xffffff), 0.96));
            rt.FillRoundedRectangle(&bg, &b);
            b.SetColor(&color(ink(0xb7a6ff, 0x5638df), 0.4));
            rt.DrawRoundedRectangle(&bg, &b, 1., None);
            let frame = rect(
                mini.screen(c.world((0., 0.))),
                (size.0 * mini.z / c.z, size.1 * mini.z / c.z),
            );
            b.SetColor(&color(ink(0x94bfff, 0x4863cd), 0.14));
            rt.FillRectangle(&frame, &b);
            for (i, n) in m.nodes.iter().enumerate() {
                b.SetColor(&color(
                    if editor.includes(i) {
                        ink(0xffc17b, 0xad4800)
                    } else {
                        ink(0xb7a6ff, 0x5638df)
                    },
                    0.9,
                ));
                rt.FillRectangle(
                    &rect(
                        mini.screen((n.x, n.y)),
                        ((W * mini.z).max(1.), (n.height() * mini.z).max(1.)),
                    ),
                    &b,
                )
            }
            b.SetColor(&color(ink(0x94bfff, 0x4863cd), 1.));
            rt.DrawRectangle(&frame, &b, 1.3, None);
        }
        Ok(())
    }
}
fn overlay(
    rt: &ID2D1RenderTarget,
    editor: &Editor,
    size: P,
    fonts: &[IDWriteTextFormat],
    light: bool,
    dirty: bool,
    backdrop: Option<&ID2D1ImageBrush>,
) -> Result<()> {
    unsafe {
        let m = &editor.map;
        let ink = |dark, pale| if light { pale } else { dark };
        let b = rt.CreateSolidColorBrush(&color(0, 1.), None)?;
        let surface = |shape: &D2D1_ROUNDED_RECT, tint| {
            if let Some(glass) = backdrop {
                rt.FillRoundedRectangle(shape, glass)
            }
            b.SetColor(&color(tint, if backdrop.is_some() { 0.89 } else { 1. }));
            rt.FillRoundedRectangle(shape, &b)
        };
        let space = workspace(size, editor.inspector());
        let (ax, ay) = actions(space);
        let fill = ink(0x23263e, 0xffffff);
        let text = ink(0xf5f3ff, 0x20243d);
        let edge = ink(0xa6a7df, 0x756cb0);
        if m.nodes.is_empty() {
            let (x, y) = (space.0 / 2., space.1 / 2.);
            b.SetColor(&color(text, 1.));
            label(
                rt,
                &b,
                &fonts[4],
                "Создайте первую карточку",
                (x - 168., y - 46.),
                (360., 42.),
            );
            b.SetColor(&color(ink(0xc3cae0, 0x424963), 1.));
            label(
                rt,
                &b,
                &fonts[2],
                "Нажмите «+» внизу или щёлкните правой кнопкой на холсте.",
                (x - 200., y + 4.),
                (410., 48.),
            );
        }
        if !editor.group.is_empty() || editor.snap {
            let msg = format!(
                "Выбрано: {}   ·   Сетка: {} (G)",
                editor.group.len() + usize::from(editor.selected.is_some()),
                if editor.snap { "вкл" } else { "выкл" }
            );
            let x = (space.0 - 236.) / 2.;
            surface(&rounded_rect((x, 68.), (236., 32.), 16.), fill);
            b.SetColor(&color(text, 1.));
            label(rt, &b, &fonts[2], &msg, (x + 16., 74.), (212., 22.))
        }
        if editor.no_match || editor.edge.is_some() {
            let (x, y) = (space.0 / 2. - 150., space.1 - 122.);
            surface(&rounded_rect((x, y), (300., 36.), 18.), fill);
            b.SetColor(&color(text, 1.));
            let (msg, pad) = if editor.no_match {
                ("Совпадений нет · Ctrl+F для поиска", 30.)
            } else {
                ("Связь выбрана · Del — удалить", 48.)
            };
            label(rt, &b, &fonts[2], msg, (x + pad, y + 8.), (280., 24.));
        }
        let chip = |x: f32, w: f32| {
            let shape = rounded_rect((x, ay), (w, 40.), 20.);
            surface(&shape, fill);
            b.SetColor(&color(edge, 0.42));
            rt.DrawRoundedRectangle(&shape, &b, 1., None)
        };
        chip(ax, 174.);
        let mut x = ax;
        for (op, w, title) in ACTIONS {
            let enabled = op == Tool::Export || editor.available(op == Tool::Redo);
            b.SetColor(&color(text, if enabled { 1. } else { 0.35 }));
            if op == Tool::Export {
                label(rt, &b, &fonts[3], title, (x + 12., ay + 9.), (w - 12., 25.))
            } else {
                let sign = if op == Tool::Undo { 1. } else { -1. };
                let point = |u: f32, v: f32| pt((x + 21. + sign * u, ay + 20. + v));
                for (u, v) in [(-3., -9.), (-3., 1.)] {
                    rt.DrawLine(point(-8., -4.), point(u, v), &b, 1.8, None)
                }
                rt.DrawLine(point(-8., -4.), point(2., -4.), &b, 1.8, None);
                let mut last = point(2., -4.);
                for k in 1..=16 {
                    let a = std::f32::consts::PI * k as f32 / 16.;
                    let next = point(2. + 5. * a.sin(), 1. - 5. * a.cos());
                    rt.DrawLine(last, next, &b, 1.8, None);
                    last = next
                }
                rt.DrawLine(last, point(-4., 6.), &b, 1.8, None);
            }
            x += w
        }
        let width = project_width(space);
        if width > 110. {
            chip(16., width);
            b.SetColor(&color(
                if dirty {
                    ink(0xffc17b, 0x9d5200)
                } else {
                    ink(0x89e2c4, 0x08745c)
                },
                1.,
            ));
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: pt((36., 36.)),
                    radiusX: 4.,
                    radiusY: 4.,
                },
                &b,
            );
            b.SetColor(&color(text, 1.));
            label(
                rt,
                &b,
                &fonts[3],
                &format!("{}{}", if dirty { "* " } else { "" }, m.name),
                (50., 25.),
                (width - 68., 22.),
            );
        }

        if width > 110. {
            let x = width - 5.;
            rt.DrawLine(pt((x - 5., 34.)), pt((x, 39.)), &b, 1.6, None);
            rt.DrawLine(pt((x, 39.)), pt((x + 5., 34.)), &b, 1.6, None);
        }
        if let Some(index) = editor
            .first_selected()
            .filter(|_| editor.selected.is_some() || editor.styling)
        {
            let n = &m.nodes[index];
            let left = size.0 - SIDE;

            let shape = rounded_rect((left + 4., 10.), (SIDE - 14., (size.1 - 20.).max(1.)), 20.);
            surface(&shape, ink(0x191b30, 0xf6f7ff));
            b.SetColor(&color(edge, 0.36));
            rt.DrawRoundedRectangle(&shape, &b, 1., None);
            b.SetColor(&color(ink(0xf5f3ff, 0x18182c), 1.));
            label(
                rt,
                &b,
                &fonts[1],
                if editor.styling {
                    "Стиль"
                } else {
                    "Свойства"
                },
                (left + 18., 20.),
                (240., 26.),
            );
            let fg = ink(0xf5f3ff, 0x18182c);
            let muted = ink(0xb9b5db, 0x555776);
            let accent = ink(0xb4a6ff, 0x6045ba);
            let a = &n.appearance;
            let active = |i: usize| {
                editor
                    .group
                    .iter()
                    .copied()
                    .chain(editor.selected)
                    .all(|j| {
                        let a = &m.nodes[j].appearance;
                        match i {
                            0..=4 => a.tint == TINTS[i],
                            5..=9 => a.icon == ICONS[i - 5],
                            10 => a.compact,
                            11 => a.folded,
                            _ => false,
                        }
                    })
            };
            if editor.styling {
                for (title, y) in [("Цвет акцента", 56.), ("Значок", 136.)] {
                    b.SetColor(&color(muted, 1.));
                    label(rt, &b, &fonts[2], title, (left + 18., y), (244., 24.));
                }
            }
            for i in (if editor.styling { 0 } else { 14 })..=14 {
                let ((x, y), sz) = style_rect(size, i);
                let tile = rounded_rect((x, y), sz, 9.);
                b.SetColor(&color(ink(0x292d48, 0xe7eaf6), 1.));
                rt.FillRoundedRectangle(&tile, &b);
                if active(i) {
                    b.SetColor(&color(accent, 1.));
                    rt.DrawRoundedRectangle(&tile, &b, 2., None);
                }
                if (1..=4).contains(&i) {
                    b.SetColor(&color([0, 0x49cda2, 0xf5b54d, 0xef79a6, 0x5caef5][i], 1.));
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt((x + 22., y + 19.)),
                            radiusX: 11.,
                            radiusY: 11.,
                        },
                        &b,
                    );
                    continue;
                }
                let title = match i {
                    0 => "A",
                    5 => "—",
                    6 => "★",
                    7 => "⚑",
                    8 => "✓",
                    9 => "◆",
                    10 => "Компактный размер",
                    11 if a.folded => "Развернуть содержимое",
                    11 => "Свернуть содержимое",
                    12 => {
                        if a.group.is_empty() {
                            "Назвать группу…"
                        } else {
                            &a.group
                        }
                    }
                    13 => "Сбросить оформление",
                    _ => {
                        if !editor.styling {
                            "Оформление"
                        } else if editor.selected.is_some() {
                            "К свойствам"
                        } else {
                            "Закрыть"
                        }
                    }
                };
                b.SetColor(&color(if i == 14 { accent } else { fg }, 1.));
                label(
                    rt,
                    &b,
                    &fonts[if i < 10 { 1 } else { 2 }],
                    title,
                    (
                        x + if i < 10 { 14. } else { 10. },
                        y + if i == 14 { 4. } else { 7. },
                    ),
                    (sz.0 - 16., 25.),
                );
            }
            if editor.styling {
                return Ok(());
            }
            for (i, (_, name)) in FIELDS.iter().enumerate() {
                let ((x, y), sz) = field_rect(size, i);
                b.SetColor(&color(ink(0xb9b5db, 0x555776), 1.));
                label(rt, &b, &fonts[0], name, (x, y - 19.), (sz.0, 18.));
                b.SetColor(&color(ink(0x292d48, 0xe7eaf6), 1.));
                rt.FillRoundedRectangle(&rounded_rect((x, y), sz, 7.), &b);
                let v = n.field(i);
                b.SetColor(&color(
                    if v.is_empty() {
                        ink(0x9b9ebf, 0x616381)
                    } else {
                        ink(0xffffff, 0x1a1b30)
                    },
                    1.,
                ));
                label(
                    rt,
                    &b,
                    &fonts[2],
                    if v.is_empty() { "—" } else { v },
                    (x + 7., y + 2.),
                    (sz.0 - 14., sz.1 - 2.),
                )
            }
        }
        Ok(())
    }
}
