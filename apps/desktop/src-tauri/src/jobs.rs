use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use musie_app::{Imported, Library, Origin, Plan, Tools};
use musie_domain::{Model, Place, WorkerEvent};
use musie_import::{Downloaded, SongInfo, Toolbox, find};
use musie_model::Package;
use musie_store::{Item, Song};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Queued,
    Running,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
pub struct Job {
    id: u64,
    title: String,
    status: Status,
    stage: &'static str,
    /// De 0 a 1.
    progress: f64,
    /// Estimativa, em segundos, enquanto separa.
    remaining: Option<u64>,
    error: Option<String>,
    #[serde(flatten)]
    plan: Plan,
    /// Música da biblioteca que esta tarefa completa.
    song: Option<String>,
    /// Item de playlist que esta tarefa preenche.
    item: Option<Slot>,
    #[serde(skip)]
    input: Input,
    #[serde(skip)]
    cancelled: Arc<AtomicBool>,
}

/// Lugar de uma música em uma playlist.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Slot {
    pub playlist: i64,
    pub id: i64,
}

#[derive(Clone, Debug)]
pub enum Input {
    File(PathBuf),
    Video {
        id: String,
        title: String,
        artist: Option<String>,
    },
    /// Só se sabe o nome: a gravação é escolhida pela busca do YouTube.
    Search(SongInfo),
    /// Música da biblioteca que vai ganhar as faixas de guitarra e teclado.
    Split(Song),
}

impl Input {
    pub fn from_item(item: Item) -> Self {
        match item.source.strip_prefix("youtube:") {
            Some(id) => Self::Video {
                id: id.to_owned(),
                title: item.title,
                artist: item.artist,
            },
            None => Self::Search(SongInfo {
                title: item.title,
                artist: item.artist,
                duration: item.duration,
            }),
        }
    }

    fn title(&self) -> String {
        match self {
            Self::File(path) => path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            Self::Video { title, .. }
            | Self::Search(SongInfo { title, .. })
            | Self::Split(Song { title, .. }) => title.clone(),
        }
    }
}

/// Parte da barra de progresso reservada a cada download: do modelo e do link.
const DOWNLOAD_SHARE: f64 = 0.15;

#[derive(Default)]
struct Board {
    jobs: Vec<Job>,
    next_id: u64,
}

/// Fila de importação: uma música por vez, para não sobrecarregar o computador.
pub struct Jobs {
    board: Arc<Mutex<Board>>,
    wake: Sender<()>,
    app: AppHandle,
}

fn lock(board: &Mutex<Board>) -> MutexGuard<'_, Board> {
    board.lock().unwrap_or_else(PoisonError::into_inner)
}

fn publish(app: &AppHandle, board: &Mutex<Board>) {
    let jobs = lock(board).jobs.clone();
    let _ = app.emit("jobs", jobs);
}

impl Jobs {
    pub fn start(app: AppHandle, library: Arc<Library>, tools: Tools, links: Arc<Toolbox>) -> Self {
        let board = Arc::new(Mutex::new(Board::default()));
        let (wake, signal) = mpsc::channel();
        let (thread_app, thread_board) = (app.clone(), Arc::clone(&board));
        std::thread::spawn(move || {
            while signal.recv().is_ok() {
                while run_next(&thread_app, &thread_board, &library, &tools, &links) {}
            }
        });
        Self { board, wake, app }
    }

    pub fn list(&self) -> Vec<Job> {
        lock(&self.board).jobs.clone()
    }

    pub fn add(&self, inputs: Vec<Input>, plan: Plan) {
        let inputs = inputs.into_iter().map(|input| (input, None)).collect();
        self.enqueue(inputs, plan);
    }

    /// Põe na fila os itens de uma playlist que ainda não estiverem nela.
    pub fn add_items(&self, playlist: i64, items: Vec<Item>, plan: Plan) {
        let inputs = {
            let mut board = lock(&self.board);
            // Os que falharam são tentados de novo.
            board.jobs.retain(|job| {
                job.status != Status::Failed
                    || job.item.is_none_or(|slot| slot.playlist != playlist)
            });
            let waiting = |id| {
                board.jobs.iter().any(|job| {
                    job.item.is_some_and(|slot| slot.id == id)
                        && !job.cancelled.load(Ordering::Relaxed)
                })
            };
            items
                .into_iter()
                .filter(|item| !waiting(item.id))
                .map(|item| {
                    let slot = Slot {
                        playlist,
                        id: item.id,
                    };
                    (Input::from_item(item), Some(slot))
                })
                .collect()
        };
        self.enqueue(inputs, plan);
    }

