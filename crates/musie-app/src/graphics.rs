//! Procura uma placa de vídeo. Serve só para decidir se vale baixar o componente:
//! quem confere se a placa funciona e compensa é a própria separação.

/// Nome da placa mais potente, ou `None` se não houver nenhuma de verdade.
#[cfg(windows)]
pub fn detect() -> Option<String> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
    };
    // SAFETY: as chamadas não recebem ponteiros nossos, e os objetos COM são contados.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    (0..)
        .map_while(|index| unsafe { factory.EnumAdapters1(index) }.ok())
        .filter_map(|adapter| unsafe { adapter.GetDesc1() }.ok())
        .filter(|card| card.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
        .max_by_key(|card| card.DedicatedVideoMemory)
        .map(|card| {
            let name = String::from_utf16_lossy(&card.Description);
            name.trim_end_matches('\0').trim().to_owned()
        })
}

#[cfg(target_os = "linux")]
pub fn detect() -> Option<String> {
    detect_in(std::path::Path::new("/"))
}

/// Os Macs com chip Apple têm a placa no próprio processador, com o nome dele.
#[cfg(target_os = "macos")]
pub fn detect() -> Option<String> {
    let output = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "machdep.cpu.brand_string"])
        .output()
        .ok()?;
    let name = String::from_utf8(output.stdout).ok()?;
    name.starts_with("Apple").then(|| name.trim().to_owned())
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn detect() -> Option<String> {
    None
}

#[cfg(target_os = "linux")]
fn detect_in(root: &std::path::Path) -> Option<String> {
    use std::fs;
    let entries = |path: &str| {
        let entries = fs::read_dir(root.join(path)).into_iter().flatten();
        entries.flatten().map(|entry| entry.path())
    };
    // O driver da NVIDIA informa o modelo; para as outras, basta a marca.
    let nvidia = entries("proc/driver/nvidia/gpus").find_map(|card| {
        let text = fs::read_to_string(card.join("information")).ok()?;
        let name = text.lines().find_map(|line| line.strip_prefix("Model:"))?;
        Some(name.trim().to_owned())
    });
    nvidia.or_else(|| {
        let vendors: Vec<_> = entries("sys/class/drm")
            .filter_map(|card| fs::read_to_string(card.join("device/vendor")).ok())
            .collect();
        [("0x10de", "NVIDIA"), ("0x1002", "AMD"), ("0x8086", "Intel")]
            .into_iter()
            .find(|(id, _)| vendors.iter().any(|vendor| vendor.trim() == *id))
            .map(|(_, name)| name.to_owned())
    })
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn finds_the_best_card() {
        let root = std::env::temp_dir().join(format!("musie-placa-{}", std::process::id()));
        let card = |name: &str, vendor: &str| {
            let device = root.join("sys/class/drm").join(name).join("device");
            fs::create_dir_all(&device).unwrap();
            fs::write(device.join("vendor"), format!("{vendor}\n")).unwrap();
        };
        assert_eq!(detect_in(&root), None);
        card("card0", "0x1af4");
        let virtual_only = detect_in(&root);
        card("card1", "0x8086");
        let integrated = detect_in(&root);
        card("card2", "0x1002");
        let dedicated = detect_in(&root);
        let nvidia = root.join("proc/driver/nvidia/gpus/0000:01:00.0");
        fs::create_dir_all(&nvidia).unwrap();
        let text = "Model: \t\t NVIDIA GeForce RTX 3060\nIRQ:   \t\t 80\n";
        fs::write(nvidia.join("information"), text).unwrap();
        let named = detect_in(&root);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(virtual_only, None);
        assert_eq!(integrated.as_deref(), Some("Intel"));
        assert_eq!(dedicated.as_deref(), Some("AMD"));
        assert_eq!(named.as_deref(), Some("NVIDIA GeForce RTX 3060"));
    }
}
