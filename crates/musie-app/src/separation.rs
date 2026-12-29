use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use musie_domain::{
    Analysis, AnalysisRequest, Lyrics, Place, Refusal, SeparationRequest, StemFile,
    TranscriptionRequest, WorkerEvent, WorkerRequest,
};

const SIMULATED_CARDS: &str = "VK_LOADER_DRIVERS_DISABLE";

pub enum Outcome {
    Finished { stems: Vec<StemFile>, frames: u64 },
    Cancelled,
}

/// Separa a música em um processo próprio. As faixas só aparecem em
/// `request.output_dir` se a separação inteira terminar.
pub fn separate(
    worker: &Path,
    request: &SeparationRequest,
    cancelled: &AtomicBool,
    mut on_event: impl FnMut(&WorkerEvent),
) -> Result<Outcome> {
    fs::create_dir_all(&request.output_dir)
        .with_context(|| format!("não foi possível criar {}", request.output_dir.display()))?;
    let staging = Staging::create(&request.output_dir)?;
    let staged = SeparationRequest {
        output_dir: staging.0.clone(),
        ..request.clone()
    };

    let output_dir = staged.output_dir.clone();
    let mut request_to_worker = WorkerRequest::Separate(staged.clone());
    let mut result = run(worker, &request_to_worker, cancelled, &mut on_event);
    // Um defeito no driver de vídeo pode derrubar o worker inteiro.
    if result.is_err() && staged.graphics.is_some() {
        request_to_worker = WorkerRequest::Separate(SeparationRequest {
            graphics: None,
            ..staged
        });
        result = run(worker, &request_to_worker, cancelled, &mut |event| {
            let mut event = event.clone();
            if let WorkerEvent::Separating { place, .. } = &mut event {
                *place = Place::Refused(Refusal::Failed);
            }
            on_event(&event);
        });
    }
    let event = result?;
    match event {
        None => Ok(Outcome::Cancelled),
        Some(WorkerEvent::Finished { stems, frames }) => {
            let stems = publish(stems, &output_dir, &request.output_dir)?;
            Ok(Outcome::Finished { stems, frames })
        }
        Some(_) => bail!("resposta inesperada do worker"),
    }
}

/// Reconhece batidas e acordes em um processo próprio. `None` se for cancelado.
pub fn analyze(
    worker: &Path,
    request: AnalysisRequest,
    cancelled: &AtomicBool,
) -> Result<Option<Analysis>> {
    let request = WorkerRequest::Analyze(request);
    match run(worker, &request, cancelled, &mut |_| {})? {
        None => Ok(None),
        Some(WorkerEvent::Analyzed { analysis }) => Ok(Some(analysis)),
        Some(_) => bail!("resposta inesperada do worker"),
    }
}

/// Reconhece a letra em um processo próprio. `None` se for cancelado.
pub fn transcribe(
    worker: &Path,
    request: TranscriptionRequest,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(f64),
) -> Result<Option<Lyrics>> {
    let request = WorkerRequest::Transcribe(request);
    let event = run(worker, &request, cancelled, &mut |event| {
        if let WorkerEvent::Transcribing { completed, total } = event {
            progress(*completed as f64 / (*total).max(1) as f64);
        }
    })?;
    match event {
        None => Ok(None),
        Some(WorkerEvent::Transcribed { lyrics }) => Ok(Some(lyrics)),
        Some(_) => bail!("resposta inesperada do worker"),
    }
}

/// Executa o pedido e devolve o último evento, ou `None` se for cancelado.
fn run(
    worker: &Path,
    request: &WorkerRequest,
    cancelled: &AtomicBool,
    on_event: &mut dyn FnMut(&WorkerEvent),
) -> Result<Option<WorkerEvent>> {
    let mut command = Command::new(worker);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    // O Vulkan do Linux oferece um processador simulando uma placa, bem mais lento.
    if std::env::var_os(SIMULATED_CARDS).is_none() {
        command.env(SIMULATED_CARDS, "*lvp*");
    }
    // Sem janela de terminal (CREATE_NO_WINDOW) e cedendo a vez aos outros programas
    // (BELOW_NORMAL_PRIORITY_CLASS).
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000 | 0x4000);
    let mut process = Worker(
        command
            .spawn()
            .with_context(|| format!("não foi possível iniciar {}", worker.display()))?,
    );
    // Cede a vez aos outros programas. O worker ainda espera o pedido, então as threads
    // que ele criar já nascem assim.
    #[cfg(unix)]
    // SAFETY: só muda a prioridade do processo que acabamos de criar.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, process.0.id(), 10);
    }
    let mut stdin = process.0.stdin.take().context("worker sem stdin")?;
    writeln!(stdin, "{}", serde_json::to_string(request)?)?;

    let stdout = process.0.stdout.take().context("worker sem stdout")?;
    let (sender, events) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                return;
            }
        }
    });

    loop {
        if cancelled.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let line = match events.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                // Ctrl+C chega aos dois processos; o worker pode sair antes do aviso.
                let status = process.0.wait()?;
                std::thread::sleep(Duration::from_millis(50));
                if cancelled.load(Ordering::Relaxed) {
                    return Ok(None);
                }
                bail!(
                    "o processamento parou de forma inesperada ({status}); pode ter faltado memória"
                );
            }
        };
        let event: WorkerEvent =
            serde_json::from_str(&line).context("resposta inválida do worker")?;
        on_event(&event);
        match event {
            WorkerEvent::Finished { .. }
            | WorkerEvent::Analyzed { .. }
            | WorkerEvent::Transcribed { .. } => return Ok(Some(event)),
            WorkerEvent::Failed { message } => bail!(message),
            _ => {}
        }
    }
}

/// Move tudo que o worker gerou para a pasta final.
fn publish(stems: Vec<StemFile>, staging: &Path, output_dir: &Path) -> Result<Vec<StemFile>> {
    for entry in fs::read_dir(staging)? {
        let entry = entry?;
        let target = output_dir.join(entry.file_name());
        fs::rename(entry.path(), &target)
            .with_context(|| format!("não foi possível salvar {}", target.display()))?;
    }
    stems
        .into_iter()
        .map(|StemFile { stem, path }| {
            let name = path.file_name().context("faixa sem nome")?;
            Ok(StemFile {
                stem,
                path: output_dir.join(name),
            })
        })
        .collect()
}

struct Worker(Child);

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Staging(PathBuf);

impl Staging {
    fn create(parent: &Path) -> Result<Self> {
        let path = parent.join(format!(".musie-parcial-{}", std::process::id()));
        fs::create_dir(&path)
            .with_context(|| format!("não foi possível criar {}", path.display()))?;
        Ok(Self(path))
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
