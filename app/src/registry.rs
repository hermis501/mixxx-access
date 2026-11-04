//! Finding Mixxx through the Windows registry, the same way the installer
//! does: the location chosen in the installer (if the user had to browse for
//! it), else the uninstall entry Mixxx's own installer registers.

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey,
    RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
};
use windows::core::{HSTRING, PWSTR};

/// Written by the installer ([Registry] in installer/mixxxaccess.iss) under
/// HKLM (all users) or HKCU (just me); removed by the uninstaller.
const APP_KEY: &str = r"Software\Mixxx Access";
const MIXXX_PATH_VALUE: &str = "MixxxPath";
const UNINSTALL_KEYS: [&str; 2] = [
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
];

fn read_string(root: HKEY, subkey: &str, value: &str) -> Option<String> {
    let (subkey, value) = (HSTRING::from(subkey), HSTRING::from(value));
    let mut size = 0u32;
    unsafe {
        if RegGetValueW(root, &subkey, &value, RRF_RT_REG_SZ, None, None, Some(&mut size))
            != ERROR_SUCCESS
        {
            return None;
        }
        let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
        if RegGetValueW(
            root,
            &subkey,
            &value,
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        ) != ERROR_SUCCESS
        {
            return None;
        }
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        Some(String::from_utf16_lossy(&buffer[..len]))
    }
}

fn subkey_names(root: HKEY, subkey: &str) -> Vec<String> {
    let mut key = HKEY::default();
    let mut names = Vec::new();
    unsafe {
        if RegOpenKeyExW(root, &HSTRING::from(subkey), None, KEY_READ, &mut key) != ERROR_SUCCESS {
            return names;
        }
        let mut index = 0;
        loop {
            let mut buffer = [0u16; 256];
            let mut len = buffer.len() as u32;
            if RegEnumKeyExW(key, index, Some(PWSTR(buffer.as_mut_ptr())), &mut len, None, None, None, None)
                != ERROR_SUCCESS
            {
                break;
            }
            names.push(String::from_utf16_lossy(&buffer[..len as usize]));
            index += 1;
        }
        let _ = RegCloseKey(key);
    }
    names
}

/// The Mixxx location recorded by the installer, current user first.
pub fn installer_mixxx_path() -> Option<String> {
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .find_map(|root| read_string(root, APP_KEY, MIXXX_PATH_VALUE))
        .filter(|path| !path.is_empty())
}

/// mixxx.exe from Mixxx's own uninstall entry (DisplayName "Mixxx").
pub fn registered_mixxx() -> Option<String> {
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        for uninstall in UNINSTALL_KEYS {
            for name in subkey_names(root, uninstall) {
                let entry = format!(r"{uninstall}\{name}");
                if read_string(root, &entry, "DisplayName").as_deref() != Some("Mixxx") {
                    continue;
                }
                if let Some(location) = read_string(root, &entry, "InstallLocation") {
                    let exe = std::path::Path::new(&location).join("mixxx.exe");
                    if exe.exists() {
                        return Some(exe.to_string_lossy().into_owned());
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_well_known_values() {
        let version = read_string(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "ProductName",
        );
        assert!(version.is_some_and(|v| v.contains("Windows")));
        assert!(read_string(HKEY_LOCAL_MACHINE, r"SOFTWARE\Does\Not\Exist", "x").is_none());
        assert!(!subkey_names(HKEY_LOCAL_MACHINE, UNINSTALL_KEYS[0]).is_empty());
    }
}
