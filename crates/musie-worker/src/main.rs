//! Processo isolado que executa uma separação, análise ou transcrição e termina.
//!
//! Recebe um `WorkerRequest` em uma linha do stdin e emite `WorkerEvent`s no
//! stdout. Se o stdin fechar, o aplicativo morreu e o worker encerra também.

use std::io::{Read, Write};
use std::process::ExitCode;

use anyhow::{Context, Result, ensure};
use musie_analysis::lyrics;
use musie_audio::Stereo;
use musie_domain::{
    Analysis, AnalysisRequest, Lyrics, Model, SAMPLE_RATE, SeparationRequest, StemFile, StemFormat,
    TranscriptionRequest, WorkerEvent, WorkerRequest,
};
use musie_infer::Separator;

fn main() -> ExitCode {
    let (event, code) = match run() {
        Ok(event) => (event, ExitCode::SUCCESS),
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

fn run() -> Result<WorkerEvent> {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let request: WorkerRequest = serde_json::from_str(&line).context("pedido inválido")?;
    std::thread::spawn(|| {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        std::process::exit(1);
    });
    match request {
        WorkerRequest::Separate(request) => {
            separate(&request).map(|(stems, frames)| WorkerEvent::Finished { stems, frames })
        }
        WorkerRequest::Analyze(request) => {
            analyze(&request).map(|analysis| WorkerEvent::Analyzed { analysis })
        }
        WorkerRequest::Transcribe(request) => {
            transcribe(&request).map(|lyrics| WorkerEvent::Transcribed { lyrics })
        }
    }
}

fn separate(request: &SeparationRequest) -> Result<(Vec<StemFile>, u64)> {
    emit(&WorkerEvent::Decoding);
    let mut mix = musie_audio::load(&request.input, SAMPLE_RATE)?;
    // A faixa "outros" da biblioteca foi gravada com folga; volta ao volume da música.
    if request.model == Model::Instruments && request.format == StemFormat::Library {
        for value in mix.channels.iter_mut().flatten() {
            *value *= musie_audio::LIBRARY_HEADROOM;
        }
    }
    emit(&WorkerEvent::LoadingModel);
    let mut separator = Separator::new(
        &request.runtime,
        request.model,
        &request.model_path,
        request.threads,
        request.graphics.as_deref(),
    )?;
    let separated = separator.separate(&mix.channels, |progress| {
        emit(&WorkerEvent::Separating {
            completed: progress.completed,
            total: progress.total,
            place: progress.place,
        });
    })?;

    emit(&WorkerEvent::Writing);
    let frames = mix.frames() as u64;
    let mut stems = Vec::new();
    for (stem, channels) in separated {
        let audio = Stereo {
            channels,
            sample_rate: SAMPLE_RATE,
        };
        let path = request.output_dir.join(format!("{}.wav", stem.file_stem()));
        match request.format {
            StemFormat::Export => musie_audio::write_wav(&path, &audio)?,
            StemFormat::Library => {
                musie_audio::write_library_wav(&path, &audio)?;
                std::fs::write(path.with_extension("peaks"), musie_audio::peaks(&audio))?;
            }
        }
        stems.push(StemFile { stem, path });
    }
    Ok((stems, frames))
}

/// As faixas somadas são a música original.
fn analyze(request: &AnalysisRequest) -> Result<Analysis> {
    let mut sum = Stereo {
        channels: [Vec::new(), Vec::new()],
        sample_rate: SAMPLE_RATE,
    };
    for path in &request.stems {
        let stem = musie_audio::load(path, SAMPLE_RATE)?;
        for (total, channel) in sum.channels.iter_mut().zip(&stem.channels) {
            total.resize(total.len().max(channel.len()), 0.0);
            for (total, value) in total.iter_mut().zip(channel) {
                *total += value * musie_audio::LIBRARY_HEADROOM;
            }
        }
    }
    ensure!(sum.frames() > 0, "a música não tem faixas");
    let mono = mono(&musie_audio::resample(sum, musie_analysis::RATE as u32)?);
    musie_analysis::analyze(
        &mono,
        &request.beats_model,
        &request.chords_model,
        &request.runtime,
        request.threads,
    )
}

fn transcribe(request: &TranscriptionRequest) -> Result<Lyrics> {
    let voice = mono(&musie_audio::load(&request.vocals, lyrics::RATE as u32)?);
    let options = lyrics::Options {
        model: request.model,
        model_dir: &request.model_dir,
        language: request.language,
        runtime: &request.runtime,
        threads: request.threads,
    };
    lyrics::transcribe(&voice, &options, |completed, total| {
        emit(&WorkerEvent::Transcribing { completed, total });
    })
}

fn mono(audio: &Stereo) -> Vec<f32> {
    let [left, right] = &audio.channels;
    left.iter().zip(right).map(|(l, r)| (l + r) / 2.0).collect()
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
