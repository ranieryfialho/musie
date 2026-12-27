#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod jobs;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use jobs::{Job, Jobs};
use musie_app::{ExportOptions, Library, Tools};
use musie_domain::Mix;
use musie_engine::{Player, PlayerState};
use musie_store::Song;
use serde::Serialize;
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};

struct App {
    library: Arc<Library>,
    player: Player,
    jobs: Jobs,
}

/// Erro em texto, pronto para ser mostrado na interface.
type Answer<T> = Result<T, String>;

fn text(error: anyhow::Error) -> String {
    format!("{error:#}")
}

#[derive(Serialize)]
struct OpenedSong {
    song: Song,
    mix: Mix,
}

#[tauri::command(async)]
fn library_songs(app: State<'_, App>) -> Answer<Vec<Song>> {
    app.library.songs().map_err(text)
}

#[tauri::command(async)]
fn open_song(app: State<'_, App>, id: String) -> Answer<OpenedSong> {
    let open = || {
        let song = app.library.song(&id)?;
        let mix = app.library.mix(&id)?;
        app.player.open(&app.library.stems(&id), mix.clone())?;
        Ok(OpenedSong { song, mix })
    };
    open().map_err(text)
}

#[tauri::command(async)]
fn close_song(app: State<'_, App>) {
    app.player.close();
}

/// Bytes crus: as formas de onda das quatro faixas, uma após a outra.
#[tauri::command(async)]
fn song_peaks(app: State<'_, App>, id: String) -> Answer<Response> {
    app.library.peaks(&id).map(Response::new).map_err(text)
}

#[tauri::command(async)]
fn remove_song(app: State<'_, App>, id: String) -> Answer<()> {
    app.library.remove(&id).map_err(text)
}

#[tauri::command]
fn play(app: State<'_, App>) {
    app.player.play();
}

#[tauri::command]
fn pause(app: State<'_, App>) {
    app.player.pause();
}

#[tauri::command]
fn seek(app: State<'_, App>, position: f64) {
    app.player.seek(position);
}

#[tauri::command]
fn set_mix(app: State<'_, App>, mix: Mix) {
    app.player.set_mix(mix);
}

#[tauri::command]
fn player_state(app: State<'_, App>) -> PlayerState {
    app.player.state()
}

#[tauri::command(async)]
fn save_mix(app: State<'_, App>, id: String, mix: Mix) -> Answer<()> {
    app.library.save_mix(&id, &mix.sanitized()).map_err(text)
}

#[tauri::command]
fn jobs(app: State<'_, App>) -> Vec<Job> {
    app.jobs.list()
}

#[tauri::command]
fn import_songs(app: State<'_, App>, paths: Vec<PathBuf>) {
    app.jobs.add(paths);
}

#[tauri::command]
fn cancel_job(app: State<'_, App>, id: u64) {
    app.jobs.cancel(id);
}

#[tauri::command(async)]
fn model_ready(app: State<'_, App>) -> bool {
    app.library.model_path().is_file()
}

#[tauri::command(async)]
fn install_model(app: State<'_, App>, path: PathBuf) -> Answer<()> {
    app.library.install_model(&path).map_err(text)
}

#[tauri::command(async)]
fn export_song(
    handle: AppHandle,
    app: State<'_, App>,
    id: String,
    mix: Mix,
    options: ExportOptions,
    target: PathBuf,
) -> Answer<()> {
    let mut shown = -1;
    musie_app::export(
        &app.library.stems(&id),
        &mix,
        &options,
        &target,
        |progress| {
            let percent = (progress * 100.0) as i32;
            if percent != shown {
                shown = percent;
                let _ = handle.emit("export-progress", percent);
            }
        },
    )
    .map_err(text)
}

fn setup(app: &AppHandle) -> anyhow::Result<App> {
    let root = app.path().data_dir()?.join("musie");
    let library = Arc::new(Library::open(&root)?);
    let executable = std::env::current_exe()?;
    let tools = Tools {
        worker: executable
            .parent()
            .context("pasta do aplicativo inválida")?
            .join(format!("musie-worker{}", std::env::consts::EXE_SUFFIX)),
        runtime: runtime_path(app, &root),
    };
    let jobs = Jobs::start(app.clone(), Arc::clone(&library), tools);
    Ok(App {
        library,
        player: Player::spawn(),
        jobs,
    })
}

/// O pacote instalado traz o ONNX Runtime; em desenvolvimento ele fica na pasta de dados.
fn runtime_path(app: &AppHandle, root: &Path) -> PathBuf {
    let bundled = app
        .path()
        .resource_dir()
        .map(|dir| dir.join("libonnxruntime.so"));
    match bundled {
        Ok(path) if path.is_file() => path,
        _ => root.join("lib/libonnxruntime.so"),
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let state = setup(app.handle())?;
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            library_songs,
            open_song,
            close_song,
            song_peaks,
            remove_song,
            play,
            pause,
            seek,
            set_mix,
            player_state,
            save_mix,
            jobs,
            import_songs,
            cancel_job,
            model_ready,
            install_model,
            export_song,
        ])
        .build(tauri::generate_context!())
        .expect("não foi possível iniciar o musie")
        .run(|app, event| {
            if let RunEvent::Exit = event
                && let Some(state) = app.try_state::<App>()
            {
                state.jobs.shutdown();
            }
        });
}
