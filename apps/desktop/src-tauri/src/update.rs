//! Atualização do próprio aplicativo, a partir da página de versões no GitHub. O
//! pacote só é instalado se a assinatura dele conferir com a chave de `tauri.conf.json`.

use std::sync::{Mutex, PoisonError};

use serde::Serialize;
use tauri::utils::config::BundleType;
use tauri::utils::platform::bundle_type;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::{Answer, App, percent};

/// Versão encontrada, à espera da confirmação do usuário.
#[derive(Default)]
pub struct Pending(Mutex<Option<Update>>);

#[derive(Serialize)]
pub struct Version {
    current: String,
    /// Se este pacote sabe se atualizar. O AppImage é trocado à mão.
    updatable: bool,
}

fn updatable() -> bool {
    matches!(
        bundle_type(),
        Some(BundleType::Deb | BundleType::Nsis | BundleType::App | BundleType::Dmg)
    )
}

#[tauri::command]
pub fn version(handle: AppHandle) -> Version {
    Version {
        current: handle.package_info().version.to_string(),
        updatable: updatable(),
    }
}

/// Número da versão nova, se houver.
#[tauri::command]
pub async fn check_update(
    handle: AppHandle,
    pending: State<'_, Pending>,
) -> Answer<Option<String>> {
    if !updatable() {
        return Ok(None);
    }
    let exiting = handle.clone();
    let updater = handle
        .updater_builder()
        // O instalador do Windows fecha o aplicativo sem passar pela saída normal.
        .on_before_exit(move || exiting.state::<App>().stop())
        .build();
    let found = match updater {
        Ok(updater) => updater.check().await,
        Err(error) => Err(error),
    }
    .map_err(|error| format!("não foi possível procurar atualizações: {error}"))?;
    let version = found.as_ref().map(|update| update.version.clone());
    *pending.0.lock().unwrap_or_else(PoisonError::into_inner) = found;
    Ok(version)
}

/// Baixa, instala e abre de novo.
#[tauri::command]
pub async fn install_update(handle: AppHandle, pending: State<'_, Pending>) -> Answer<()> {
    let update = pending
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .ok_or("procure a atualização de novo")?;
    let mut progress = percent(&handle, "update-progress");
    let mut done = 0;
    update
        .download_and_install(
            |count, total| {
                done += count;
                if let Some(total) = total {
                    progress(done as f64 / total as f64);
                }
            },
            || {},
        )
        .await
        .map_err(|error| format!("não foi possível atualizar: {error}"))?;
    handle.request_restart();
    Ok(())
}
