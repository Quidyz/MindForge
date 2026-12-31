use crate::commands::{Editor, Layout, StyleChange};
mod files;
use crate::{canvas::*, model::*, render::Renderer};
use std::cell::RefCell;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::*, WinRT::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};
thread_local! {static MENUS:std::cell::Cell<HMENU>=const{std::cell::Cell::new(HMENU(std::ptr::null_mut()))};}
fn caption(hwnd: HWND, light: bool) {
    use windows::Win32::Graphics::Dwm::*;
    unsafe {
        let dark = BOOL::from(!light);
        let rgb: u32 = if light { 0xfbf9f9 } else { 0x191413 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const BOOL).cast(),
            4,
        );
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, (&rgb as *const u32).cast(), 4);
    }
}
struct State {
    clipboard: Option<crate::commands::Clip>,
    motion: Option<(Camera, Camera, std::time::Instant)>,
    query: String,
    doc: files::Document,
    editor: Editor,
    c: Camera,
    size: P,
    dpi: f32,
    drag: Option<(Hit, P)>,
    renderer: Renderer,
}
thread_local! {static STATE:RefCell<Option<State>>=const{RefCell::new(None)};}
fn update(f: impl FnOnce(&mut State) -> bool) {
    STATE.with_borrow_mut(|s| {
        if let Some(s) = s
            && f(s)
            && let Err(e) = {
                s.renderer.dirty = s.doc.changed(s);
                s.renderer.draw(&s.editor, &s.c, s.size, s.dpi)
            }
        {
            eprintln!("Renderer::draw: {:?} {}", e.code(), e.message())
        }
    })
}
fn metrics(hwnd: HWND) -> Result<(P, f32)> {
    unsafe {
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r)?;
        let d = GetDpiForWindow(hwnd) as f32 / 96.;
        Ok(((r.right as f32 / d, r.bottom as f32 / d), d))
    }
}
fn pointer(l: LPARAM, d: f32) -> P {
    (l.0 as i16 as f32 / d, (l.0 >> 16) as i16 as f32 / d)
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if matches!(
            msg,
            WM_LBUTTONDOWN
                | WM_LBUTTONDBLCLK
                | WM_RBUTTONUP
                | WM_MOUSEWHEEL
                | WM_KEYDOWN
                | WM_SIZE
                | WM_COMMAND
        ) {
            stop_motion(hwnd);
            if matches!(
                msg,
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONUP | WM_KEYDOWN
            ) {
                update(|s| std::mem::take(&mut s.editor.no_match));
            }
        }
        match msg {
            WM_GETMINMAXINFO => {
                let m = &mut *(l.0 as *mut MINMAXINFO);
                let d = GetDpiForWindow(hwnd) as f32 / 96.;
                m.ptMinTrackSize = POINT {
                    x: (730. * d) as i32,
                    y: (470. * d) as i32,
                };
            }
            WM_TIMER if w.0 == 2 => {
                let mut done = true;
                update(|s| {
                    let Some((from, to, start)) = s.motion else {
                        return false;
                    };
                    let t = start.elapsed().as_secs_f32() / 0.22;
                    s.c = from.transition(to, t);
                    done = t >= 1.;
                    true
                });
                if done {
                    stop_motion(hwnd)
                }
            }
            WM_KEYDOWN if w.0 == VK_F3.0 as usize => update(|s| s.find_next()),
            WM_KEYDOWN if w.0 == VK_TAB.0 as usize => update(|s| {
                let len = s.editor.map.nodes.len();
                if len == 0 || s.drag.is_some() {
                    return false;
                }
                let reverse = GetKeyState(VK_SHIFT.0 as i32) < 0;
                let i = if reverse {
                    (s.editor.selected.unwrap_or(0) + len - 1) % len
                } else {
                    s.editor.selected.map_or(0, |i| (i + 1) % len)
                };
                s.reveal(i);
                true
            }),

            WM_INITMENUPOPUP if GetSubMenu(MENUS.get(), 1).0 as usize == w.0 => {
                let popup = HMENU(w.0 as *mut _);
                STATE.with_borrow(|s| {
                    if let Some(s) = s {
                        for (id, enabled) in [(205, s.editor.snap), (206, s.editor.minimap)] {
                            CheckMenuItem(
                                popup,
                                id,
                                if enabled {
                                    MF_CHECKED.0
                                } else {
                                    MF_UNCHECKED.0
                                },
                            );
                        }
                        for id in 210..=217 {
                            let enabled = s.editor.first_selected().is_some_and(|i| {
                                id != 215 || !s.editor.map.nodes[i].appearance.group.is_empty()
                            });
                            let _ = EnableMenuItem(
                                popup,
                                id,
                                if enabled { MF_ENABLED } else { MF_GRAYED },
                            );
                        }
                        for (id, enabled) in [
                            (201, !s.editor.map.nodes.is_empty()),
                            (207, s.editor.map.nodes.len() > 1),
                            (208, s.editor.group.len() > 1),
                            (209, s.editor.group.len() > 1),
                            (
                                202,
                                s.editor.selected.is_some() || !s.editor.group.is_empty(),
                            ),
                            (203, s.clipboard.is_some()),
                            (
                                204,
                                s.editor.selected.is_some() || !s.editor.group.is_empty(),
                            ),
                        ] {
                            let _ = EnableMenuItem(
                                popup,
                                id,
                                if enabled { MF_ENABLED } else { MF_GRAYED },
                            );
                        }
                    }
                });
                return DefWindowProcW(hwnd, msg, w, l);
            }
            WM_COMMAND if l.0 == 0 && (files::NEW..=files::CLOSE).contains(&w.0) => {
                files::command(hwnd, w.0)
            }
            WM_COMMAND if l.0 == 0 && w.0 == 214 => {
                close_field(hwnd, true);
                open_field(hwnd, GROUP_NAME)
            }
            WM_COMMAND if l.0 == 0 && (201..201 + EDIT_COMMANDS.len()).contains(&w.0) => {
                close_field(hwnd, true);
                update(|s| {
                    if s.drag.is_some() {
                        return false;
                    }
                    s.canvas_command(EDIT_COMMANDS[w.0 - 201].0);
                    true
                })
            }
            WM_CLOSE => files::command(hwnd, files::CLOSE),
            WM_TIMER if w.0 == 1 => files::tick(hwnd),
            WM_CTLCOLOREDIT => {
                let light =
                    STATE.with_borrow(|slot| slot.as_ref().is_some_and(|s| s.renderer.light));
                let dc = HDC(w.0 as *mut _);
                let bg = COLORREF(if light { 0x00f6eae7 } else { 0x003e3838 });
                SetTextColor(dc, COLORREF(if light { 0x002a2020 } else { 0x00fafafa }));
                SetBkColor(dc, bg);
                SetDCBrushColor(dc, bg);
                return LRESULT(GetStockObject(DC_BRUSH).0 as isize);
            }
            WM_DESTROY => {
                let _ = DestroyMenu(MENUS.take());
                PostQuitMessage(0)
            }
            WM_SIZE | WM_SETTINGCHANGE | WM_DISPLAYCHANGE => {
                close_field(hwnd, true);
                if let Ok((size, d)) = metrics(hwnd)
                    && size.0 > 0.
                    && size.1 > 0.
                {
                    update(|s| {
                        s.size = size;
                        s.dpi = d;
                        true
                    })
                }
            }
            WM_DPICHANGED => {
                let r = *(l.0 as *const RECT);
                if let Err(e) = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                ) {
                    eprintln!("SetWindowPos: {e:?}")
                }
            }
            WM_KEYDOWN if w.0 == VK_HOME.0 as usize => action(hwnd, Tool::Fit, l),
            WM_MOUSEWHEEL => {
                let mut o = POINT::default();
                if ClientToScreen(hwnd, &mut o).as_bool() {
                    update(|s| {
                        let p = pointer(l, 1.);
                        if (p.0 - o.x as f32) / s.dpi
                            < rail(workspace(s.size, s.editor.inspector()).0)
                        {
                            let max = s.editor.map.nodes.len().saturating_sub(rows(s.size.1));
                            s.editor.scroll = s
                                .editor
                                .scroll
                                .min(max)
                                .saturating_add_signed(-((w.0 >> 16) as i16 as isize).signum() * 3)
                                .min(max);
                            return true;
                        }
                        if (p.0 - o.x as f32) / s.dpi >= workspace(s.size, s.editor.inspector()).0 {
                            return false;
                        }
                        s.c.zoom(
                            ((p.0 - o.x as f32) / s.dpi, (p.1 - o.y as f32) / s.dpi),
                            1.12f32.powf((w.0 >> 16) as i16 as f32 / 120.),
                        );
                        true
                    })
                }
            }
            WM_KEYDOWN if w.0 == VK_F2.0 as usize => open_field(hwnd, 0),
            WM_KEYDOWN => {
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                let key = w.0 as u16;
                update(|s| {
                    if key == VK_ESCAPE.0 {
                        if s.drag.take().is_some() {
                            s.editor.finish(true)
                        } else {
                            s.editor.edge = None;
                            s.editor.group.clear();
                            s.editor.selected = None
                        }
                    } else if s.drag.is_some() {
                        return false;
                    } else if (ctrl && [VK_A, VK_C, VK_V, VK_D].contains(&VIRTUAL_KEY(key)))
                        || (!ctrl
                            && [
                                VK_G, VK_M, VK_L, VK_H, VK_P, VK_F8, VK_F5, VK_F4, VK_F6, VK_F7,
                            ]
                            .contains(&VIRTUAL_KEY(key)))
                    {
                        s.canvas_command(VIRTUAL_KEY(key))
                    } else if key == VK_DELETE.0 {
                        s.editor.delete()
                    } else if ctrl && (key == VK_Z.0 || key == VK_Y.0) {
                        s.editor
                            .history(key == VK_Y.0 || GetKeyState(VK_SHIFT.0 as i32) < 0)
                    } else {
                        return false;
                    }
                    true
                });
                if key == VK_ESCAPE.0 && GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
            }
            WM_RBUTTONUP => {
                close_field(hwnd, true);
                let mut at = None;
                let mut context = None;
                update(|s| {
                    let p = pointer(l, s.dpi);
                    if s.drag.is_some() {
                        return false;
                    }
                    match s.hit(p) {
                        Hit::Background => at = Some(s.c.world(p)),
                        Hit::Card(i) => {
                            s.editor.edge = None;
                            if !s.editor.includes(i) {
                                s.editor.select([i].into())
                            }
                            context = Some(true)
                        }
                        Hit::Edge(i) => {
                            s.editor.edge = Some(i);
                            s.editor.group.clear();
                            s.editor.selected = None;
                            context = Some(false)
                        }
                        _ => {}
                    }
                    context.is_some()
                });
                if let Some(card) = context
                    && let Err(e) = context_menu(hwnd, l, card)
                {
                    eprintln!("Context menu: {e:?}")
                }
                if let Some(p) = at {
                    choose(hwnd, l, None, p)
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                close_field(hwnd, true);
                if msg == WM_LBUTTONDBLCLK {
                    let mut rename = false;
                    update(|s| {
                        if s.drag.is_none()
                            && let Hit::Card(i) = s.hit(pointer(l, s.dpi))
                        {
                            s.editor.edge = None;
                            s.editor.select([i].into());
                            rename = true;
                        }
                        rename
                    });
                    if rename {
                        open_field(hwnd, 0);
                        return LRESULT(0);
                    }
                }
                let mut handled = false;
                let mut group_name = false;
                update(|s| {
                    let p = pointer(l, s.dpi);
                    let e = &mut s.editor;
                    if s.drag.is_some()
                        || e.first_selected().is_none()
                        || (!e.styling && e.selected.is_none())
                        || p.0 < s.size.0 - SIDE
                    {
                        return false;
                    }
                    handled = e.styling;
                    for i in (if e.styling { 0 } else { 14 })..=14 {
                        let ((x, y), (w, h)) = style_rect(s.size, i);
                        if p.0 < x || p.0 > x + w || p.1 < y || p.1 > y + h {
                            continue;
                        }
                        handled = true;
                        match i {
                            0..=4 => e.style(StyleChange::SetTint(TINTS[i])),
                            5..=9 => e.style(StyleChange::SetIcon(ICONS[i - 5])),
                            10 => e.style(StyleChange::Compact),
                            11 => e.style(StyleChange::Fold),
                            12 => group_name = true,
                            13 => e.style(StyleChange::Reset),
                            _ => e.styling = !e.styling,
                        }
                        return true;
                    }
                    false
                });
                if group_name {
                    open_field(hwnd, GROUP_NAME)
                }
                if handled {
                    return LRESULT(0);
                }
                let button = STATE.with_borrow(|slot| {
                    let s = slot.as_ref()?;
                    if s.drag.is_some() {
                        return None;
                    }
                    tool(workspace(s.size, s.editor.inspector()), pointer(l, s.dpi))
                });
                if let Some(button) = button {
                    action(hwnd, button, l);
                    return LRESULT(0);
                }
                let field = STATE.with_borrow(|s| {
                    s.as_ref().and_then(|s| {
                        let p = pointer(l, s.dpi);
                        if s.editor.selected.is_none() || s.drag.is_some() || p.0 < s.size.0 - SIDE
                        {
                            return None;
                        }
                        Some((0..FIELDS.len()).find(|&i| {
                            let ((x, y), (w, h)) = field_rect(s.size, i);
                            p.0 >= x && p.0 <= x + w && p.1 >= y && p.1 <= y + h
                        }))
                    })
                });
                if let Some(field) = field {
                    if let Some(i) = field {
                        open_field(hwnd, i)
                    }
                    return LRESULT(0);
                }

                let mut capture = false;
                update(|s| {
                    if s.drag.is_some() {
                        return false;
                    }
                    let p = pointer(l, s.dpi);
                    let a = s.hit(p);
                    s.editor.edge = None;
                    match a {
                        Hit::Edge(i) => {
                            s.editor.group.clear();
                            s.editor.selected = None;
                            s.editor.edge = Some(i);
                            return true;
                        }
                        Hit::Panel => return false,
                        Hit::Port(_, "in") => return false,
                        Hit::Port(i, key) => s.editor.wire = Some((i, key, s.c.world(p))),
                        Hit::Card(i) => {
                            if w.0 & 0xC != 0 {
                                s.editor.toggle(i);
                                return true;
                            }
                            if !s.editor.includes(i) {
                                s.editor.select([i].into())
                            }
                            s.editor.begin()
                        }
                        Hit::Background if w.0 & 4 != 0 => {
                            s.editor.marquee = Some((p, p));
                            s.drag = Some((Hit::Marquee, p));
                            capture = true;
                            return true;
                        }
                        Hit::Background => s.editor.select(Default::default()),
                        Hit::Mini => {
                            let size = workspace(s.size, s.editor.inspector());
                            let q = mini_camera(&s.editor.map, &s.c, size).world(p);
                            s.c.offset =
                                (center_x(size.0) - q.0 * s.c.z, size.1 / 2. - q.1 * s.c.z);
                            return true;
                        }
                        Hit::Marquee => return false,
                    }
                    s.drag = Some((a, p));
                    capture = true;
                    true
                });
                if capture {
                    SetCapture(hwnd);
                }
            }
            WM_MOUSEMOVE => update(|s| {
                if s.drag.is_none() {
                    let next = tool(workspace(s.size, s.editor.inspector()), pointer(l, s.dpi));
                    let changed = s.editor.hover != next;
                    s.editor.hover = next;
                    return changed;
                }
                let Some((a, last)) = &mut s.drag else {
                    return false;
                };
                let p = pointer(l, s.dpi);
                let (x, y) = (p.0 - last.0, p.1 - last.1);
                *last = p;
                match a {
                    Hit::Card(_) => s.editor.translate(x / s.c.z, y / s.c.z),
                    Hit::Marquee => {
                        if let Some((_, end)) = &mut s.editor.marquee {
                            *end = p
                        }
                    }
                    Hit::Port(i, key) => s.editor.wire = Some((*i, key, s.c.world(p))),
                    _ => {
                        s.c.offset.0 += x;
                        s.c.offset.1 += y
                    }
                }
                true
            }),
            WM_LBUTTONUP | WM_CANCELMODE | WM_CAPTURECHANGED => {
                let mut pending = None;
                update(|s| {
                    let Some((a, _)) = s.drag.take() else {
                        return false;
                    };
                    if msg == WM_LBUTTONUP {
                        if let Some((start, _)) = s.editor.marquee {
                            s.editor
                                .box_select(s.c.world(start), s.c.world(pointer(l, s.dpi)))
                        }
                        if s.editor.snap
                            && let Hit::Card(i) = a
                        {
                            s.editor.snap_drag(i)
                        }
                    }
                    s.editor.finish(msg != WM_LBUTTONUP);
                    if let Hit::Card(i) = a
                        && s.editor.group.is_empty()
                        && msg == WM_LBUTTONUP
                    {
                        let node = &s.editor.map.nodes[i];
                        let right = s.c.screen((node.x + W, node.y)).0;
                        let limit = s.size.0 - SIDE - 20.;
                        if right > limit && right - W * s.c.z < s.size.0 {
                            s.c.offset.0 -= right - limit;
                        }
                    }
                    if msg == WM_LBUTTONUP
                        && let Hit::Port(i, key) = a
                    {
                        let p = pointer(l, s.dpi);
                        match s.hit(p) {
                            Hit::Port(j, "in") => s.editor.connect(i, key, j),
                            Hit::Background
                                if p.0 >= 0. && p.1 >= 0. && p.0 < s.size.0 && p.1 < s.size.1 =>
                            {
                                pending = Some((i, key, s.c.world(p)))
                            }
                            _ => {}
                        }
                    }
                    true
                });
                if msg != WM_CAPTURECHANGED && GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
                if let Some((i, key, p)) = pending {
                    choose(hwnd, l, Some((i, key)), p)
                }
            }
            _ => return DefWindowProcW(hwnd, msg, w, l),
        }
        LRESULT(0)
    }
}
pub fn run() -> Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })
        .inspect_err(|e| eprintln!("CreateDispatcherQueueController: {e:?}"))?;
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            hInstance: GetModuleHandleW(None)?.into(),
            lpszClassName: w!("MindForge"),
            lpfnWndProc: Some(proc),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(Error::from_win32());
        }
        let hwnd = CreateWindowExW(
            // The native menu and child EDIT controls need a redirected GDI surface.
            WINDOW_EX_STYLE::default(),
            class.lpszClassName,
            w!("MindForge"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1120,
            760,
            None,
            None,
            class.hInstance,
            None,
        )?;
        MENUS.set(files::menu()?);
        let (size, dpi) = metrics(hwnd)?;
        let stress = std::env::args().any(|a| a == "--stress");
        let sample = std::env::args().any(|a| a == "--sample");
        let mut editor = if stress || sample {
            crate::showcase::calculator(stress)
        } else {
            Editor::new(demo())
        };
        if sample && !stress {
            editor.selected = Some(2);
        }
        let c = Camera::fit(&editor.map, workspace(size, editor.inspector()));
        let mut renderer = Renderer::new(hwnd)?;
        caption(hwnd, renderer.light);
        if let Some(path) = std::env::args_os().skip(1).find_map(|s| {
            s.to_str()?
                .strip_prefix("--benchmark=")
                .map(std::path::PathBuf::from)
        }) {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let result = crate::benchmark::run(&mut renderer, size, dpi, &path);
            drop(renderer);
            let _ = DestroyWindow(hwnd);
            drop(_queue);
            RoUninitialize();
            return result;
        }
        renderer.draw(&editor, &c, size, dpi)?;
        STATE.replace(Some(State {
            motion: None,
            query: String::new(),
            doc: files::Document::new(&editor),
            editor,
            c,
            size,
            dpi,
            renderer,
            drag: None,
            clipboard: None,
        }));
        files::title(hwnd);
        if SetTimer(hwnd, 1, 2000, None) == 0 {
            return Err(Error::from_win32());
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        loop {
            match GetMessageW(&mut msg, None, 0, 0).0 {
                -1 => return Err(Error::from_win32()),
                0 => break,
                _ => {
                    if msg.message == WM_KEYDOWN && GetKeyState(VK_CONTROL.0 as i32) < 0 {
                        if msg.wParam.0 == VK_F.0 as usize {
                            close_field(hwnd, true);
                            open_field(hwnd, SEARCH);
                            continue;
                        }
                        stop_motion(hwnd);
                        let op = match VIRTUAL_KEY(msg.wParam.0 as u16) {
                            VK_N => files::NEW,
                            VK_O => files::OPEN,
                            VK_S if GetKeyState(VK_SHIFT.0 as i32) < 0 => files::AS,
                            VK_S => files::SAVE,
                            VK_E => files::EXPORT,
                            _ => 0,
                        };
                        if op != 0 {
                            files::command(hwnd, op);
                            continue;
                        }
                    }
                    if msg.message == WM_KEYDOWN
                        && FIELD.get().is_some_and(|(child, _)| child == msg.hwnd)
                        && [VK_RETURN.0, VK_ESCAPE.0, VK_TAB.0].contains(&(msg.wParam.0 as u16))
                    {
                        let (_, i) = FIELD.get().unwrap();
                        close_field(hwnd, msg.wParam.0 != VK_ESCAPE.0 as usize);
                        if msg.wParam.0 == VK_TAB.0 as usize && i < FIELDS.len() {
                            let delta = if GetKeyState(VK_SHIFT.0 as i32) < 0 {
                                FIELDS.len() - 1
                            } else {
                                1
                            };
                            open_field(hwnd, (i + delta) % FIELDS.len())
                        }
                        continue;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        STATE.replace(None);
        drop(_queue);
        RoUninitialize();
        Ok(())
    }
}

// TrackPopupMenu pumps messages: do not hold a STATE borrow while the menu is open.
fn choose(hwnd: HWND, l: LPARAM, source: Option<(usize, &str)>, p: P) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let mut at = POINT {
            x: l.0 as i16 as i32,
            y: (l.0 >> 16) as i16 as i32,
        };
        if ClientToScreen(hwnd, &mut at).as_bool()
            && KINDS
                .iter()
                .enumerate()
                .all(|(i, k)| AppendMenuW(menu, MF_STRING, i + 1, &HSTRING::from(k.1)).is_ok())
        {
            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY,
                at.x,
                at.y,
                0,
                hwnd,
                None,
            )
            .0;
            if (1..=KINDS.len()).contains(&(choice as usize)) {
                update(|s| {
                    s.editor.create(source, p, choice as usize - 1);
                    if let Some(n) = s.editor.map.nodes.last() {
                        let (x, y) = s.c.screen((n.x + W, n.y + n.height()));
                        if x > s.size.0 - SIDE - 12.
                            || y > s.size.1 - 80.
                            || s.c.screen((n.x, n.y)).1 < 0.
                        {
                            s.c =
                                Camera::fit(&s.editor.map, workspace(s.size, s.editor.inspector()));
                        }
                    }
                    true
                })
            }
        }
        let _ = DestroyMenu(menu);
    }
}

impl State {
    fn hit(&self, p: P) -> Hit {
        let size = workspace(self.size, self.editor.inspector());
        if p.0 >= size.0 && self.editor.inspector().is_some() {
            return Hit::Panel;
        }
        let (x, y) = mini_origin(size);
        if self.editor.minimap
            && !self.editor.map.nodes.is_empty()
            && p.0 >= x
            && p.0 <= x + MINI.0
            && p.1 >= y
            && p.1 <= y + MINI.1
        {
            return Hit::Mini;
        }
        if p.0 < rail(size.0) {
            return Hit::Panel;
        }
        hit(&self.editor.map, &self.c, size, p)
    }
}
thread_local! {static FIELD:std::cell::Cell<Option<(HWND,usize)>>=const{std::cell::Cell::new(None)};}
fn close_field(hwnd: HWND, apply: bool) {
    unsafe {
        if let Some((child, i)) = FIELD.take() {
            let mut buf = vec![0; GetWindowTextLengthW(child) as usize + 1];
            let len = GetWindowTextW(child, &mut buf);
            let _ = DestroyWindow(child);
            let _ = SetFocus(hwnd);
            if apply {
                update(|s| {
                    let value = String::from_utf16_lossy(&buf[..len as usize]);
                    if i == GROUP_NAME {
                        s.editor.style(StyleChange::Group(value))
                    } else if i == SEARCH {
                        s.query = value;
                        s.find_next();
                    } else {
                        s.editor.edit(i, value)
                    }
                    true
                })
            }
        }
    }
}
fn open_field(hwnd: HWND, i: usize) {
    if i < FIELDS.len() {
        update(|s| {
            s.editor.styling = false;
            true
        });
    }
    unsafe {
        let Some((value, ((x, y), (w, h)), d)) = STATE.with_borrow(|s| {
            let s = s.as_ref()?;
            if s.drag.is_some() {
                return None;
            }
            if i == SEARCH || i == GROUP_NAME {
                let (x, y) = panel(workspace(s.size, s.editor.inspector()));
                return Some((
                    HSTRING::from(if i == GROUP_NAME {
                        &s.editor.map.nodes[s.editor.first_selected()?]
                            .appearance
                            .group
                    } else {
                        &s.query
                    }),
                    if i == SEARCH && rail(workspace(s.size, s.editor.inspector()).0) > 0. {
                        ((18., 66.), (172., 24.))
                    } else if i == GROUP_NAME && s.editor.styling {
                        style_rect(s.size, 12)
                    } else {
                        ((x + 14., y + 8.), (PANEL.0 - 28., 36.))
                    },
                    s.dpi,
                ));
            }
            Some((
                HSTRING::from(s.editor.map.nodes[s.editor.selected?].field(i)),
                field_rect(s.size, i),
                s.dpi,
            ))
        }) else {
            return;
        };
        match CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("EDIT"),
            &value,
            WS_CHILD
                | WS_VISIBLE
                | WINDOW_STYLE(if i == 1 {
                    (ES_MULTILINE | ES_AUTOVSCROLL) as u32
                } else {
                    ES_AUTOHSCROLL as u32
                }),
            (x * d) as i32,
            (y * d) as i32,
            (w * d) as i32,
            (h * d) as i32,
            hwnd,
            None,
            GetModuleHandleW(None).unwrap_or_default(),
            None,
        ) {
            Ok(child) => {
                FIELD.set(Some((child, i)));
                SendMessageW(
                    child,
                    WM_SETFONT,
                    WPARAM(GetStockObject(DEFAULT_GUI_FONT).0 as usize),
                    LPARAM(1),
                );
                let _ = SetFocus(child);
                SendMessageW(child, 0x00B1, WPARAM(0), LPARAM(-1));
            }
            Err(e) => eprintln!("CreateWindowExW EDIT: {e:?}"),
        }
    }
}

