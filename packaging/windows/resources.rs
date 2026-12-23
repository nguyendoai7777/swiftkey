//! Dùng chung cho `build.rs` của hai exe: icon (taskbar, Explorer) + VERSIONINFO (Properties, Task Manager).

/// `exe`: tên không đuôi; `description`: tên hiện ở Task Manager.
pub fn embed(exe: &str, description: &str) {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../packaging/windows/resources.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let icon = manifest.join("../../packaging/windows/swiftkey.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let version = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
    let mut parts = version.split('.').map(|part| part.parse::<u16>().unwrap_or(0));
    let (major, minor, patch) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let rc = out.join(format!("{exe}.rc"));
    // Đường dẫn trong .rc dùng `/`: `\` là ký tự thoát của trình dịch tài nguyên. Tài nguyên ICON đầu tiên là icon cửa sổ.
    let script = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "ProductName", "Swiftkey"
      VALUE "FileDescription", "{description}"
      VALUE "CompanyName", "Sandtechs"
      VALUE "LegalCopyright", "Copyright \251 2026 Sandtechs"
      VALUE "OriginalFilename", "{exe}.exe"
      VALUE "ProductVersion", "{version}"
      VALUE "FileVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 0x04B0
  END
END
"#,
        icon = icon.to_string_lossy().replace('\\', "/"),
    );
    std::fs::write(&rc, script).expect("write the .rc file");
    embed_resource::compile(&rc, embed_resource::NONE).manifest_optional().expect("compile the Windows resources");
}
