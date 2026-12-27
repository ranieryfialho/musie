use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use musie_app::{Imported, Library, Tools};
use musie_domain::WorkerEvent;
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
    error: Option<String>,
    #[serde(skip)]
    path: PathBuf,
    #[serde(skip)]
    cancelled: Arc<AtomicBool>,
}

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
    pub fn start(app: AppHandle, library: Arc<Library>, tools: Tools) -> Self {
        let board = Arc::new(Mutex::new(Board::default()));
        let (wake, signal) = mpsc::channel();
        let (thread_app, thread_board) = (app.clone(), Arc::clone(&board));
        std::thread::spawn(move || {
            while signal.recv().is_ok() {
                while run_next(&thread_app, &thread_board, &library, &tools) {}
            }
        });
        Self { board, wake, app }
    }

    pub fn list(&self) -> Vec<Job> {
        lock(&self.board).jobs.clone()
    }

    pub fn add(&self, paths: Vec<PathBuf>) {
        {
            let mut board = lock(&self.board);
            for path in paths {
                board.next_id += 1;
                let id = board.next_id;
                board.jobs.push(Job {
                    id,
                    title: path
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    status: Status::Queued,
                    stage: "Na fila",
                    progress: 0.0,
                    error: None,
                    path,
                    cancelled: Arc::default(),
                });
            }
        }
        publish(&self.app, &self.board);
        let _ = self.wake.send(());
    }

    /// Cancela uma tarefa ou dispensa o aviso de uma que falhou.
    pub fn cancel(&self, id: u64) {
        lock(&self.board).jobs.retain(|job| {
            if job.id != id {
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
        let deadline = Instant::now() + Duration::from_secs(2);
        while !lock(&self.board).jobs.is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn run_next(app: &AppHandle, board: &Mutex<Board>, library: &Library, tools: &Tools) -> bool {
    let next = {
        let mut board = lock(board);
        board
            .jobs
            .iter_mut()
            .find(|job| job.status == Status::Queued)
            .map(|job| {
                job.status = Status::Running;
                job.stage = "Preparando";
                job.clone()
            })
    };
    let Some(job) = next else { return false };
    publish(app, board);

    let result = library.import(&job.path, tools, &job.cancelled, |event| {
        let (stage, progress) = match event {
            WorkerEvent::Decoding => ("Lendo a música", 0.0),
            WorkerEvent::LoadingModel => ("Carregando o modelo", 0.02),
            WorkerEvent::Separating { completed, total } => (
                "Separando as faixas",
                0.05 + 0.9 * *completed as f64 / (*total).max(1) as f64,
            ),
            WorkerEvent::Writing => ("Salvando", 0.96),
            WorkerEvent::Finished { .. } | WorkerEvent::Failed { .. } => return,
        };
        if let Some(current) = lock(board)
            .jobs
            .iter_mut()
            .find(|current| current.id == job.id)
        {
            current.stage = stage;
            current.progress = progress;
        }
        publish(app, board);
    });

    match result {
        Ok(imported) => {
            lock(board).jobs.retain(|current| current.id != job.id);
            if let Imported::Added(song) | Imported::AlreadyThere(song) = imported {
                let _ = app.emit("imported", song);
            }
        }
        Err(error) => {
            if let Some(current) = lock(board)
                .jobs
                .iter_mut()
                .find(|current| current.id == job.id)
            {
                current.status = Status::Failed;
                current.stage = "Falhou";
                current.error = Some(format!("{error:#}"));
            }
        }
    }
    publish(app, board);
    true
}
