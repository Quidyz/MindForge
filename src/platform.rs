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
    map: Map,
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
            && let Err(e) = s.renderer.draw(&s.map, &s.c, s.size, s.dpi)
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
                s.c = Camera::fit(&s.map, s.size);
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
            WM_LBUTTONDOWN => {
                let mut capture = false;
                update(|s| {
                    let p = pointer(l, s.dpi);
                    match hit(&s.map, &s.c, s.size, p) {
                        Hit::Panel => {
                            s.c = Camera::fit(&s.map, s.size);
                            return true;
                        }
                        Hit::Port => {}
                        a => {
                            s.drag = Some((a, p));
                            capture = true
                        }
                    }
                    false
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
                if let Hit::Card(i) = a {
                    let n = &mut s.map.nodes[*i];
                    n.x += x / s.c.z;
                    n.y += y / s.c.z
                } else {
                    s.c.offset.0 += x;
                    s.c.offset.1 += y
                }
                true
            }),
            WM_LBUTTONUP | WM_CANCELMODE | WM_CAPTURECHANGED => {
                update(|s| {
                    s.drag = None;
                    false
                });
                if msg != WM_CAPTURECHANGED && GetCapture() == hwnd {
                    let _ = ReleaseCapture();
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
        renderer.draw(&map, &c, size, dpi)?;
        STATE.replace(Some(State {
            map,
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
