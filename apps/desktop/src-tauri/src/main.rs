#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod jobs;
mod update;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, ensure};
use jobs::{Input, Job, Jobs};
use musie_app::{ExportOptions, Library, Plan, Tools};
use musie_domain::{Analysis, Language, Lyrics, Mix, Model, Transcriber};
use musie_engine::{Player, PlayerState};
use musie_import::{Found, Link, TOOLS_BYTES, Toolbox, Track, resolve};
use musie_model::Package;
use musie_store::{Item, Playlist, Song};
use serde::Serialize;
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};

struct App {
    library: Arc<Library>,
    player: Player,
    jobs: Jobs,
    links: Arc<Toolbox>,
    tools: Tools,
    /// Música aberta no player.
    current: Mutex<Option<String>>,
    /// Cancela o reconhecimento de letra em andamento.
    transcription: Mutex<Arc<AtomicBool>>,
    /// Cancela o download pedido na tela de modelos.
    download_cancelled: AtomicBool,
}

impl App {
    /// Interrompe o que estiver em andamento antes de fechar.
    fn stop(&self) {
        replace_transcription(self, Arc::default());
        self.jobs.shutdown();
    }
}

/// Erro em texto, pronto para ser mostrado na interface.
pub type Answer<T> = Result<T, String>;

fn text(error: anyhow::Error) -> String {
    format!("{error:#}")
}

#[derive(Serialize)]
struct OpenedSong {
    song: Song,
    mix: Mix,
    /// Ausente enquanto a música não for analisada.
    analysis: Option<Analysis>,
    /// Ausente enquanto a letra não for reconhecida.
    lyrics: Option<Lyrics>,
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
        let analysis = app.library.analysis(&id)?;
        let lyrics = app.library.lyrics(&id)?;
        let mut current = app.current.lock().unwrap_or_else(PoisonError::into_inner);
        app.player.open(&app.library.stems(&id), mix.clone())?;
        if let Some(analysis) = &analysis {
            app.player.set_beats(analysis.pulse().to_vec());
        }
        *current = Some(id);
        Ok(OpenedSong {
            song,
            mix,
            analysis,
            lyrics,
        })
    };
    open().map_err(text)
}

/// Reconhece batidas e acordes de uma música que ainda não passou por isso.
#[tauri::command(async)]
fn analyze_song(app: State<'_, App>, id: String) -> Answer<Analysis> {
    app.library
        .install(&[Package::Beats, Package::Chords], |_| Ok(()))
        .map_err(text)?;
    let analysis = app
        .library
        .analyze(&id, &app.tools, &AtomicBool::new(false))
        .map_err(text)?
        .unwrap_or_default();
    // O usuário pode ter aberto outra música enquanto isso.
    let current = app.current.lock().unwrap_or_else(PoisonError::into_inner);
    if current.as_ref() == Some(&id) {
        app.player.set_beats(analysis.pulse().to_vec());
    }
    Ok(analysis)
}

/// Andamento do reconhecimento de letra.
#[derive(Clone, Serialize)]
struct Transcribing {
    /// Ainda baixando o modelo.
    installing: bool,
    percent: i32,
}

/// Reconhece a letra, baixando o modelo se faltar. `None` se for cancelado.
#[tauri::command(async)]
fn transcribe_song(
    handle: AppHandle,
    app: State<'_, App>,
    id: String,
    model: Transcriber,
    language: Option<Language>,
) -> Answer<Option<Lyrics>> {
    let cancelled = Arc::new(AtomicBool::new(false));
    // Só um por vez: um pedido novo cancela o anterior.
    replace_transcription(&app, Arc::clone(&cancelled));
    let mut shown = None;
    let mut report = |installing, progress: f64| {
        let percent = (progress * 100.0) as i32;
        if shown != Some((installing, percent)) {
            shown = Some((installing, percent));
            let _ = handle.emit(
                "lyrics-progress",
                Transcribing {
                    installing,
                    percent,
                },
            );
        }
    };
    let installed = app.library.install(&[Package::Lyrics(model)], |done| {
        ensure!(!cancelled.load(Ordering::Relaxed), "cancelado");
        report(true, done);
        Ok(())
    });
    if cancelled.load(Ordering::Relaxed) {
        return Ok(None);
    }
    installed.map_err(text)?;
    app.library
        .transcribe(&id, model, language, &app.tools, &cancelled, |done| {
            report(false, done);
        })
        .map_err(text)
}