    fn enqueue(&self, inputs: Vec<(Input, Option<Slot>)>, plan: Plan) {
        {
            let mut board = lock(&self.board);
            for (input, item) in inputs {
                board.next_id += 1;
                let id = board.next_id;
                board.jobs.push(Job {
                    id,
                    title: input.title(),
                    status: Status::Queued,
                    stage: "Na fila",
                    progress: 0.0,
                    remaining: None,
                    error: None,
                    plan,
                    song: match &input {
                        Input::Split(song) => Some(song.id.clone()),
                        _ => None,
                    },
                    item,
                    input,
                    cancelled: Arc::default(),
                });
            }
        }
        publish(&self.app, &self.board);
        let _ = self.wake.send(());
    }

    /// Cancela uma tarefa ou dispensa o aviso de uma que falhou.
    pub fn cancel(&self, id: u64) {
        self.cancel_all(|job| job.id == id);
    }

    pub fn cancel_items(&self, matches: impl Fn(Slot) -> bool) {
        self.cancel_all(|job| job.item.is_some_and(&matches));
    }

    fn cancel_all(&self, matches: impl Fn(&Job) -> bool) {
        lock(&self.board).jobs.retain(|job| {
            if !matches(job) {
                return true;
            }
            job.cancelled.store(true, Ordering::Relaxed);
            job.status == Status::Running
        });
        publish(&self.app, &self.board);
    }

