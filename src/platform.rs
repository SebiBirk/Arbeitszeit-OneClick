use crate::{
    paths,
    store::{Result, Store},
};
use chrono::{Duration, Local};
use std::{
    ffi::OsString,
    fs, io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr::{null, null_mut},
    time::{Duration as StdDuration, Instant},
};
use windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, IPersistFile,
        },
        UI::Shell::{IShellLinkW, ShellLink},
    },
    core::{Interface, PCWSTR},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, WAIT_ABANDONED,
        WAIT_OBJECT_0,
    },
    System::{
        Com::CoTaskMemFree,
        LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories},
        Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW},
        SystemInformation::GetTickCount,
        Threading::{CREATE_NO_WINDOW, CreateMutexW, ReleaseMutex, WaitForSingleObject},
    },
    UI::{
        Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
        Shell::{
            FOLDERID_LocalAppData, FOLDERID_Startup, NIF_ICON, NIF_INFO, NIF_TIP, NIIF_INFO,
            NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, SHGetKnownFolderPath,
            Shell_NotifyIconW, ShellExecuteW,
        },
        WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, HWND_MESSAGE, IDI_INFORMATION, LoadIconW, MB_ICONERROR,
            MB_OK, MessageBoxW, SW_SHOWNORMAL,
        },
    },
};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

pub fn restrict_dll_search() -> io::Result<()> {
    // Restrict implicit runtime DLL loads to Windows' system directory.
    if unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn idle() -> Duration {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // The buffer is initialized to the size required by GetLastInputInfo.
    unsafe {
        if GetLastInputInfo(&mut info) == 0 {
            return Duration::zero();
        }
        Duration::milliseconds(i64::from(GetTickCount().wrapping_sub(info.dwTime)))
    }
}

pub struct Mutex(HANDLE);

impl Mutex {
    pub fn acquire(path: &Path, purpose: &str, wait_ms: u32) -> Result<Option<Self>> {
        // Same identifier for a canonical Windows path in both processes.
        let hash = path
            .to_string_lossy()
            .to_lowercase()
            .bytes()
            .fold(0xcbf29ce484222325_u64, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
            });
        Self::named(
            &format!(r"Local\ArbeitszeitRust-{purpose}-{hash:016x}"),
            wait_ms,
        )
    }

    fn named(name: &str, wait_ms: u32) -> Result<Option<Self>> {
        let name = wide(name);
        // The acquired handle is owned until this guard is dropped.
        unsafe {
            let handle = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
            if handle.is_null() {
                return Err(io::Error::last_os_error().into());
            }
            if GetLastError() != ERROR_ALREADY_EXISTS {
                return Ok(Some(Self(handle)));
            }
            match WaitForSingleObject(handle, wait_ms) {
                WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Some(Self(handle))),
                _ => {
                    CloseHandle(handle);
                    Ok(None)
                }
            }
        }
    }
}

impl Drop for Mutex {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}

pub fn data_lock() -> Result<Mutex> {
    Mutex::named("ArbeitszeitDataWrite", 5000)?
        .ok_or_else(|| io::Error::other("Die Arbeitszeitdateien werden gerade gespeichert.").into())
}

pub fn legacy_tracker_lock() -> Result<Mutex> {
    Mutex::named("ArbeitszeitTrackerLocal", 0)?.ok_or_else(|| {
        io::Error::other("Die bisherige Arbeitszeiterfassung ist noch aktiv.").into()
    })
}

fn known_folder(id: &windows_sys::core::GUID) -> io::Result<PathBuf> {
    let mut buffer = null_mut();
    // Shell returns an allocated, nul-terminated UTF-16 string on success.
    unsafe {
        let result = SHGetKnownFolderPath(id, 0, null_mut(), &mut buffer);
        let path = if result >= 0 && !buffer.is_null() {
            let length = (0..).take_while(|&index| *buffer.add(index) != 0).count();
            Ok(PathBuf::from(OsString::from_wide(
                std::slice::from_raw_parts(buffer, length),
            )))
        } else {
            Err(io::Error::other(format!(
                "Windows-Ordner konnte nicht ermittelt werden ({result:#x})."
            )))
        };
        CoTaskMemFree(buffer.cast());
        path
    }
}

pub fn local_app_data() -> io::Result<PathBuf> {
    known_folder(&FOLDERID_LocalAppData)
}

pub fn default_dir() -> Result<PathBuf> {
    Ok(local_app_data()?.join("Arbeitszeit-Rust"))
}

