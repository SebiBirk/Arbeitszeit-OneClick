use crate::store::Result;
use chrono::Duration;
use std::{
    io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0,
    },
    System::{
        SystemInformation::GetTickCount,
        Threading::{CREATE_NO_WINDOW, CreateMutexW, ReleaseMutex, WaitForSingleObject},
    },
    UI::{
        Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
        WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
    },
};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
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

pub fn default_dir() -> Result<PathBuf> {
    let root = std::env::var_os("LOCALAPPDATA").ok_or_else(|| {
        io::Error::other("Windows hat keinen lokalen Anwendungsordner bereitgestellt.")
    })?;
    Ok(PathBuf::from(root).join("Arbeitszeit-Rust"))
}

pub fn legacy_dir() -> Option<PathBuf> {
    let preferred = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|path| path.join("Arbeitszeit"));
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
    let mut command = Command::new(std::env::current_exe()?);
    if installed {
        command.arg("--installed");
    }
    command
        .arg("--tracker")
        .arg("--data-dir")
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

const STARTUP_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
fn startup_name(installed: bool) -> &'static str {
    if installed {
        "ArbeitszeitOneClick"
    } else {
        "ArbeitszeitRust"
    }
}

pub fn autostart_enabled(installed: bool) -> bool {
    Command::new("reg.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["query", STARTUP_KEY, "/v", startup_name(installed)])
        .output()
        .is_ok_and(|output| output.status.success())
}

pub fn set_autostart(dir: &Path, enabled: bool, installed: bool) -> Result<()> {
    let mut command = Command::new("reg.exe");
    command.creation_flags(CREATE_NO_WINDOW);
    let name = startup_name(installed);
    if enabled {
        let executable = std::env::current_exe()?;
        let dir = display_path(dir);
        let installed_option = if installed { " --installed" } else { "" };
        let value = format!(
            r#""{}" --tray{installed_option} --data-dir "{}""#,
            executable.display(),
            dir
        );
        command.args([
            "add",
            STARTUP_KEY,
            "/v",
            name,
            "/t",
            "REG_SZ",
            "/d",
            &value,
            "/f",
        ]);
    } else {
        command.args(["delete", STARTUP_KEY, "/v", name, "/f"]);
    }
    if !command.output()?.status.success() {
        return Err(io::Error::other("Windows konnte den Autostart nicht ändern.").into());
    }
    Ok(())
}

pub fn open_in_windows(path: &Path) -> Result<()> {
    Command::new("explorer.exe")
        .arg(display_path(path))
        .spawn()?;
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