fn replace_transcription(app: &App, next: Arc<AtomicBool>) {
    let mut current = app
        .transcription
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    std::mem::replace(&mut *current, next).store(true, Ordering::Relaxed);
}

#[tauri::command(async)]
fn cancel_transcription(app: State<'_, App>) {
    replace_transcription(&app, Arc::default());
}

/// Guarda a letra corrigida e a devolve como ficou.
#[tauri::command(async)]
fn save_lyrics(app: State<'_, App>, id: String, lyrics: Lyrics) -> Answer<Lyrics> {
    app.library.save_lyrics(&id, lyrics).map_err(text)
}

#[tauri::command(async)]
fn close_song(app: State<'_, App>) {
    let mut current = app.current.lock().unwrap_or_else(PoisonError::into_inner);
    *current = None;
    app.player.close();
}

/// Bytes crus: as formas de onda das faixas, uma após a outra.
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
fn import_songs(app: State<'_, App>, paths: Vec<PathBuf>, plan: Plan) {
    app.jobs
        .add(paths.into_iter().map(Input::File).collect(), plan);
}

#[tauri::command(async)]
fn link_tools_ready(app: State<'_, App>) -> bool {
    app.links.ready()
}

#[tauri::command(async)]
fn install_link_tools(handle: AppHandle, app: State<'_, App>) -> Answer<()> {
    let mut progress = percent(&handle, "link-tools-progress");
    app.links
        .install(|done| {
            progress(done);
            Ok(())
        })
        .map_err(text)
}

#[tauri::command(async)]
fn resolve_link(app: State<'_, App>, link: String) -> Answer<Found> {
    Link::parse(&link)
        .and_then(|link| resolve(&link, &app.links))
        .map_err(text)
}

#[tauri::command]
fn import_video(
    app: State<'_, App>,
    id: String,
    title: String,
    artist: Option<String>,
    plan: Plan,
) {
    app.jobs.add(vec![Input::Video { id, title, artist }], plan);
}

#[tauri::command(async)]
fn playlists(app: State<'_, App>) -> Answer<Vec<Playlist>> {
    app.library.playlists().map_err(text)
}

/// Cria a playlist e põe as músicas na fila. Devolve o identificador.
#[tauri::command(async)]
fn import_playlist(
    app: State<'_, App>,
    name: String,
    tracks: Vec<Track>,
    plan: Plan,
) -> Answer<i64> {
    let items: Vec<_> = tracks
        .into_iter()
        .map(|track| Item {
            id: 0,
            source: track.source,
            title: track.title,
            artist: track.artist,
            duration: track.duration,
            song: None,
        })
        .collect();
    let id = app.library.add_playlist(&name, &items).map_err(text)?;
    resume_playlist(app, id, plan)?;
    Ok(id)
}

/// Separa as músicas que faltam em uma playlist.
#[tauri::command(async)]
fn resume_playlist(app: State<'_, App>, id: i64, plan: Plan) -> Answer<()> {
    let items = app.library.pending_items(id).map_err(text)?;
    app.jobs.add_items(id, items, plan);
    Ok(())
}

/// Tira da fila as músicas de uma playlist. As que faltam podem ser retomadas depois.
#[tauri::command(async)]
fn pause_playlist(app: State<'_, App>, id: i64) {
    app.jobs.cancel_items(|slot| slot.playlist == id);
}

#[tauri::command(async)]
fn rename_playlist(app: State<'_, App>, id: i64, name: String) -> Answer<()> {
    app.library.rename_playlist(id, &name).map_err(text)
}

#[tauri::command(async)]
fn remove_playlist(app: State<'_, App>, id: i64, songs: bool) -> Answer<()> {
    app.jobs.cancel_items(|slot| slot.playlist == id);
    app.library.remove_playlist(id, songs).map_err(text)
}