pub fn legacy_dir() -> Option<PathBuf> {
    let preferred = local_app_data().ok().map(|path| path.join("Arbeitszeit"));
    preferred
        .into_iter()
        .chain([PathBuf::from(r"C:\Arbeitszeit")])
        .filter_map(|path| {
            let table = crate::store::Table::read(&path.join("Arbeitszeiten.csv")).ok()?;
            if table.rows.is_empty()
                && ![
                    "state.json",
                    "taetigkeiten.json",
                    "Arbeitszeit_Taetigkeiten.csv",
                ]
                .iter()
                .any(|name| path.join(name).exists())
            {
                return None;
            }
            Some((table.rows.len(), path))
        })
        .max_by_key(|(count, _)| *count)
        .map(|(_, path)| path)
}

pub fn start_tracker(dir: &Path, installed: bool) -> Result<()> {
    if Mutex::acquire(dir, "Tracker", 0)?.is_none() {
        return Ok(());
    }
    let mut command = Command::new(std::env::current_exe()?);
    if installed {
        command.arg("--installed");
    }
    command
        .args(["--tracker", "--data-dir"])
        .arg(dir)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

pub fn autostart_allowed() -> bool {
    let key = wide(r"SOFTWARE\Policies\Arbeitszeit");
    let value = wide("DisableAutostart");
    let mut disabled = 0u32;
    let mut size = size_of::<u32>() as u32;
    // The DWORD buffer and its size match RRF_RT_REG_DWORD.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut disabled as *mut u32).cast(),
            &mut size,
        )
    };
    match result {
        0 => disabled == 0,
        2 | 3 => true, // Policy key or value absent.
        _ => false,
    }
}

fn startup_link(installed: bool) -> io::Result<PathBuf> {
    Ok(known_folder(&FOLDERID_Startup)?.join(if installed {
        "Arbeitszeit.lnk"
    } else {
        "Arbeitszeit Portable.lnk"
    }))
}

pub fn autostart_enabled(installed: bool) -> bool {
    autostart_allowed() && startup_link(installed).is_ok_and(|link| paths::open(&link).is_ok())
}

pub fn set_autostart(dir: &Path, enabled: bool, installed: bool) -> Result<()> {
    let link = startup_link(installed)?;
    let _parents = paths::file_path(&link)?;
    if !enabled {
        return match fs::remove_file(link) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        };
    }
    if !autostart_allowed() {
        return Err(io::Error::other(
            "Der Autostart ist durch die Computerrichtlinie deaktiviert.",
        )
        .into());
    }
    let executable = wide_path(&std::env::current_exe()?);
    let option = if installed { " --installed" } else { "" };
    let folder = wide_path(dir);
    let mut arguments = wide(&format!("--login{option} --data-dir \""));
    arguments.pop();
    let folder = &folder[..folder.len() - 1];
    arguments.extend_from_slice(folder);
    arguments.extend(std::iter::repeat_n(
        b'\\' as u16,
        folder
            .iter()
            .rev()
            .take_while(|&&value| value == b'\\' as u16)
            .count(),
    ));
    arguments.extend([b'"' as u16, 0]);
    let temporary =
        tempfile::NamedTempFile::with_suffix_in(".lnk", link.parent().expect("startup folder"))?
            .into_temp_path();
    let destination = wide_path(&temporary);
    // Initialize COM on the UI thread and balance successful initialization,
    // including S_FALSE when the shell integration already initialized it.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let saved = (|| -> windows::core::Result<()> {
            let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            shortcut.SetPath(PCWSTR(executable.as_ptr()))?;
            shortcut.SetArguments(PCWSTR(arguments.as_ptr()))?;
            shortcut
                .cast::<IPersistFile>()?
                .Save(PCWSTR(destination.as_ptr()), true)
        })();
        CoUninitialize();
        saved.map_err(|error| io::Error::other(error.to_string()))?;
    }
    paths::file_path(&link)?;
    temporary.persist(link)?;
    Ok(())
}

pub fn open_in_windows(path: &Path) -> Result<()> {
    if path.is_dir() {
        paths::directory(path, false)?;
    } else {
        paths::open(path)?;
        if path.extension().and_then(|extension| extension.to_str()) != Some("html") {
            return Err(io::Error::other("Ungültiges Berichtsformat.").into());
        }
    }
    let file = wide(&display_path(path));
    let verb = wide("open");
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize <= 32 {
        return Err(io::Error::other("Windows konnte den Bericht nicht öffnen.").into());
    }
    Ok(())
}

pub fn display_path(path: &Path) -> String {
    let name = path.to_string_lossy();
    if let Some(network) = name.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{network}")
    } else {
        name.strip_prefix(r"\\?\").unwrap_or(&name).to_owned()
    }
}