const EDIT_COMMANDS: [(VIRTUAL_KEY, &str); 17] = [
    (VK_A, "Выделить всё\tCtrl+A"),
    (VK_C, "Копировать\tCtrl+C"),
    (VK_V, "Вставить\tCtrl+V"),
    (VK_D, "Дублировать\tCtrl+D"),
    (VK_G, "Привязка к сетке\tG"),
    (VK_M, "Мини-карта\tM"),
    (VK_L, "Авторасстановка всей карты\tL"),
    (VK_H, "Выстроить выделенные в ряд\tH"),
    (VK_F8, "Выстроить выделенные в столбец\tF8"),
    (VK_F5, "Следующий цвет\tF5"),
    (VK_F4, "Следующий значок\tF4"),
    (VK_F6, "Компактный размер\tF6"),
    (VK_F7, "Свернуть / развернуть\tF7"),
    (VK_F9, "Название группы…"),
    (VK_F10, "Выделить одноимённую группу"),
    (VK_F11, "Сбросить оформление"),
    (VK_P, "Панель оформления\tP"),
];
const GROUP_NAME: usize = usize::MAX - 1;
const SEARCH: usize = usize::MAX;
impl State {
    fn canvas_command(&mut self, key: VIRTUAL_KEY) {
        match key {
            VK_A => self
                .editor
                .select((0..self.editor.map.nodes.len()).collect()),
            VK_C => {
                if let Some(clip) = self.editor.copy() {
                    self.clipboard = Some(clip)
                }
            }
            VK_V => {
                if let Some(clip) = &self.clipboard {
                    let (w, h) = workspace(self.size, self.editor.inspector());
                    self.editor
                        .paste(clip, Some(self.c.world((center_x(w), h / 2.))));
                    if let Some(i) = self.editor.selected {
                        self.reveal(i)
                    } else {
                        self.c = Camera::fit(&self.editor.map, self.size)
                    }
                }
            }
            VK_D => self.duplicate(),
            VK_P if self.editor.first_selected().is_some() => {
                self.editor.styling = !self.editor.styling
            }
            VK_F5 => self.editor.style(StyleChange::Color),
            VK_F4 => self.editor.style(StyleChange::Symbol),
            VK_F6 => self.editor.style(StyleChange::Compact),
            VK_F7 => self.editor.style(StyleChange::Fold),
            VK_F10 => self.editor.select_named(),
            VK_F11 => self.editor.style(StyleChange::Reset),
            VK_L | VK_H | VK_F8 => {
                if key != VK_L && self.editor.group.len() < 2 {
                    return;
                }
                self.editor.arrange(match key {
                    VK_H => Layout::Row,
                    VK_F8 => Layout::Column,
                    _ => Layout::Graph,
                });
                self.c = Camera::fit(
                    &self.editor.map,
                    workspace(self.size, self.editor.inspector()),
                )
            }
            VK_G => self.editor.snap = !self.editor.snap,
            VK_M => self.editor.minimap = !self.editor.minimap,
            _ => {}
        }
    }
    fn duplicate(&mut self) {
        self.editor.duplicate();
        if !self.editor.group.is_empty() {
            self.c = Camera::fit(&self.editor.map, self.size)
        }
        if let Some(i) = self.editor.selected {
            self.reveal(i)
        }
    }
    fn reveal(&mut self, i: usize) {
        self.editor.edge = None;
        self.editor.no_match = false;
        self.editor.select([i].into());
        let n = &self.editor.map.nodes[i];
        let (w, h) = workspace(self.size, self.editor.inspector());
        self.c.z = self
            .c
            .z
            .clamp(0.8, ((w - 32.) / W).min((h - 160.) / H).max(0.8));
        self.c.offset = (
            center_x(w) - (n.x + W / 2.) * self.c.z,
            h / 2. - (n.y + n.height() / 2.) * self.c.z,
        );
    }
    fn find_next(&mut self) -> bool {
        self.editor.no_match = false;
        let query = self.query.trim().to_lowercase();
        if self.drag.is_some() || query.is_empty() {
            return false;
        }
        let len = self.editor.map.nodes.len();
        let start = self.editor.selected.map_or(0, |i| i + 1);
        for i in (0..len).map(|k| (k + start) % len) {
            let n = &self.editor.map.nodes[i];
            if (0..FIELDS.len()).any(|j| n.field(j).to_lowercase().contains(&query)) {
                self.reveal(i);
                return true;
            }
        }
        self.editor.no_match = true;
        true
    }
}
fn context_menu(hwnd: HWND, l: LPARAM, card: bool) -> Result<()> {
    unsafe {
        let menu = CreatePopupMenu()?;
        let result = (|| -> Result<i32> {
            let group =
                STATE.with_borrow(|s| s.as_ref().is_some_and(|s| !s.editor.group.is_empty()));
            if card {
                if !group {
                    AppendMenuW(menu, MF_STRING, 1, w!("Переименовать\tF2"))?;
                }
                AppendMenuW(menu, MF_STRING, 4, w!("Копировать\tCtrl+C"))?;
                AppendMenuW(menu, MF_STRING, 2, w!("Дублировать\tCtrl+D"))?;
            }
            AppendMenuW(
                menu,
                MF_STRING,
                3,
                if group {
                    w!("Удалить выбранные\tDel")
                } else if card {
                    w!("Удалить карточку\tDel")
                } else {
                    w!("Удалить связь\tDel")
                },
            )?;
            let mut at = POINT {
                x: l.0 as i16 as i32,
                y: (l.0 >> 16) as i16 as i32,
            };
            ClientToScreen(hwnd, &mut at).ok()?;
            Ok(TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY,
                at.x,
                at.y,
                0,
                hwnd,
                None,
            )
            .0)
        })();
        DestroyMenu(menu)?;
        match result? {
            4 => update(|s| {
                s.canvas_command(VK_C);
                false
            }),
            1 => open_field(hwnd, 0),
            2 => update(|s| {
                s.duplicate();
                true
            }),
            3 => update(|s| {
                s.editor.delete();
                true
            }),
            _ => {}
        }
        Ok(())
    }
}
fn stop_motion(hwnd: HWND) {
    if STATE.with_borrow_mut(|s| s.as_mut().is_some_and(|s| s.motion.take().is_some())) {
        unsafe {
            let _ = KillTimer(hwnd, 2);
        }
    }
}
fn action(hwnd: HWND, button: Tool, l: LPARAM) {
    if STATE.with_borrow(|s| s.as_ref().is_none_or(|s| s.drag.is_some())) {
        return;
    }
    match button {
        Tool::Node(row) => update(|s| {
            let i = s
                .editor
                .scroll
                .min(s.editor.map.nodes.len().saturating_sub(rows(s.size.1)))
                + row;
            if i >= s.editor.map.nodes.len() {
                return false;
            }
            s.reveal(i);
            true
        }),
        Tool::Project | Tool::Canvas => unsafe {
            let menu = GetSubMenu(MENUS.get(), i32::from(button == Tool::Canvas));
            let mut at = POINT {
                x: l.0 as i16 as i32,
                y: (l.0 >> 16) as i16 as i32,
            };
            if ClientToScreen(hwnd, &mut at).as_bool() {
                let id = TrackPopupMenu(menu, TPM_RETURNCMD, at.x, at.y, 0, hwnd, None).0 as usize;
                if id >= 201 {
                    SendMessageW(hwnd, WM_COMMAND, WPARAM(id), LPARAM(0));
                } else if (files::NEW..=files::CLOSE).contains(&id) {
                    files::command(hwnd, id)
                }
            }
        },
        Tool::Search => open_field(hwnd, SEARCH),
        Tool::Export => files::command(hwnd, files::EXPORT),
        Tool::Add => {
            let p = STATE.with_borrow(|s| {
                let s = s.as_ref().unwrap();
                let (w, h) = workspace(s.size, s.editor.inspector());
                s.c.world((center_x(w) - W * s.c.z / 2., h / 2.))
            });
            choose(hwnd, l, None, p)
        }
        _ => update(|s| {
            let size = workspace(s.size, s.editor.inspector());
            let center = (center_x(size.0), size.1 / 2.);
            match button {
                Tool::Theme => {
                    s.renderer.theme();
                    caption(hwnd, s.renderer.light)
                }
                Tool::Undo | Tool::Redo => s.editor.history(button == Tool::Redo),
                _ => {
                    let mut target = s.c;
                    match button {
                        Tool::Fit => target = Camera::fit(&s.editor.map, size),
                        Tool::Reset => target.zoom(center, 1. / target.z),
                        Tool::Plus => target.zoom(center, 1.25),
                        Tool::Minus => target.zoom(center, 0.8),
                        _ => return false,
                    }
                    let animated = windows::UI::ViewManagement::UISettings::new()
                        .and_then(|u| u.AnimationsEnabled())
                        .unwrap_or(false)
                        && !std::env::args().any(|a| a == "--no-motion");
                    if animated && unsafe { SetTimer(hwnd, 2, 16, None) } != 0 {
                        s.motion = Some((s.c, target, std::time::Instant::now()));
                        return false;
                    }
                    s.c = target;
                }
            }
            true
        }),
    }
}
