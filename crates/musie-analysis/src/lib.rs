//! Batidas, compassos, acordes, tom e letra, com modelos que o aplicativo baixa.
//!
//! Os modelos são gerados por `tools/export-models/export_analysis.py`.

mod features;
mod harmony;
pub mod lyrics;
mod rhythm;

use std::path::Path;

use anyhow::{Context, Result, ensure};
use musie_domain::{Analysis, Beat};
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::TensorRef;

use features::{MEL_BANDS, NOTE_BINS, NOTE_HOP};
use harmony::LABELS;

/// Taxa de amostragem que os dois modelos esperam.
pub const RATE: usize = 22_050;

/// Quadros que o modelo de batidas recebe por vez, e os de cada borda descartados.
const BEAT_CHUNK: usize = 1500;
const BEAT_BORDER: usize = 6;
/// Quadros que o modelo de acordes recebe por vez.
const CHORD_CHUNK: usize = 108;

/// Analisa um áudio mono na taxa `RATE`.
pub fn analyze(
    audio: &[f32],
    beats_model: &Path,
    chords_model: &Path,
    runtime: &Path,
    threads: usize,
) -> Result<Analysis> {
    ensure!(!audio.is_empty(), "áudio vazio");
    let load = loader(runtime, threads)?;
    let [beat, downbeat] = beat_scores(&mut load(beats_model)?, &features::mel(audio)?)?;
    let positions = rhythm::beats(&beat);
    let strong = rhythm::downbeats(&downbeat, &positions);
    let times: Vec<f64> = positions
        .iter()
        .map(|frame| (frame / rhythm::FPS as f64).max(0.0))
        .collect();
    let Some(bpm) = rhythm::tempo(&times) else {
        return Ok(Analysis::default());
    };

    let scores = chord_scores(&mut load(chords_model)?, &features::notes(audio)?)?;
    let frame = |time: f64| (time * RATE as f64 / NOTE_HOP as f64).round() as usize;
    let end = times.last().map(|last| last + 60.0 / bpm);
    let spans: Vec<_> = times
        .iter()
        .zip(times.iter().skip(1).chain(&end))
        .map(|(start, end)| (frame(*start), frame(*end)))
        .collect();
    let chords = harmony::chords(&scores, &spans);
    Ok(Analysis {
        bpm: Some(bpm),
        key: harmony::key(&chords),
        beats: times
            .into_iter()
            .zip(strong)
            .zip(chords)
            .map(|((time, downbeat), chord)| Beat {
                time,
                downbeat,
                chord,
            })
            .collect(),
    })
}

/// Prepara o ONNX Runtime e devolve como carregar cada modelo.
fn loader(runtime: &Path, threads: usize) -> Result<impl Fn(&Path) -> Result<Session>> {
    let environment = ort::init_from(runtime)
        .with_context(|| format!("não foi possível carregar {}", runtime.display()))?
        .build()?;
    Ok(move |model: &Path| {
        Session::builder(&environment)?
            .with_optimization_level(GraphOptimizationLevel::All)
            .map_err(ort::Error::<()>::from)?
            .with_intra_threads(threads)
            .map_err(ort::Error::<()>::from)?
            .commit_from_file(model)
            .with_context(|| format!("não foi possível carregar o modelo {}", model.display()))
    })
}

/// Chance de haver uma batida e um início de compasso em cada quadro.
fn beat_scores(session: &mut Session, mel: &[f32]) -> Result<[Vec<f32>; 2]> {
    let frames = mel.len() / MEL_BANDS;
    let useful = BEAT_CHUNK - 2 * BEAT_BORDER;
    let mut output = [vec![0.0; frames], vec![0.0; frames]];
    let mut done = 0;
    while done < frames {
        // O último trecho recua para nunca ficar curto.
        let start = done.min(frames.saturating_sub(useful));
        let end = (start + useful).min(frames);
        let mut chunk = vec![0.0f32; (end - start + 2 * BEAT_BORDER) * MEL_BANDS];
        let from = start.saturating_sub(BEAT_BORDER);
        let to = (end + BEAT_BORDER).min(frames);
        let shift = (from + BEAT_BORDER - start) * MEL_BANDS;
        let source = &mel[from * MEL_BANDS..to * MEL_BANDS];
        chunk[shift..shift + source.len()].copy_from_slice(source);

        let shape = [1, chunk.len() / MEL_BANDS, MEL_BANDS];
        let results = session.run(ort::inputs![
            "mel" => TensorRef::from_array_view((shape, chunk.as_slice()))?
        ])?;
        for (name, target) in ["beat", "downbeat"].into_iter().zip(&mut output) {
            let (_, values) = results[name].try_extract_tensor::<f32>()?;
            let skipped = BEAT_BORDER + done - start;
            target[done..end].copy_from_slice(&values[skipped..skipped + end - done]);
        }
        done = end;
    }
    Ok(output)
}

/// Log-probabilidade de cada acorde em cada quadro, com trechos sobrepostos pela metade.
fn chord_scores(session: &mut Session, notes: &[f32]) -> Result<Vec<f32>> {
    let frames = notes.len() / NOTE_BINS;
    let mut output = vec![0.0f32; frames * LABELS];
    let mut weights = vec![0.0f32; frames];
    let silence = 1e-6f32.ln();
    let mut start = 0;
    loop {
        let count = CHORD_CHUNK.min(frames - start);
        let mut chunk = vec![silence; CHORD_CHUNK * NOTE_BINS];
        chunk[..count * NOTE_BINS]
            .copy_from_slice(&notes[start * NOTE_BINS..(start + count) * NOTE_BINS]);
        let shape = [1, CHORD_CHUNK, NOTE_BINS];
        let results = session.run(ort::inputs![
            "cqt" => TensorRef::from_array_view((shape, chunk.as_slice()))?
        ])?;
        let (_, scores) = results["chords"].try_extract_tensor::<f32>()?;
        for (i, frame) in scores
            .as_chunks::<LABELS>()
            .0
            .iter()
            .take(count)
            .enumerate()
        {
            let weight = (i + 1).min(CHORD_CHUNK - i) as f32;
            weights[start + i] += weight;
            let target = &mut output[(start + i) * LABELS..][..LABELS];
            for (total, score) in target.iter_mut().zip(frame) {
                *total += score * weight;
            }
        }
        if start + CHORD_CHUNK >= frames {
            break;
        }
        start += CHORD_CHUNK / 2;
    }
    for (frame, weight) in output.as_chunks_mut::<LABELS>().0.iter_mut().zip(&weights) {
        for score in frame {
            *score /= weight;
        }
    }
    Ok(output)
}
