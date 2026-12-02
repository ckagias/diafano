//! A small log in `%LOCALAPPDATA%\Diafano\diafano.log`, for finding out why the taskbar
//! did not change. It only gets a few lines per run.

use std::io::Write;

pub fn write(line: &str) {
    let Some(dir) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let path = std::path::Path::new(&dir).join("Diafano").join("diafano.log");
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "[{} {}] {line}", env!("CARGO_PKG_NAME"), std::process::id());
    }
}
