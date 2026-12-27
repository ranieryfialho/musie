use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use musie_domain::{SeparationRequest, StemFile, WorkerEvent};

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

    let mut process = Worker(
        Command::new(worker)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .with_context(|| format!("não foi possível iniciar {}", worker.display()))?,
    );
    let mut stdin = process.0.stdin.take().context("worker sem stdin")?;
    writeln!(stdin, "{}", serde_json::to_string(&staged)?)?;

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
            return Ok(Outcome::Cancelled);
        }
        let line = match events.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                // Ctrl+C chega aos dois processos; o worker pode sair antes do aviso.
                let status = process.0.wait()?;
                std::thread::sleep(Duration::from_millis(50));
                if cancelled.load(Ordering::Relaxed) {
                    return Ok(Outcome::Cancelled);
                }
                bail!("a separação parou de forma inesperada ({status}); pode ter faltado memória");
            }
        };
        let event: WorkerEvent =
            serde_json::from_str(&line).context("resposta inválida do worker")?;
        on_event(&event);
        match event {
            WorkerEvent::Finished { stems, frames } => {
                let stems = publish(stems, &staged.output_dir, &request.output_dir)?;
                return Ok(Outcome::Finished { stems, frames });
            }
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
