//! Checks around starting Mixxx: already running, a Mixxx whose Qt can't load
//! our plugin, and confirming that the plugin really was loaded.

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{OpenEventW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::core::{HSTRING, PCWSTR, w};

/// Qt version the plugin is built with (plugin/CMakeLists.txt, Qt SDK used by
/// tools/build-release.ps1, which checks this value). Qt loads a plugin only
/// if the major version matches and its minor version is not newer.
pub const PLUGIN_QT_VERSION: (u16, u16) = (6, 5);

/// How long Qt gets to load the plugin. Qt loads generic plugins while the
/// GUI starts, before Mixxx shows any dialog, so this is generous.
const PLUGIN_LOAD_TIMEOUT: Duration = Duration::from_secs(30);

pub fn mixxx_running() -> bool {
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return false;
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = false;
    let mut ok = unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok();
    while ok {
        let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
        if name.eq_ignore_ascii_case("mixxx.exe") {
            found = true;
            break;
        }
        ok = unsafe { Process32NextW(snapshot, &mut entry) }.is_ok();
    }
    unsafe {
        let _ = CloseHandle(snapshot);
    }
    found
}

/// File version (major, minor, patch) of an exe or DLL.
pub fn file_version(path: &Path) -> Option<(u16, u16, u16)> {
    let name = HSTRING::from(path.as_os_str());
    unsafe {
        let size = GetFileVersionInfoSizeW(&name, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&name, None, size, data.as_mut_ptr().cast()).ok()?;
        let mut info: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        if !VerQueryValueW(data.as_ptr().cast(), w!("\\"), &mut info, &mut len).as_bool()
            || info.is_null()
        {
            return None;
        }
        let fixed = &*(info as *const VS_FIXEDFILEINFO);
        Some((
            (fixed.dwFileVersionMS >> 16) as u16,
            (fixed.dwFileVersionMS & 0xffff) as u16,
            (fixed.dwFileVersionLS >> 16) as u16,
        ))
    }
}

fn version_text(version: Option<(u16, u16, u16)>) -> String {
    match version {
        Some((a, b, c)) => format!("{a}.{b}.{c}"),
        None => "unknown version".to_string(),
    }
}

/// "Mixxx 2.5.6", from mixxx.exe's file version.
pub fn mixxx_description(mixxx_exe: &Path) -> String {
    format!("Mixxx {}", version_text(file_version(mixxx_exe)))
}

/// Refuses a Mixxx whose Qt can't load the plugin, before starting it.
/// Returns the message to speak, or None if it should work.
pub fn unsupported_reason(mixxx_exe: &Path) -> Option<String> {
    let qt_core = mixxx_exe.parent()?.join(format!("Qt{}Core.dll", PLUGIN_QT_VERSION.0));
    let (want_major, want_minor) = PLUGIN_QT_VERSION;
    let compatible = match file_version(&qt_core) {
        Some((major, minor, _)) => major == want_major && minor >= want_minor,
        // No Qt6Core.dll next to mixxx.exe: a different Qt major version (or a
        // static build), which can't load this plugin.
        None => false,
    };
    if compatible {
        return None;
    }
    let qt = if qt_core.exists() {
        format!("Qt {}", version_text(file_version(&qt_core)))
    } else {
        "a different Qt version".to_string()
    };
    Some(format!(
        "{} is not supported by this version of Mixxx Access. \
         It uses {qt}, Mixxx Access needs Qt {want_major}.{want_minor} or newer within Qt {want_major}. \
         Please check for a Mixxx Access update.",
        mixxx_description(mixxx_exe)
    ))
}

/// Name of the event the plugin creates once Qt has loaded it. Must match
/// signalLoaded() in plugin/src/plugin.cpp.
pub fn plugin_loaded_event_name(token: &str) -> String {
    format!("Local\\MixxxAccessPluginLoaded-{}", &token[..token.len().min(16)])
}

pub enum PluginLoad {
    Loaded,
    /// Mixxx is running but Qt didn't load the plugin.
    NotLoaded,
    /// Mixxx exited before loading it.
    MixxxExited,
}

pub fn wait_for_plugin(token: &str, mixxx_alive: impl Fn() -> bool) -> PluginLoad {
    let name = HSTRING::from(plugin_loaded_event_name(token));
    let deadline = Instant::now() + PLUGIN_LOAD_TIMEOUT;
    loop {
        if let Ok(handle) = unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(name.as_ptr())) } {
            close(handle);
            return PluginLoad::Loaded;
        }
        if !mixxx_alive() {
            return PluginLoad::MixxxExited;
        }
        if Instant::now() >= deadline {
            return PluginLoad::NotLoaded;
        }
        thread::sleep(Duration::from_millis(250));
    }
}

fn close(handle: HANDLE) {
    unsafe {
        let _ = CloseHandle(handle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_name_uses_token_prefix() {
        assert_eq!(
            plugin_loaded_event_name("0123456789abcdef0123456789abcdef"),
            "Local\\MixxxAccessPluginLoaded-0123456789abcdef"
        );
    }

    #[test]
    fn reads_versions_of_system_files() {
        let kernel32 = Path::new(&std::env::var("SystemRoot").unwrap())
            .join("System32")
            .join("kernel32.dll");
        assert!(file_version(&kernel32).is_some());
        assert!(file_version(Path::new("C:\\does\\not\\exist.dll")).is_none());
    }
}
