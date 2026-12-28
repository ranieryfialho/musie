//! Casos de uso compartilhados pelo terminal e pela interface gráfica.

mod export;
mod graphics;
mod library;
mod separation;

use std::path::PathBuf;

use anyhow::Context;

pub use export::{ExportOptions, export};
pub use library::{Imported, Library, Origin, Plan, Tools};
pub use separation::{Outcome, separate};

/// Nome do arquivo do ONNX Runtime neste sistema.
pub const RUNTIME: &str = if cfg!(windows) {
    "onnxruntime.dll"
} else if cfg!(target_os = "macos") {
    "libonnxruntime.dylib"
} else {
    "libonnxruntime.so"
};

/// Pasta com a biblioteca, os modelos e os componentes baixados.
pub fn data_dir() -> anyhow::Result<PathBuf> {
    let folder = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    if let Some(path) = folder("XDG_DATA_HOME") {
        return Ok(PathBuf::from(path).join("musie"));
    }
    // No Windows, `musie` é a pasta do instalador. Esta é a que ele oferece apagar
    // junto com o aplicativo.
    if cfg!(windows) {
        let path = folder("LOCALAPPDATA").context("a variável LOCALAPPDATA não está definida")?;
        return Ok(PathBuf::from(path).join("app.musie.desktop"));
    }
    let home = folder("HOME").context("a variável HOME não está definida")?;
    let folder = if cfg!(target_os = "macos") {
        "Library/Application Support/app.musie.desktop"
    } else {
        ".local/share/musie"
    };
    Ok(PathBuf::from(home).join(folder))
}