pub fn icon_rgba() -> Vec<u8> {
    let mut rgba = Vec::with_capacity(32 * 32 * 4);
    for y in 0_i32..32 {
        for x in 0_i32..32 {
            let dx = x - 16;
            let dy = y - 16;
            let radius = dx * dx + dy * dy;
            let ring = (87..=140).contains(&radius);
            let hands = (15..=16).contains(&x) && (9..=16).contains(&y)
                || (16..=22).contains(&x) && (15..=16).contains(&y);
            rgba.extend(if ring || hands {
                [91, 233, 190, 255]
            } else if radius <= 238 {
                [18, 30, 45, 255]
            } else {
                [0, 0, 0, 0]
            });
        }
    }
    rgba
}

pub fn show_error(error: &dyn std::error::Error) {
    eprintln!("{error}");
    let message = wide(&error.to_string());
    let title = wide("Arbeitszeit");
    // Both strings are null-terminated and remain alive for the call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[derive(Default)]
pub struct ReminderNotifier {
    window: HWND,
    until: Option<Instant>,
    retry_after: Option<Instant>,
}

impl ReminderNotifier {
    pub fn poll(&mut self, store: &Store) {
        let current = Instant::now();
        if self.until.is_some_and(|until| until <= current) {
            self.remove_icon();
        }
        if self.retry_after.is_some_and(|retry| retry > current) {
            return;
        }
        let now = Local::now().naive_local();
        if !store
            .todos()
            .is_ok_and(|todos| !todos.due_reminders(now).is_empty())
        {
            return;
        }

        if self.deliver(store, now).is_err() {
            self.retry_after = Some(current + StdDuration::from_secs(30));
        }
    }

    fn deliver(&mut self, store: &Store, now: chrono::NaiveDateTime) -> Result<()> {
        let _guard = data_lock()?;
        let mut todos = store.todos()?;
        let due = todos.due_reminders(now);
        let Some(first) = due.first() else {
            return Ok(());
        };
        let title = if due.len() == 1 {
            "To-do fällig".to_owned()
        } else {
            format!("{} To-dos fällig", due.len())
        };
        let list = todos.lists.iter().find(|list| list.id == first.list);
        let message = if due.len() == 1 {
            list.map(|list| format!("{} · {}", list.name, first.title))
                .unwrap_or_else(|| first.title.clone())
        } else {
            format!(
                "{} und {} weitere. Öffne Aufgaben in Arbeitszeit.",
                first.title,
                due.len() - 1
            )
        };
        if !self.show(&title, &message) {
            return Err("Windows hat die To-do-Erinnerung noch nicht angenommen.".into());
        }
        let ids: std::collections::HashSet<_> = due.iter().map(|todo| todo.id).collect();
        for item in &mut todos.items {
            if ids.contains(&item.id) {
                item.reminded = true;
            }
        }
        store.save_todos(&todos)
    }

    fn show(&mut self, title: &str, message: &str) -> bool {
        // The worker owns a separate notification-area icon and its window.
        unsafe {
            if self.window.is_null() {
                self.window = CreateWindowExW(
                    0,
                    wide("STATIC").as_ptr(),
                    std::ptr::null(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                );
                if self.window.is_null() {
                    return false;
                }
            }
            let mut icon = self.icon_data();
            if self.until.is_none() {
                icon.uFlags = NIF_ICON | NIF_TIP;
                icon.hIcon = LoadIconW(std::ptr::null_mut(), IDI_INFORMATION);
                notification_text(&mut icon.szTip, "Arbeitszeit · Aufgaben");
                if Shell_NotifyIconW(NIM_ADD, &icon) == 0 {
                    return false;
                }
            }
            icon.uFlags = NIF_INFO;
            icon.dwInfoFlags = NIIF_INFO;
            notification_text(&mut icon.szInfoTitle, title);
            notification_text(&mut icon.szInfo, message);
            self.until = Some(Instant::now() + StdDuration::from_secs(45));
            if Shell_NotifyIconW(NIM_MODIFY, &icon) == 0 {
                self.remove_icon();
                return false;
            }
            true
        }
    }

    fn icon_data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            ..Default::default()
        }
    }

    fn remove_icon(&mut self) {
        if self.until.take().is_some() {
            unsafe { Shell_NotifyIconW(NIM_DELETE, &self.icon_data()) };
        }
    }
}

impl Drop for ReminderNotifier {
    fn drop(&mut self) {
        self.remove_icon();
        if !self.window.is_null() {
            unsafe { DestroyWindow(self.window) };
        }
    }
}

fn notification_text(buffer: &mut [u16], text: &str) {
    let mut offset = 0;
    for character in text.chars().filter(|character| *character != '\0') {
        if offset + character.len_utf16() >= buffer.len() {
            break;
        }
        character.encode_utf16(&mut buffer[offset..]);
        offset += character.len_utf16();
    }
}
