use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use mp3lame_encoder::{
    Bitrate, Builder, FlushNoGap, InterleavedPcm, Quality, max_required_buffer_size,
};
use musie_domain::{Beat, Effects, Metronome, Mix, SAMPLE_RATE, Stem, Track};
use musie_engine::Renderer;
use serde::Deserialize;

const BLOCK: usize = 4_096;

#[derive(Clone, Debug, Deserialize)]
pub struct ExportOptions {
    /// Uma faixa sozinha, ou a mixagem inteira se ausente.
    pub stem: Option<Stem>,
    /// Aplica a velocidade e o tom atuais a uma faixa sozinha.
    pub apply_changes: bool,
    /// Mantém os efeitos em uma faixa sozinha.
    pub apply_effects: bool,
}

/// Exporta para `.wav` ou `.mp3`, conforme a extensão. O arquivo só aparece no
/// destino quando está completo.
pub fn export(
    stems: &[(Stem, PathBuf)],
    beats: Vec<Beat>,
    mix: &Mix,
    options: &ExportOptions,
    target: &Path,
    mut progress: impl FnMut(f64),
) -> Result<()> {
    let mix = match options.stem {
        Some(stem) => Mix {
            tracks: vec![Track {
                effects: if options.apply_effects {
                    mix.effects(stem)
                } else {
                    Effects::default()
                },
                ..Track::new(stem)
            }],
            master: 1.0,
            region: None,
            metronome: Metronome::default(),
            speed: if options.apply_changes {
                mix.speed
            } else {
                1.0
            },
            semitones: if options.apply_changes {
                mix.semitones
            } else {
                0.0
            },
        },
        None => Mix {
            region: None,
            master: 1.0,
            ..mix.clone()
        },
    };
    let selected: Vec<_> = stems
        .iter()
        .filter(|(stem, _)| options.stem.is_none_or(|wanted| wanted == *stem))
        .cloned()
        .collect();
    let mut renderer = Renderer::open(&selected, mix)?;
    renderer.set_beats(beats);

    let extension = target
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_lowercase();
    let mut name = target
        .file_name()
        .context("nome de arquivo inválido")?
        .to_owned();
    name.push(".parcial");
    let partial = target.with_file_name(name);
    let result = match extension.as_str() {
        "wav" => write_wav(&mut renderer, &partial, &mut progress),
        "mp3" => write_mp3(&mut renderer, &partial, &mut progress),
        _ => bail!("escolha um arquivo .wav ou .mp3"),
    };
    let result = result.and_then(|()| Ok(fs::rename(&partial, target)?));
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result.with_context(|| format!("não foi possível exportar {}", target.display()))
}

fn blocks(
    renderer: &mut Renderer,
    progress: &mut impl FnMut(f64),
    mut write: impl FnMut(&[i16]) -> Result<()>,
) -> Result<()> {
    let total = (renderer.duration() / renderer.speed() * f64::from(SAMPLE_RATE)).round() as usize;
    let mut audio = vec![0.0; BLOCK * 2];
    let mut samples = Vec::with_capacity(BLOCK * 2);
    let mut done = 0;
    while done < total {
        let count = BLOCK.min(total - done);
        renderer.render(&mut audio[..count * 2])?;
        samples.clear();
        samples.extend(
            audio[..count * 2]
                .iter()
                .map(|v| (v * 32_767.0).round() as i16),
        );
        write(&samples)?;
        done += count;
        progress(done as f64 / total as f64);
    }
    Ok(())
}

fn write_wav(renderer: &mut Renderer, path: &Path, progress: &mut impl FnMut(f64)) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)?;
    blocks(renderer, progress, |samples| {
        for sample in samples {
            writer.write_sample(*sample)?;
        }
        Ok(())
    })?;
    writer.finalize()?;
    Ok(())
}

fn write_mp3(renderer: &mut Renderer, path: &Path, progress: &mut impl FnMut(f64)) -> Result<()> {
    let mut encoder = Builder::new().context("codificador MP3 indisponível")?;
    let failed = |error| anyhow!("codificador MP3: {error}");
    encoder.set_num_channels(2).map_err(failed)?;
    encoder.set_sample_rate(SAMPLE_RATE).map_err(failed)?;
    encoder.set_brate(Bitrate::Kbps320).map_err(failed)?;
    encoder.set_quality(Quality::NearBest).map_err(failed)?;
    encoder.set_to_write_vbr_tag(false).map_err(failed)?;
    let mut encoder = encoder.build().map_err(failed)?;

    let mut file = BufWriter::new(fs::File::create(path)?);
    let mut encoded = Vec::new();
    blocks(renderer, progress, |samples| {
        encoded.clear();
        encoded.reserve(max_required_buffer_size(samples.len() / 2));
        encoder
            .encode_to_vec(InterleavedPcm(samples), &mut encoded)
            .map_err(|error| anyhow!("codificador MP3: {error}"))?;
        Ok(file.write_all(&encoded)?)
    })?;
    encoded.clear();
    encoded.reserve(max_required_buffer_size(0));
    encoder
        .flush_to_vec::<FlushNoGap>(&mut encoded)
        .map_err(|error| anyhow!("codificador MP3: {error}"))?;
    file.write_all(&encoded)?;
    file.flush()?;
    Ok(())
}
