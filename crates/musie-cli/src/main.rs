use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use musie_app::{Library, Outcome};
use musie_domain::{Model, SeparationRequest, Stem, StemFormat, WorkerEvent};

#[derive(Parser)]
#[command(
    name = "musie",
    version,
    about = "Separa músicas em faixas, direto no seu computador"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Separa uma música em voz, bateria, baixo e outros
    Separate(SeparateArgs),
}

#[derive(Clone, Copy, ValueEnum)]
enum Quality {
    Rapida,
    Alta,
}

#[derive(Args)]
struct SeparateArgs {
    /// Arquivo MP3, WAV, FLAC, M4A ou OGG
    input: PathBuf,
    /// Pasta das faixas (padrão: "<música>-faixas", ao lado do arquivo)
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Qualidade: "alta" separa melhor, mas demora umas cinco vezes mais
    #[arg(short, long, value_enum, default_value_t = Quality::Rapida)]
    quality: Quality,
    /// Põe a guitarra e o teclado em faixas próprias
    #[arg(short, long)]
    instrumentos: bool,
    /// Biblioteca do ONNX Runtime (padrão: pasta de dados do musie)
    #[arg(long, env = "MUSIE_RUNTIME")]
    runtime: Option<PathBuf>,
    /// Threads de CPU; 0 escolhe automaticamente
    #[arg(short, long, default_value_t = 0)]
    threads: usize,
}

fn main() -> ExitCode {
    let Command::Separate(args) = Cli::parse().command;
    match separate(args) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("Erro: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn separate(args: SeparateArgs) -> Result<ExitCode> {
    let data = musie_app::data_dir()?;
    let output_dir = match args.output {
        Some(path) => path,
        None => {
            let name = args.input.file_stem().context("nome de arquivo inválido")?;
            args.input
                .with_file_name(format!("{}-faixas", name.to_string_lossy()))
        }
    };
    let model = match args.quality {
        Quality::Rapida => Model::Htdemucs,
        Quality::Alta => Model::ScnetXl,
    };
    let request = SeparationRequest {
        input: existing(&args.input, "a música")?,
        output_dir,
        model,
        model_path: model_path(&data, model)?,
        runtime: existing(
            &args
                .runtime
                .unwrap_or_else(|| data.join("lib").join(musie_app::RUNTIME)),
            "o ONNX Runtime",
        )?,
        threads: args.threads,
        graphics: Library::open(&data)?.graphics_library(),
        format: StemFormat::Export,
    };
    let worker = std::env::current_exe()?
        .with_file_name(format!("musie-worker{}", std::env::consts::EXE_SUFFIX));

    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancelled);
    ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))?;

    let started = Instant::now();
    let interactive = std::io::stderr().is_terminal();
    let run = |request: &SeparationRequest| {
        musie_app::separate(&worker, request, &cancelled, |event| {
            show(event, interactive);
        })
    };
    let mut result = run(&request);
    if args.instrumentos
        && let Ok(Outcome::Finished { stems: basic, .. }) = &result
    {
        let model = Model::Instruments;
        let input = request.output_dir.join("outros.wav");
        let mut outcome = run(&SeparationRequest {
            input,
            model,
            model_path: model_path(&data, model)?,
            ..request.clone()
        });
        if let Ok(Outcome::Finished { stems, .. }) = &mut outcome {
            let others = basic.iter().filter(|file| file.stem != Stem::Other);
            stems.splice(0..0, others.cloned());
        }
        result = outcome;
    }
    if interactive {
        eprintln!();
    }
    match result? {
        Outcome::Finished { stems, .. } => {
            for file in stems {
                println!("{}", file.path.display());
            }
            eprintln!("Pronto em {:.0} s.", started.elapsed().as_secs_f32());
            Ok(ExitCode::SUCCESS)
        }
        Outcome::Cancelled => {
            eprintln!("Cancelado. Nenhuma faixa foi alterada.");
            Ok(ExitCode::from(130))
        }
    }
}

fn show(event: &WorkerEvent, interactive: bool) {
    let text = match event {
        WorkerEvent::Decoding => "Lendo a música...".to_owned(),
        WorkerEvent::LoadingModel => "Carregando o modelo...".to_owned(),
        WorkerEvent::Separating {
            completed,
            total,
            place,
        } => {
            format!("{}... {}%", place.label(), completed * 100 / total)
        }
        WorkerEvent::Writing => "Gravando as faixas...".to_owned(),
        _ => return,
    };
    if interactive {
        eprint!("\r\x1b[K{text}");
        let _ = std::io::stderr().flush();
    } else {
        eprintln!("{text}");
    }
}

/// Modelo da pasta de dados, baixado no primeiro uso.
fn model_path(data: &Path, model: Model) -> Result<PathBuf> {
    let path = data.join("models").join(format!("{}.onnx", model.name()));
    if !path.is_file() {
        eprintln!("Baixando o modelo de separação (só na primeira vez)...");
        musie_model::install(musie_model::Package::Separation(model), &path, |_| Ok(()))?;
    }
    Ok(path)
}

fn existing(path: &Path, what: &str) -> Result<PathBuf> {
    if !path.is_file() {
        bail!("não encontrei {what} em {}", path.display());
    }
    Ok(std::path::absolute(path)?)
}