#[tauri::command(async)]
fn remove_playlist_item(app: State<'_, App>, id: i64) -> Answer<()> {
    app.jobs.cancel_items(|slot| slot.id == id);
    app.library.remove_item(id).map_err(text)
}

/// Refaz as faixas com o melhor modelo. Devolve `false` se o áudio original não está
/// mais disponível e o usuário precisa indicar o arquivo.
#[tauri::command(async)]
fn improve_song(app: State<'_, App>, id: String) -> Answer<bool> {
    let song = app.library.song(&id).map_err(text)?;
    let split = song.split;
    let source = app.library.source(&id).map_err(text)?.unwrap_or_default();
    let input = match source.split_once(':') {
        Some(("youtube", video)) if app.links.ready() => Input::Video {
            id: video.to_owned(),
            title: song.title,
            artist: song.artist,
        },
        Some(("file", path)) if Path::new(path).is_file() => Input::File(path.into()),
        _ => return Ok(false),
    };
    let model = Model::ScnetXl;
    app.jobs.add(vec![input], Plan { model, split });
    Ok(true)
}

/// Põe a guitarra e o teclado de uma música da biblioteca em faixas próprias.
#[tauri::command(async)]
fn split_song(app: State<'_, App>, id: String) -> Answer<()> {
    let song = app.library.song(&id).map_err(text)?;
    let model = Model::from_name(&song.model).unwrap_or(Model::Htdemucs);
    let plan = Plan { model, split: true };
    app.jobs.add(vec![Input::Split(song)], plan);
    Ok(())
}

#[tauri::command]
fn cancel_job(app: State<'_, App>, id: u64) {
    app.jobs.cancel(id);
}

/// Nome, na tela de downloads, dos programas usados nos links.
const LINKS: &str = "links";

#[derive(Serialize)]
struct ModelInfo {
    name: &'static str,
    /// Tamanho do download.
    bytes: u64,
    /// Espaço ocupado, se estiver instalado.
    disk: Option<u64>,
    installed: bool,
    optional: bool,
    /// Placa de vídeo encontrada, para o componente que a usa.
    card: Option<String>,
}

#[tauri::command(async)]
fn models(app: State<'_, App>) -> Vec<ModelInfo> {
    let info = |package: Package, optional| ModelInfo {
        name: package.name(),
        bytes: package.bytes(),
        disk: app.library.disk_usage(package),
        installed: app.library.installed(package),
        optional,
        card: (package == Package::Graphics)
            .then(|| app.library.graphics_card().map(str::to_owned))
            .flatten(),
    };
    let essential = app.library.essential();
    let essential = essential.into_iter().map(|package| info(package, false));
    let optional = Package::OPTIONAL.map(|package| info(package, true));
    let links = Toolbox::available().then(|| ModelInfo {
        name: LINKS,
        bytes: TOOLS_BYTES,
        disk: app.links.disk_usage(),
        installed: app.links.ready(),
        optional: true,
        card: None,
    });
    essential.chain(optional).chain(links).collect()
}

/// Instala os modelos necessários que faltarem e os opcionais escolhidos.
#[tauri::command(async)]
fn install_models(handle: AppHandle, app: State<'_, App>, optional: Vec<String>) -> Answer<()> {
    let mut packages = app.library.essential();
    packages.extend(optional.iter().filter_map(|name| Package::from_name(name)));
    let mut progress = percent(&handle, "models-progress");
    app.library
        .install(&packages, |done| {
            progress(done);
            Ok(())
        })
        .map_err(text)
}

fn package(name: &str) -> Answer<Package> {
    Package::from_name(name).ok_or_else(|| "modelo desconhecido".into())
}

/// Baixa um item da tela de downloads. Devolve `false` se for cancelado.
#[tauri::command(async)]
fn install_model(handle: AppHandle, app: State<'_, App>, name: String) -> Answer<bool> {
    let cancelled = &app.download_cancelled;
    cancelled.store(false, Ordering::Relaxed);
    let mut progress = percent(&handle, "models-progress");
    let report = |done| {
        ensure!(!cancelled.load(Ordering::Relaxed), "cancelado");
        progress(done);
        Ok(())
    };
    let result = if name == LINKS {
        app.links.install(report)
    } else {
        app.library.install(&[package(&name)?], report)
    };
    if result.is_err() && cancelled.load(Ordering::Relaxed) {
        // Só restam os arquivos parciais. Se não der para apagar, o próximo download os aproveita.
        let _ = remove_model(app, name);
        return Ok(false);
    }
    result.map(|()| true).map_err(text)
}