    /// Encerra tudo ao fechar o aplicativo, dando tempo de apagar arquivos parciais.
    pub fn shutdown(&self) {
        lock(&self.board).jobs.retain(|job| {
            job.cancelled.store(true, Ordering::Relaxed);
            job.status == Status::Running
        });
        let deadline = Instant::now() + Duration::from_secs(4);
        while !lock(&self.board).jobs.is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn run_next(
    app: &AppHandle,
    board: &Mutex<Board>,
    library: &Library,
    tools: &Tools,
    links: &Toolbox,
) -> bool {
    let next = {
        let mut board = lock(board);
        let queued = |job: &&mut Job| job.status == Status::Queued;
        // Uma música avulsa passa na frente das playlists, que levam horas.
        let index = board
            .jobs
            .iter_mut()
            .enumerate()
            .filter(|(_, job)| queued(job))
            .min_by_key(|(index, job)| (job.item.is_some(), *index))
            .map(|(index, _)| index);
        index.map(|index| &mut board.jobs[index]).map(|job| {
            job.status = Status::Running;
            job.stage = "Preparando";
            job.clone()
        })
    };
    let Some(job) = next else { return false };
    publish(app, board);

    let report = |stage, progress, remaining| {
        if let Some(current) = lock(board)
            .jobs
            .iter_mut()
            .find(|current| current.id == job.id)
        {
            current.stage = stage;
            current.progress = progress;
            current.remaining = remaining;
        }
        publish(app, board);
    };
    match import(&job, library, tools, links, &report) {
        Ok(imported) => {
            if let Imported::Added(song) = &imported {
                report("Reconhecendo batidas e acordes", 0.98, None);
                // Se falhar, tenta de novo quando a música for aberta.
                if let Err(error) = library.analyze(&song.id, tools, &job.cancelled) {
                    eprintln!("análise de {}: {error:#}", song.title);
                }
            }
            if let (Imported::Added(song) | Imported::AlreadyThere(song), Some(slot)) =
                (&imported, job.item)
                && let Err(error) = library.set_item_song(slot.id, &song.id)
            {
                eprintln!("playlist de {}: {error:#}", song.title);
            }
            lock(board).jobs.retain(|current| current.id != job.id);
            if let Imported::Added(song) | Imported::AlreadyThere(song) = imported {
                let _ = app.emit("imported", song);
            }
        }
        // O erro veio do próprio cancelamento.
        Err(_) if job.cancelled.load(Ordering::Relaxed) => {
            lock(board).jobs.retain(|current| current.id != job.id);
        }
        Err(error) => {
            if let Some(current) = lock(board)
                .jobs
                .iter_mut()
                .find(|current| current.id == job.id)
            {
                current.status = Status::Failed;
                current.stage = "Falhou";
                current.remaining = None;
                current.error = Some(format!("{error:#}"));
            }
        }
    }
    publish(app, board);
    true
}

type Report<'a> = &'a dyn Fn(&'static str, f64, Option<u64>);

fn import(
    job: &Job,
    library: &Library,
    tools: &Tools,
    links: &Toolbox,
    report: Report,
) -> Result<Imported> {
    let mut start = 0.0;
    let mut packages = Vec::new();
    if !matches!(job.input, Input::Split(_)) {
        packages.extend([
            Package::Separation(job.plan.model),
            Package::Beats,
            Package::Chords,
        ]);
    }
    if job.plan.split {
        packages.push(Package::Separation(Model::Instruments));
    }
    if !packages.iter().all(|package| library.installed(*package)) {
        let mut progress = steps("Baixando o modelo, só na primeira vez", start, report);
        library.install(&packages, |done| {
            ensure!(!job.cancelled.load(Ordering::Relaxed), "cancelado");
            progress(done);
            Ok(())
        })?;
        start += DOWNLOAD_SHARE;
    }

    let found;
    let (id, title, artist) = match &job.input {
        Input::File(path) => {
            let on_event = separation(start, job.plan, report);
            return library.import(path, None, job.plan, tools, &job.cancelled, on_event);
        }
        Input::Split(song) => {
            let on_event = separation(start, job.plan, report);
            return library.complete(song, true, tools, &job.cancelled, on_event);
        }
        Input::Video { id, title, artist } => (id, title, artist),
        Input::Search(song) => {
            report("Procurando no YouTube", start, None);
            found = find(song, links)?.swap_remove(0);
            (&found.id, &song.title, &song.artist)
        }
    };
    let source = format!("youtube:{id}");
    if let Some(song) = library.song_from(&source)?
        && Model::from_name(&song.model) >= Some(job.plan.model)
    {
        let on_event = separation(start, job.plan, report);
        return library.complete(&song, job.plan.split, tools, &job.cancelled, on_event);
    }

    let dir = tempfile::tempdir()?;
    let progress = steps("Baixando do YouTube", start, report);
    let downloaded = links.download(id, dir.path(), &job.cancelled, progress)?;
    let Downloaded::File(path) = downloaded else {
        return Ok(Imported::Cancelled);
    };
    let origin = Origin {
        source,
        title: title.clone(),
        artist: artist.clone(),
    };
    let on_event = separation(start + DOWNLOAD_SHARE, job.plan, report);
    library.import(
        &path,
        Some(&origin),
        job.plan,
        tools,
        &job.cancelled,
        on_event,
    )
}

/// Andamento de um download, avisado a cada 1%: mais que isso a tela não mostra.
fn steps(stage: &'static str, start: f64, report: Report) -> impl FnMut(f64) {
    report(stage, start, None);
    let mut shown = 0.0;
    move |progress| {
        if progress - shown >= 0.01 {
            shown = progress;
            report(stage, start + progress * DOWNLOAD_SHARE, None);
        }
    }
}

/// Converte o andamento da separação para o que resta da barra a partir de `start`.
fn separation(start: f64, plan: Plan, report: Report) -> impl FnMut(Model, &WorkerEvent) {
    // A guitarra e o teclado levam mais ou menos o tempo da qualidade rápida.
    let second = match plan.model {
        _ if !plan.split => 0.0,
        Model::ScnetXl => 0.2,
        _ => 1.0,
    };
    let mut skipped = true;
    // A placa de vídeo muda o ritmo, então a conta recomeça quando o lugar muda.
    let (mut began, mut first, mut last) = (Instant::now(), 0, Place::Processor);
    move |model, event| {
        let instruments = model == Model::Instruments;
        skipped &= instruments;
        let share = 1.0 / (1.0 + second);
        let (from, to) = match (instruments, skipped) {
            (false, _) => (0.0, share),
            (true, false) => (share, 1.0),
            (true, true) => (0.0, 1.0),
        };
        let mut remaining = None;
        let (stage, progress) = match event {
            WorkerEvent::Decoding => ("Lendo a música", 0.0),
            WorkerEvent::LoadingModel => ("Carregando o modelo", 0.02),
            WorkerEvent::Separating {
                completed,
                total,
                place,
            } => {
                if *completed == 0 || *place != last {
                    (began, first, last) = (Instant::now(), *completed, *place);
                } else {
                    let mut left = total.saturating_sub(*completed) as f64;
                    if !instruments {
                        left += *total as f64 * second;
                    }
                    let seconds =
                        began.elapsed().as_secs_f64() / (*completed - first).max(1) as f64 * left;
                    remaining = Some(seconds as u64);
                }
                let done = *completed as f64 / (*total).max(1) as f64;
                let stage = if instruments {
                    "Separando guitarra e teclado"
                } else {
                    place.label()
                };
                (stage, 0.05 + 0.9 * done)
            }
            WorkerEvent::Writing => ("Salvando", 0.96),
            _ => return,
        };
        let progress = from + progress * (to - from);
        report(stage, start + progress * (1.0 - start), remaining);
    }
}
