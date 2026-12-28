//! Componente WebGPU do ONNX Runtime, publicado pela Microsoft. Usa o Direct3D 12
//! no Windows, o Vulkan no Linux e o Metal no macOS, então serve para qualquer marca.

use std::fs::{self, File};
use std::path::Path;

use anyhow::{Context, Result};
use zip::ZipArchive;

/// A versão no nome faz o aplicativo baixar de novo quando ela mudar.
pub const FOLDER: &str = "webgpu-0.6.0";

pub const LIBRARY: &str = if cfg!(windows) {
    "onnxruntime_providers_webgpu.dll"
} else if cfg!(target_os = "macos") {
    "libonnxruntime_providers_webgpu.dylib"
} else {
    "libonnxruntime_providers_webgpu.so"
};

/// Endereço, tamanho e SHA-256 do pacote para este sistema.
pub const PUBLISHED: Option<(&str, u64, &str)> = if cfg!(all(windows, target_arch = "x86_64")) {
    Some((
        "https://files.pythonhosted.org/packages/0e/12/25312b2220bdf969a6cdc937e0faad9d6456cadbd602e88bced36f1011af/onnxruntime_ep_webgpu-0.6.0-py3-none-win_amd64.whl",
        18_122_790,
        "00853e242f74f4b9072e1620bce9222547c2f988265eb674b5749680c8d62fb9",
    ))
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some((
        "https://files.pythonhosted.org/packages/98/57/656e7b4071d754674fc9f749bcd9dc0229efc685b084ca71932a34d7cad4/onnxruntime_ep_webgpu-0.6.0-py3-none-manylinux_2_28_x86_64.whl",
        7_244_584,
        "791d991f2779ae23cdd273d4689413e798080cfa4b736012ec53da8cd14a7c79",
    ))
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some((
        "https://files.pythonhosted.org/packages/b7/36/87398c782af00f7f49efbff0b2e17f650b22788939e9b440a3e576ff73db/onnxruntime_ep_webgpu-0.6.0-py3-none-macosx_14_0_universal2.whl",
        5_069_045,
        "a4cb7f57f74dcebf6b420413dbc6c7624fa8153ff546dbff2a21109935274cc5",
    ))
} else {
    None
};

/// O que sai do pacote. O Direct3D de teste que vem junto só funciona no modo de
/// desenvolvedor do Windows, então fica de fora.
const FILES: &[&str] = if cfg!(windows) {
    &[LIBRARY, "dxcompiler.dll"]
} else {
    &[LIBRARY]
};

pub fn install(target: &Path, progress: &mut dyn FnMut(f64) -> Result<()>) -> Result<()> {
    let (url, bytes, sha256) = PUBLISHED.context("sem componente de vídeo para este sistema")?;
    let package = target.with_extension("baixando");
    let folder = target.with_extension("parcial");
    let result = (|| {
        let mut done = 0;
        musie_net::download(url, sha256, &package, &mut |count| {
            done += count;
            progress((done as f64 / bytes as f64).min(1.0))
        })
        .context("não foi possível baixar o componente da placa de vídeo")?;
        let mut archive = ZipArchive::new(File::open(&package)?)?;
        fs::create_dir_all(&folder)?;
        for name in FILES {
            let mut source = archive.by_name(&format!("onnxruntime_ep_webgpu/{name}"))?;
            std::io::copy(&mut source, &mut File::create(folder.join(name))?)?;
        }
        fs::rename(&folder, target)?;
        Ok(())
    })();
    let _ = fs::remove_file(&package);
    let _ = fs::remove_dir_all(&folder);
    result
}
