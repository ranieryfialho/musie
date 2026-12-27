//! Processo isolado que executa uma separação e termina.
//!
//! Recebe um `SeparationRequest` em uma linha do stdin e emite `WorkerEvent`s no
//! stdout. Se o stdin fechar, o aplicativo morreu e o worker encerra também.

use std::io::{Read, Write};
use std::process::ExitCode;

use anyhow::{Context, Result};
use musie_audio::Stereo;
use musie_domain::{SAMPLE_RATE, SeparationRequest, StemFile, WorkerEvent};
use musie_infer::Separator;

fn main() -> ExitCode {
    let (event, code) = match run() {
        Ok(stems) => (WorkerEvent::Finished { stems }, ExitCode::SUCCESS),
        Err(error) => (
            WorkerEvent::Failed {
                message: format!("{error:#}"),
            },
            ExitCode::FAILURE,
        ),
    };
    emit(&event);
    code
}

fn run() -> Result<Vec<StemFile>> {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let request: SeparationRequest = serde_json::from_str(&line).context("pedido inválido")?;
    std::thread::spawn(|| {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        std::process::exit(1);
    });

    emit(&WorkerEvent::Decoding);
    let mix = musie_audio::load(&request.input, SAMPLE_RATE)?;
    emit(&WorkerEvent::LoadingModel);
    let mut separator = Separator::load(&request.runtime, &request.model, request.threads)?;
    let separated = separator.separate(&mix.channels, |completed, total| {
        emit(&WorkerEvent::Separating { completed, total });
    })?;

    emit(&WorkerEvent::Writing);
    separated
        .into_iter()
        .map(|(stem, channels)| {
            let path = request.output_dir.join(format!("{}.wav", stem.file_stem()));
            musie_audio::write_wav(
                &path,
                &Stereo {
                    channels,
                    sample_rate: SAMPLE_RATE,
                },
            )?;
            Ok(StemFile { stem, path })
        })
        .collect()
}

fn emit(event: &WorkerEvent) {
    let line = serde_json::to_string(event).expect("evento sempre serializável");
    let mut stdout = std::io::stdout().lock();
    if writeln!(stdout, "{line}")
        .and_then(|()| stdout.flush())
        .is_err()
    {
        std::process::exit(1);
    }
}
