//! Windows version information for mixxxaccess.exe (shown in the file's
//! properties). The version comes from Cargo.toml.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let mut resource = winresource::WindowsResource::new();
    resource
        .set("ProductName", "Mixxx Access")
        .set("FileDescription", "Mixxx Access - screen reader access for Mixxx")
        .set("ProductVersion", &display_version(&version))
        .set("OriginalFilename", "mixxxaccess.exe")
        .set("CompanyName", "Hermis Kasperavičius")
        .set("LegalCopyright", "Copyright (C) 2026 Hermis Kasperavičius");
    resource.compile().expect("compiling the version resource");
}

/// "1.0.0" -> "1.0", "1.2.3" -> "1.2.3": how the version is shown to users.
fn display_version(version: &str) -> String {
    match version.strip_suffix(".0") {
        Some(short) if short.matches('.').count() == 1 => short.to_string(),
        _ => version.to_string(),
    }
}
