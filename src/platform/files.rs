use super::*;
use crate::{export::markdown, storage::*};
use std::{
    fs, io,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::Win32::UI::Controls::Dialogs::*;

pub const NEW: usize = 101;
pub const OPEN: usize = 102;
pub const SAVE: usize = 103;
pub const AS: usize = 104;
pub const EXPORT: usize = 105;
pub const RESTORE: usize = 106;
pub const CLOSE: usize = 107;

pub struct Document {
    path: Option<PathBuf>,
    disk: Option<Vec<u8>>,
    baseline: Option<Map>,
    recovery: PathBuf,
    revision: u64,
}
fn folder() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("MindForge")
        .join("Recovery")
}
impl Document {
    pub fn new(editor: &Editor) -> Self {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        Self {
            path: None,
            disk: None,
            baseline: Some(editor.map.clone()),
            recovery: folder().join(format!("{}-{stamp}.mindforge.json", std::process::id())),
            revision: editor.revision,
        }
    }
    fn clear(&self) {
        if let Err(e) = fs::remove_file(&self.recovery)
            && e.kind() != io::ErrorKind::NotFound
        {
            eprintln!("Recovery cleanup: {e}")
        }
    }
    pub(super) fn changed(&self, s: &State) -> bool {
        self.baseline.as_ref() != Some(&s.editor.map)
    }
}
pub fn menu(hwnd: HWND) -> Result<()> {
    unsafe {
        let root = CreateMenu()?;
        let file = CreatePopupMenu()?;
        for (id, name) in [
            (NEW, "Создать\tCtrl+N"),
            (OPEN, "Открыть…\tCtrl+O"),
            (SAVE, "Сохранить\tCtrl+S"),
            (AS, "Сохранить как…\tCtrl+Shift+S"),
            (RESTORE, "Восстановить копию…"),
            (EXPORT, "Экспорт ТЗ в Markdown…\tCtrl+E"),
            (CLOSE, "Выход\tAlt+F4"),
        ] {
            AppendMenuW(file, MF_STRING, id, &HSTRING::from(name))?;
        }
        AppendMenuW(root, MF_POPUP, file.0 as usize, w!("Файл"))?;
        let edit = CreatePopupMenu()?;
        for (i, (_, name)) in EDIT_COMMANDS.iter().enumerate() {
            if i == 4 || i == 6 {
                AppendMenuW(edit, MF_SEPARATOR, 0, None)?
            }
            AppendMenuW(edit, MF_STRING, 201 + i, &HSTRING::from(*name))?;
        }
        AppendMenuW(root, MF_POPUP, edit.0 as usize, w!("Холст"))?;
        SetMenu(hwnd, root)?;
        Ok(())
    }
}
pub fn title(hwnd: HWND) {
    let label = STATE.with_borrow(|s| {
        let s = s.as_ref().unwrap();
        let name = s
            .doc
            .path
            .as_deref()
            .and_then(Path::file_name)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| s.editor.map.name.clone());
        format!(
            "{}{} — MindForge",
            if s.doc.changed(s) { "* " } else { "" },
            name
        )
    });
    unsafe {
        let _ = SetWindowTextW(hwnd, &HSTRING::from(label));
    }
}
pub fn tick(hwnd: HWND) {
    let mut refresh = false;
    STATE.with_borrow_mut(|state| {
        let Some(s) = state else { return };
        if s.drag.is_some() || s.doc.revision == s.editor.revision {
            return;
        }
        refresh = true;
        if !s.doc.changed(s) {
            s.doc.clear();
            s.doc.revision = s.editor.revision;
            return;
        }
        let result = (|| -> io::Result<()> {
            fs::create_dir_all(folder())?;
            let path = &s.doc.recovery;
            write(
                path,
                &encode(&s.editor.map)?,
                current(path)?.as_deref(),
                false,
            )
        })();
        match result {
            Ok(()) => s.doc.revision = s.editor.revision,
            Err(e) => eprintln!("Autosave: {e}"),
        }
    });
    if refresh {
        title(hwnd)
    }
}
fn picker(hwnd: HWND, id: usize) -> io::Result<Option<PathBuf>> {
    unsafe {
        let mut buf = [0u16; 32768];
        let open = matches!(id, OPEN | RESTORE);
        let export = id == EXPORT;
        let dir = folder();
        if id == RESTORE {
            fs::create_dir_all(&dir)?
        }
        let dir = HSTRING::from(dir.as_os_str());
        let mut dlg = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: hwnd,
            lpstrFilter: if export {
                w!("Markdown\0*.md\0")
            } else {
                w!("MindForge\0*.json;*.bak\0Все файлы\0*.*\0")
            },
            lpstrInitialDir: if id == RESTORE {
                PCWSTR(dir.as_ptr())
            } else {
                PCWSTR::null()
            },
            lpstrFile: PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrDefExt: if export {
                w!("md")
            } else {
                w!("mindforge.json")
            },
            Flags: OFN_EXPLORER
                | OFN_NOCHANGEDIR
                | OFN_PATHMUSTEXIST
                | if open {
                    OFN_FILEMUSTEXIST
                } else {
                    OFN_OVERWRITEPROMPT
                },
            ..Default::default()
        };
        let ok = if open {
            GetOpenFileNameW(&mut dlg)
        } else {
            GetSaveFileNameW(&mut dlg)
        };
        if !ok.as_bool() {
            let err = CommDlgExtendedError();
            return if err.0 == 0 {
                Ok(None)
            } else {
                Err(io::Error::other(format!("Диалог файлов: {err:?}")))
            };
        }
        let path = PathBuf::from(std::ffi::OsString::from_wide(
            &buf[..buf.iter().position(|v| *v == 0).unwrap()],
        ));
        if !open
            && !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(if export { "md" } else { "json" }))
        {
            return Err(io::Error::other("Выберите корректное расширение файла"));
        }
        Ok(Some(path))
    }
}
fn install(m: Map, path: Option<PathBuf>, bytes: Option<Vec<u8>>, recovered: bool) {
    update(|s| {
        s.doc.clear();
        let mut next = Editor::new(m);
        next.snap = s.editor.snap;
        next.minimap = s.editor.minimap;
        s.editor = next;
        s.doc = Document::new(&s.editor);
        s.doc.path = path;
        s.doc.disk = bytes;
        if recovered {
            s.doc.baseline = None;
            s.editor.revision += 1
        }
        s.c = Camera::fit(&s.editor.map, s.size);
        true
    })
}
fn ask(hwnd: HWND, text: &str) -> MESSAGEBOX_RESULT {
    unsafe {
        MessageBoxW(
            hwnd,
            &HSTRING::from(text),
            w!("MindForge"),
            MB_YESNOCANCEL | MB_ICONQUESTION,
        )
    }
}
fn save(hwnd: HWND, id: usize) -> io::Result<bool> {
    let (m, original, disk) = STATE.with_borrow(|s| {
        let s = s.as_ref().unwrap();
        (s.editor.map.clone(), s.doc.path.clone(), s.doc.disk.clone())
    });
    let mut dest = if id == SAVE { original.clone() } else { None };
    loop {
        let Some(path) = (if dest.is_some() {
            dest.take()
        } else {
            picker(hwnd, id)?
        }) else {
            return Ok(false);
        };
        let old = current(&path)?;
        if id == EXPORT {
            write(&path, markdown(&m).as_bytes(), old.as_deref(), false)?;
            return Ok(true);
        }
        if original.as_ref().is_some_and(|p| {
            p == &path || fs::canonicalize(p).is_ok_and(|a| Some(a) == fs::canonicalize(&path).ok())
        }) && old != disk
        {
            match ask(
                hwnd,
                "Файл изменён вне MindForge.\nДа — перечитать с диска и отбросить локальные изменения.\nНет — сохранить отдельную копию.",
            ) {
                IDYES => {
                    let bytes = old.ok_or_else(|| io::Error::other("Файл удалён"))?;
                    install(decode(&bytes)?, Some(path), Some(bytes), false);
                    return Ok(false);
                }
                IDNO => continue,
                _ => return Ok(false),
            }
        }
        let bytes = encode(&m)?;
        write(&path, &bytes, old.as_deref(), true)?;
        STATE.with_borrow_mut(|s| {
            let s = s.as_mut().unwrap();
            s.doc.clear();
            s.doc.path = Some(path);
            s.doc.disk = Some(bytes);
            s.doc.baseline = Some(m);
            s.doc.revision = s.editor.revision;
        });
        return Ok(true);
    }
}
fn perform(hwnd: HWND, id: usize) -> io::Result<()> {
    if matches!(id, SAVE | AS | EXPORT) {
        save(hwnd, id)?;
        return Ok(());
    }
    let mut incoming = None;
    if matches!(id, OPEN | RESTORE) {
        let Some(path) = picker(hwnd, id)? else {
            return Ok(());
        };
        let bytes = fs::read(&path)?;
        decode(&bytes)?;
        incoming = Some(path);
    }
    if STATE.with_borrow(|s| {
        let s = s.as_ref().unwrap();
        s.doc.changed(s)
    }) {
        match ask(hwnd, "Сохранить изменения проекта?") {
            IDYES => {
                if !save(hwnd, SAVE)? {
                    return Ok(());
                }
            }
            IDNO => {}
            _ => return Ok(()),
        }
    }
    if let Some(path) = incoming {
        let bytes = fs::read(&path)?;
        let map = decode(&bytes)?;
        let recovered = id == RESTORE
            || path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("bak"))
            || path.starts_with(folder());
        install(
            map,
            (!recovered).then_some(path),
            (!recovered).then_some(bytes),
            recovered,
        )
    } else if id == NEW {
        install(
            Map {
                version: 1,
                name: "Новый проект".into(),
                nodes: vec![],
                edges: vec![],
            },
            None,
            None,
            false,
        )
    } else if id == CLOSE {
        STATE.with_borrow(|s| s.as_ref().unwrap().doc.clear());
        unsafe {
            DestroyWindow(hwnd).map_err(io::Error::other)?;
        }
    }
    Ok(())
}
pub fn command(hwnd: HWND, id: usize) {
    if STATE.with_borrow(|s| s.as_ref().is_none_or(|s| s.drag.is_some())) {
        return;
    }
    close_field(hwnd, true);
    if let Err(e) = perform(hwnd, id) {
        unsafe {
            MessageBoxW(
                hwnd,
                &HSTRING::from(e.to_string()),
                w!("MindForge — ошибка"),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    if unsafe { IsWindow(hwnd) }.as_bool() {
        title(hwnd);
        update(|_| true)
    }
}
