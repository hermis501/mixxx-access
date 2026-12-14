//! Starts Mixxx with the Mixxx Access plugin enabled. Qt picks the plugin up from
//! environment variables, so the Mixxx installation itself is never modified.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use crate::config::General;

/// Directory containing `generic/mixxxaccess.dll`. Looked up next to the exe
/// (installed layout), then in the plugin's CMake build dir (development).
pub fn plugin_dir() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let mut candidates = vec![exe_dir.join("plugins")];
    // target/{debug,release}/mixxxaccess.exe -> ../../../plugin/build/plugins
    if let Some(repo) = exe_dir.ancestors().nth(3) {
        candidates.push(repo.join("plugin").join("build").join("plugins"));
    }
    candidates.into_iter().find(|dir| dir.join("generic").join("mixxxaccess.dll").exists())
}

/// 128-bit random hex token. `RandomState` is seeded from the OS RNG.
/// Tests can set MIXXXACCESS_TEST_TOKEN to connect their own client to the
/// plugin alongside the app (the bridge accepts several clients).
pub fn random_token() -> String {
    if let Ok(token) = std::env::var("MIXXXACCESS_TEST_TOKEN")
        && token.len() >= 16
    {
        return token;
    }
    let mut token = String::new();
    for _ in 0..2 {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u64(std::process::id() as u64);
        token.push_str(&format!("{:016x}", hasher.finish()));
    }
    token
}

pub fn launch(general: &General, plugin_dir: &Path, token: &str) -> std::io::Result<Child> {
    let mut plugin_path = plugin_dir.as_os_str().to_owned();
    if let Some(existing) = std::env::var_os("QT_PLUGIN_PATH") {
        plugin_path.push(";");
        plugin_path.push(existing);
    }
    let mut command = Command::new(&general.mixxx_path);
    command
        .args(&general.mixxx_args)
        .env("QT_PLUGIN_PATH", plugin_path)
        .env("QT_QPA_GENERIC_PLUGINS", "mixxxaccess")
        .env("MIXXXACCESS_TOKEN", token)
        .env("MIXXXACCESS_PORT", general.port.to_string())
        .env("MIXXXACCESS_LOG_DIR", crate::applog::log_dir());
    if let Some(dir) = Path::new(&general.mixxx_path).parent() {
        command.current_dir(dir);
    }
    command.spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_unique_hex() {
        let a = random_token();
        let b = random_token();
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }
}
