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
    _target: DesktopWindowTarget,
    _graphics: CompositionGraphicsDevice,
    bg: Layer,
    graph: Layer,
    bar: Layer,
    clip: CompositionRoundedRectangleGeometry,
    fonts: Vec<IDWriteTextFormat>,
    last: Option<(P, f32)>,
}
impl Renderer {
    pub fn new(hwnd: HWND) -> Result<Self> {
        unsafe {
            let dev = if std::env::args().any(|a| a == "--warp") {
                device(D3D_DRIVER_TYPE_WARP)?
            } else {
                device(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| device(D3D_DRIVER_TYPE_WARP))?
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
                _target: target,
                _graphics: g,
                bg,
                graph,
                bar,
                clip,
                fonts,
                last: None,
            })
        }
    }
    pub fn draw(&mut self, editor: &Editor, c: &Camera, size: P, d: f32) -> Result<()> {
        unsafe {
            let (x, y) = panel(workspace(size, editor.selected));
            if self.last != Some((size, d)) {
                self.bg.paint(size, d, |dc| {
                    let rt: &ID2D1RenderTarget = dc;
                    let stops = rt.CreateGradientStopCollection(
                        &[(0., 0x192743), (0.52, 0x10121f), (1., 0x281e41)].map(|(position, v)| {
                            D2D1_GRADIENT_STOP {
                                position,
                                color: color(v, 1.),
                            }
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
                self.bar.visual.SetOffset(Vector3 {
                    X: x * d,
                    Y: y * d,
                    Z: 0.,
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
            self.graph.paint(size, d, |dc| {
                let rt: &ID2D1RenderTarget = dc;
                if !glass {
                    return scene(rt, editor, c, size, &self.fonts);
                }
                // Sample this frame's graph for the panel without reading back GPU pixels.
                let tmp = match rt.CreateCompatibleRenderTarget(
                    Some(&D2D_SIZE_F {
                        width: size.0,
                        height: size.1,
                    }),
                    None,
                    None,
                    D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE,
                ) {
                    Ok(tmp) => tmp,
                    Err(e) => {
                        eprintln!("CreateCompatibleRenderTarget: {e:?}");
                        return scene(rt, editor, c, size, &self.fonts);
                    }
                };
                tmp.BeginDraw();
                tmp.Clear(None);
                let result = scene(&tmp, editor, c, size, &self.fonts);
                tmp.EndDraw(None, None)?;
                result?;
                let b = tmp.GetBitmap()?;
                rt.DrawBitmap(&b, None, 1., D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                bitmap = Some(b);
                Ok(())
            })?;
            self.bar.paint(PANEL, d, |dc| {
                let mut alpha = 1.;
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
                let b = rt.CreateSolidColorBrush(&color(0x393654, alpha), None)?;
                rt.FillRectangle(&rect((0., 0.), PANEL), &b);
                b.SetColor(&color(0xc5baff, 1.));
                rt.DrawRoundedRectangle(&rounded_rect((1., 1.), (150., 46.), 23.), &b, 1., None);
                for (i, j) in [(1., 1.), (-1., 1.), (1., -1.), (-1., -1.)] {
                    let p = (31. + i * 8., 24. + j * 8.);
                    rt.DrawLine(pt(p), pt((p.0 - i * 5., p.1)), &b, 2., None);
                    rt.DrawLine(pt(p), pt((p.0, p.1 - j * 5.)), &b, 2., None)
                }
                label(rt, &b, &self.fonts[3], "Вся карта", (52., 13.), (98., 25.));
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
) -> Result<()> {
    unsafe {
        let m = &editor.map;
        let mut transform = Matrix3x2::default();
        rt.GetTransform(&mut transform);
        let b = rt.CreateSolidColorBrush(&color(0x9ca9db, 0.26), None)?;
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
        let curve = |a: P, z: P, preview: bool| -> Result<()> {
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            let dx = ((z.0 - a.0).abs() * 0.5).max(56.);
            sink.BeginFigure(pt(a), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt((a.0 + dx, a.1)),
                point2: pt((z.0 - dx, z.1)),
                point3: pt(z),
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            b.SetColor(&color(if preview { 0x85e9ff } else { 0xa698ff }, 1.));
            rt.DrawGeometry(&path, &b, 2.5, None);
            Ok(())
        };
        for e in &m.edges {
            let endpoint = |a: &Endpoint| {
                m.nodes
                    .iter()
                    .find(|n| n.id == a.node)
                    .map(|n| port(n, &a.port))
            };
            let (Some(a), Some(z)) = (endpoint(&e.from), endpoint(&e.to)) else {
                continue;
            };
            curve(a, z, false)?;
        }
        if let Some((i, key, p)) = editor.wire {
            curve(port(&m.nodes[i], key), p, true)?;
        }
        for (i, n) in m.nodes.iter().enumerate() {
            let selected = editor.selected == Some(i);
            let (x, y) = (n.x, n.y);
            let card = rounded_rect((x, y), (W, H), 20.);
            let screen = n.r#type == "screen";
            let accent = if screen { 0x90caff } else { 0xb4a6ff };
            b.SetColor(&color(0x050611, 0.35));
            rt.FillRoundedRectangle(&rounded_rect((x, y + 6.), (W, H), 20.), &b);
            b.SetColor(&color(if screen { 0x202c44 } else { 0x2a2542 }, 1.));
            rt.FillRoundedRectangle(&card, &b);
            b.SetColor(&if selected {
                color(0xc5baff, 1.)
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
            text(0, &kind.to_uppercase(), 14., 18., accent);
            let branch = n.r#type == "condition";
            let width = if branch { 188. } else { 232. };
            b.SetColor(&color(0xf7f7ff, 1.));
            label(
                rt,
                &b,
                &fonts[1],
                &n.title,
                (x + 16., y + 36.),
                (width, 26.),
            );
            b.SetColor(&color(0xc3cae0, 1.));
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
                text(0, warning, 117., 20., 0xffc17b)
            } else if selected {
                text(0, "Выбрано  ·  F2 — название", 117., 20., accent)
            } else if n.r#type == "question" || !n.field(6).is_empty() {
                text(0, "Требует уточнения", 117., 20., 0xffc17b)
            } else {
                text(0, "Готово", 117., 20., accent)
            }
        }
        for n in &m.nodes {
            for &out in n.ports() {
                let p = pt(port(n, out));
                for (r, v) in [(8., 0x15162b), (5., 0xa698ff)] {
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
        if let Some(index) = editor.selected {
            let n = &m.nodes[index];
            let left = size.0 - SIDE;
            b.SetColor(&color(0x191b30, 1.));
            rt.FillRectangle(&rect((left, 0.), (SIDE, size.1)), &b);
            b.SetColor(&color(0xf5f3ff, 1.));
            label(
                rt,
                &b,
                &fonts[1],
                "Свойства",
                (left + 18., 12.),
                (240., 26.),
            );
            for (i, (_, name)) in FIELDS.iter().enumerate() {
                let ((x, y), sz) = field_rect(size, i);
                b.SetColor(&color(0xb9b5db, 1.));
                label(rt, &b, &fonts[0], name, (x, y - 19.), (sz.0, 18.));
                b.SetColor(&color(0x292d48, 1.));
                rt.FillRoundedRectangle(&rounded_rect((x, y), sz, 7.), &b);
                let v = n.field(i);
                b.SetColor(&color(if v.is_empty() { 0x9b9ebf } else { 0xffffff }, 1.));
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
