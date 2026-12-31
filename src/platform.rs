use crate::commands::Editor;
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
struct State {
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

            WM_COMMAND if l.0 == 0 && (files::NEW..=files::CLOSE).contains(&w.0) => {
                files::command(hwnd, w.0)
            }
            WM_CLOSE => files::command(hwnd, files::CLOSE),
            WM_TIMER if w.0 == 1 => files::tick(hwnd),
            WM_DESTROY => PostQuitMessage(0),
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
                        if (p.0 - o.x as f32) / s.dpi >= workspace(s.size, s.editor.selected).0 {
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
                            s.editor.selected = None
                        }
                    } else if s.drag.is_some() {
                        return false;
                    } else if ctrl && key == VK_D.0 {
                        s.duplicate();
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
                            s.editor.selected = Some(i);
                            context = Some(true)
                        }
                        Hit::Edge(i) => {
                            s.editor.edge = Some(i);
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
                            s.editor.selected = Some(i);
                            rename = true;
                        }
                        rename
                    });
                    if rename {
                        open_field(hwnd, 0);
                        return LRESULT(0);
                    }
                }
                let button = STATE.with_borrow(|slot| {
                    let s = slot.as_ref()?;
                    if s.drag.is_some() {
                        return None;
                    }
                    tool(workspace(s.size, s.editor.selected), pointer(l, s.dpi))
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
                            s.editor.selected = None;
                            s.editor.edge = Some(i);
                            return true;
                        }
                        Hit::Panel => {
                            s.c = Camera::fit(&s.editor.map, workspace(s.size, s.editor.selected));
                            return true;
                        }
                        Hit::Port(_, "in") => return false,
                        Hit::Port(i, key) => s.editor.wire = Some((i, key, s.c.world(p))),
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
                    s.editor.finish(msg != WM_LBUTTONUP);
                    if let Hit::Card(i) = a {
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
            WS_EX_NOREDIRECTIONBITMAP,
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
        files::menu(hwnd)?;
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
        let c = Camera::fit(&editor.map, workspace(size, editor.selected));
        let mut renderer = Renderer::new(hwnd)?;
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
                        if msg.wParam.0 == VK_TAB.0 as usize && i != SEARCH {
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
                        let (x, y) = s.c.screen((n.x + W, n.y + H));
                        if x > s.size.0 - SIDE - 12.
                            || y > s.size.1 - 80.
                            || s.c.screen((n.x, n.y)).1 < 0.
                        {
                            s.c = Camera::fit(&s.editor.map, workspace(s.size, s.editor.selected));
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
        let size = workspace(self.size, self.editor.selected);
        if p.0 >= size.0 && self.editor.selected.is_some() {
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
                    if i == SEARCH {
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
    unsafe {
        let Some((value, ((x, y), (w, h)), d)) = STATE.with_borrow(|s| {
            let s = s.as_ref()?;
            if s.drag.is_some() {
                return None;
            }
            if i == SEARCH {
                let (x, y) = panel(workspace(s.size, s.editor.selected));
                return Some((
                    HSTRING::from(&s.query),
                    ((x + 14., y + 8.), (PANEL.0 - 28., 36.)),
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
            WS_EX_CLIENTEDGE,
            w!("EDIT"),
            &value,
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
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
                let _ = SetFocus(child);
                SendMessageW(child, 0x00B1, WPARAM(0), LPARAM(-1));
            }
            Err(e) => eprintln!("CreateWindowExW EDIT: {e:?}"),
        }
    }
}

const SEARCH: usize = usize::MAX;
impl State {
    fn duplicate(&mut self) {
        self.editor.duplicate();
        if let Some(i) = self.editor.selected {
            self.reveal(i)
        }
    }
    fn reveal(&mut self, i: usize) {
        self.editor.edge = None;
        self.editor.no_match = false;
        self.editor.selected = Some(i);
        let n = &self.editor.map.nodes[i];
        let (w, h) = workspace(self.size, self.editor.selected);
        self.c.z = self
            .c
            .z
            .clamp(0.8, ((w - 32.) / W).min((h - 160.) / H).max(0.8));
        self.c.offset = (
            w / 2. - (n.x + W / 2.) * self.c.z,
            h / 2. - (n.y + H / 2.) * self.c.z,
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
            if card {
                AppendMenuW(menu, MF_STRING, 1, w!("Переименовать\tF2"))?;
                AppendMenuW(menu, MF_STRING, 2, w!("Дублировать\tCtrl+D"))?;
            }
            AppendMenuW(
                menu,
                MF_STRING,
                3,
                if card {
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
        Tool::Project => unsafe {
            let menu = GetSubMenu(GetMenu(hwnd), 0);
            let mut at = POINT {
                x: l.0 as i16 as i32,
                y: (l.0 >> 16) as i16 as i32,
            };
            if ClientToScreen(hwnd, &mut at).as_bool() {
                let id = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_NONOTIFY,
                    at.x,
                    at.y,
                    0,
                    hwnd,
                    None,
                )
                .0 as usize;
                if (files::NEW..=files::CLOSE).contains(&id) {
                    files::command(hwnd, id)
                }
            }
        },
        Tool::Search => open_field(hwnd, SEARCH),
        Tool::Export => files::command(hwnd, files::EXPORT),
        Tool::Add => {
            let p = STATE.with_borrow(|s| {
                let s = s.as_ref().unwrap();
                let (w, h) = workspace(s.size, s.editor.selected);
                s.c.world((w / 2. - W * s.c.z / 2., h / 2.))
            });
            choose(hwnd, l, None, p)
        }
        _ => update(|s| {
            let size = workspace(s.size, s.editor.selected);
            let center = (size.0 / 2., size.1 / 2.);
            match button {
                Tool::Theme => s.renderer.theme(),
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