#[tauri::command]
fn cancel_model(app: State<'_, App>) {
    app.download_cancelled.store(true, Ordering::Relaxed);
}

#[tauri::command(async)]
fn remove_model(app: State<'_, App>, name: String) -> Answer<()> {
    if name == LINKS {
        return app.links.remove().map_err(text);
    }
    app.library.remove_model(package(&name)?).map_err(text)
}

/// Avisa a tela a cada 1% de avanço.
pub fn percent<'a>(handle: &'a AppHandle, event: &'a str) -> impl FnMut(f64) + 'a {
    let mut shown = -1;
    move |progress| {
        let percent = (progress * 100.0) as i32;
        if percent != shown {
            shown = percent;
            let _ = handle.emit(event, percent);
        }
    }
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
    let analysis = app.library.analysis(&id).map_err(text)?;
    musie_app::export(
        &app.library.stems(&id),
        analysis.unwrap_or_default().pulse().to_vec(),
        &mix,
        &options,
        &target,
        percent(&handle, "export-progress"),
    )
    .map_err(text)
}

fn setup(app: &AppHandle) -> anyhow::Result<App> {
    let root = musie_app::data_dir()?;
    let library = Arc::new(Library::open(&root)?);
    let executable = std::env::current_exe()?;
    let tools = Tools {
        worker: executable
            .parent()
            .context("pasta do aplicativo inválida")?
            .join(format!("musie-worker{}", std::env::consts::EXE_SUFFIX)),
        runtime: runtime_path(app, &root),
    };
    let links = Arc::new(Toolbox::new(library.link_tools_dir()));
    let jobs = Jobs::start(
        app.clone(),
        Arc::clone(&library),
        tools.clone(),
        Arc::clone(&links),
    );
    Ok(App {
        library,
        player: Player::spawn(),
        jobs,
        links,
        tools,
        current: Mutex::default(),
        transcription: Mutex::default(),
        download_cancelled: AtomicBool::new(false),
    })
}

/// O pacote instalado traz o ONNX Runtime; em desenvolvimento ele fica na pasta de dados.
fn runtime_path(app: &AppHandle, root: &Path) -> PathBuf {
    let bundled = app
        .path()
        .resource_dir()
        .map(|dir| dir.join(musie_app::RUNTIME));
    match bundled {
        Ok(path) if path.is_file() => path,
        _ => root.join("lib").join(musie_app::RUNTIME),
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(update::Pending::default())
        .setup(|app| {
            let state = setup(app.handle())?;
            // O Windows não troca as faixas de uma música enquanto elas estão abertas.
            let handle = app.handle().clone();
            state.library.before_replacing(move |id| {
                let app = handle.state::<App>();
                let mut current = app.current.lock().unwrap_or_else(PoisonError::into_inner);
                if current.as_deref() == Some(id) {
                    *current = None;
                    app.player.close();
                }
            });
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            library_songs,
            open_song,
            analyze_song,
            transcribe_song,
            cancel_transcription,
            save_lyrics,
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
            link_tools_ready,
            install_link_tools,
            resolve_link,
            import_video,
            playlists,
            import_playlist,
            resume_playlist,
            pause_playlist,
            rename_playlist,
            remove_playlist,
            remove_playlist_item,
            improve_song,
            split_song,
            cancel_job,
            models,
            install_models,
            install_model,
            cancel_model,
            remove_model,
            export_song,
            update::version,
            update::check_update,
            update::install_update,
        ])
        .build(tauri::generate_context!())
        .expect("não foi possível iniciar o musie")
        .run(|app, event| {
            if let RunEvent::Exit = event
                && let Some(state) = app.try_state::<App>()
            {
                state.stop();
            }
        });
}
