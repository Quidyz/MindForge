use crate::commands::Editor;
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
struct State {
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
            && let Err(e) = s.renderer.draw(&s.editor, &s.c, s.size, s.dpi)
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
        match msg {
            WM_DESTROY => PostQuitMessage(0),
            WM_SIZE | WM_SETTINGCHANGE | WM_DISPLAYCHANGE => {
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
            WM_KEYDOWN if w.0 == VK_HOME.0 as usize => update(|s| {
                s.c = Camera::fit(&s.editor.map, s.size);
                true
            }),
            WM_MOUSEWHEEL => {
                let mut o = POINT::default();
                if ClientToScreen(hwnd, &mut o).as_bool() {
                    update(|s| {
                        let p = pointer(l, 1.);
                        s.c.zoom(
                            ((p.0 - o.x as f32) / s.dpi, (p.1 - o.y as f32) / s.dpi),
                            1.12f32.powf((w.0 >> 16) as i16 as f32 / 120.),
                        );
                        true
                    })
                }
            }
            WM_KEYDOWN => {
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                let key = w.0 as u16;
                update(|s| {
                    if key == VK_ESCAPE.0 {
                        if s.drag.take().is_some() {
                            s.editor.finish(true)
                        } else {
                            s.editor.selected = None
                        }
                    } else if s.drag.is_some() {
                        return false;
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
                let mut at = None;
                update(|s| {
                    let p = pointer(l, s.dpi);
                    if s.drag.is_none() && hit(&s.editor.map, &s.c, s.size, p) == Hit::Background {
                        at = Some(s.c.world(p))
                    }
                    false
                });
                if let Some(p) = at {
                    choose(hwnd, l, None, p)
                }
            }
            WM_LBUTTONDOWN => {
                let mut capture = false;
                update(|s| {
                    if s.drag.is_some() {
                        return false;
                    }
                    let p = pointer(l, s.dpi);
                    let a = hit(&s.editor.map, &s.c, s.size, p);
                    match a {
                        Hit::Panel => {
                            s.c = Camera::fit(&s.editor.map, s.size);
                            return true;
                        }
                        Hit::Port(_, false) => return false,
                        Hit::Port(i, true) => s.editor.wire = Some((i, s.c.world(p))),
                        Hit::Card(i) => {
                            s.editor.selected = Some(i);
                            s.editor.begin()
                        }
                        Hit::Background => s.editor.selected = None,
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
                let Some((a, last)) = &mut s.drag else {
                    return false;
                };
                let p = pointer(l, s.dpi);
                let (x, y) = (p.0 - last.0, p.1 - last.1);
                *last = p;
                match a {
                    Hit::Card(i) => {
                        let n = &mut s.editor.map.nodes[*i];
                        n.x += x / s.c.z;
                        n.y += y / s.c.z
                    }
                    Hit::Port(i, _) => s.editor.wire = Some((*i, s.c.world(p))),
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
                    s.editor.finish(msg != WM_LBUTTONUP);
                    if msg == WM_LBUTTONUP
                        && let Hit::Port(i, true) = a
                    {
                        let p = pointer(l, s.dpi);
                        match hit(&s.editor.map, &s.c, s.size, p) {
                            Hit::Port(j, false) => s.editor.connect(i, j),
                            Hit::Background
                                if p.0 >= 0. && p.1 >= 0. && p.0 < s.size.0 && p.1 < s.size.1 =>
                            {
                                pending = Some((i, s.c.world(p)))
                            }
                            _ => {}
                        }
                    }
                    true
                });
                if msg != WM_CAPTURECHANGED && GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
                if let Some((i, p)) = pending {
                    choose(hwnd, l, Some(i), p)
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
            WS_EX_NOREDIRECTIONBITMAP,
            class.lpszClassName,
            w!("MindForge"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1120,
            760,
            None,
            None,
            class.hInstance,
            None,
        )?;
        let (size, dpi) = metrics(hwnd)?;
        let map = demo();
        let c = Camera::fit(&map, size);
        let mut renderer = Renderer::new(hwnd)?;
        let editor = Editor::new(map);
        renderer.draw(&editor, &c, size, dpi)?;
        STATE.replace(Some(State {
            editor,
            c,
            size,
            dpi,
            renderer,
            drag: None,
        }));
        let _ = ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        loop {
            match GetMessageW(&mut msg, None, 0, 0).0 {
                -1 => return Err(Error::from_win32()),
                0 => break,
                _ => {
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
fn choose(hwnd: HWND, l: LPARAM, source: Option<usize>, p: P) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let mut at = POINT {
            x: l.0 as i16 as i32,
            y: (l.0 >> 16) as i16 as i32,
        };
        if ClientToScreen(hwnd, &mut at).as_bool()
            && AppendMenuW(menu, MF_STRING, 1, w!("Элемент")).is_ok()
            && AppendMenuW(menu, MF_STRING, 2, w!("Экран")).is_ok()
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
            if matches!(choice, 1 | 2) {
                update(|s| {
                    s.editor.create(source, p, choice == 2);
                    if let Some(n) = s.editor.map.nodes.last() {
                        let (x, y) = s.c.screen((n.x + W, n.y + H));
                        if x > s.size.0 - 12. || y > s.size.1 - 80. || s.c.screen((n.x, n.y)).1 < 0.
                        {
                            s.c = Camera::fit(&s.editor.map, s.size);
                        }
                    }
                    true
                })
            }
        }
        let _ = DestroyMenu(menu);
    }
}
