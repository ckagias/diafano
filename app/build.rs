//! Embeds the icon and version information in diafano.exe, so Windows shows Diafano's name
//! and icon in Task Manager, Startup apps, search and Settings. Uses `rc.exe` from the
//! Windows SDK; without it the build still works, just without them.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = manifest.join("../assets/diafano.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-changed=build.rs");

    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe not found: diafano.exe will have no icon or version info");
        return;
    };

    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let mut numbers: Vec<u16> = version.split(['.', '-']).filter_map(|p| p.parse().ok()).collect();
    numbers.resize(4, 0);
    let commas = numbers.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
    let script = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {commas}
PRODUCTVERSION {commas}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Diafano"
      VALUE "FileDescription", "Diafano"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "diafano"
      VALUE "OriginalFilename", "diafano.exe"
      VALUE "ProductName", "Diafano"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        icon = icon.display().to_string().replace('\\', "\\\\"),
    );

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc_file = out.join("diafano.rc");
    let res_file = out.join("diafano.res");
    std::fs::write(&rc_file, script).unwrap();
    let status = Command::new(&rc)
        .args(["/nologo", "/fo"])
        .arg(&res_file)
        .arg(&rc_file)
        .status();
    match status {
        Ok(status) if status.success() => {
            println!("cargo:rustc-link-arg-bins={}", res_file.display());
        }
        _ => println!("cargo:warning=rc.exe failed: diafano.exe will have no icon or version info"),
    }
}

/// The newest x64 `rc.exe` in the Windows 10/11 SDK.
fn find_rc() -> Option<PathBuf> {
    let bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(bin)
        .ok()?
        .flatten()
        .map(|e| e.path().join("x64").join("rc.exe"))
        .filter(|p| p.exists())
        .collect();
    versions.sort();
    versions.pop()
}
