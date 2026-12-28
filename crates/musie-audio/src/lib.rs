//! Leitura e escrita de arquivos de áudio.

use std::fs::File;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use rubato::audioadapter::Adapter;
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as DecodeError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, StandardTag};

/// Áudio estéreo com um vetor por canal.
#[derive(Clone, Debug)]
pub struct Stereo {
    pub channels: [Vec<f32>; 2],
    pub sample_rate: u32,
}

impl Stereo {
    pub fn frames(&self) -> usize {
        self.channels[0].len()
    }
}

/// Decodifica o arquivo e o converte para estéreo na taxa pedida.
pub fn load(path: &Path, sample_rate: u32) -> Result<Stereo> {
    let audio = decode(path).with_context(|| format!("não foi possível ler {}", path.display()))?;
    resample(audio, sample_rate)
}

fn probe(path: &Path) -> Result<Box<dyn FormatReader>> {
    let source = MediaSourceStream::new(Box::new(File::open(path)?), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = path.extension().and_then(|value| value.to_str()) {
        hint.with_extension(extension);
    }
    symphonia::default::get_probe()
        .probe(
            &hint,
            source,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .context("formato de áudio não reconhecido")
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tags {
    pub title: Option<String>,
    pub artist: Option<String>,
}

/// Título e artista gravados no arquivo, quando existem.
pub fn tags(path: &Path) -> Tags {
    let mut tags = Tags::default();
    let Ok(mut format) = probe(path) else {
        return tags;
    };
    let mut metadata = format.metadata();
    let Some(revision) = metadata.skip_to_latest() else {
        return tags;
    };
    let containers = std::iter::once(&revision.media)
        .chain(revision.per_track.iter().map(|track| &track.metadata));
    for tag in containers.flat_map(|container| &container.tags) {
        let (slot, value) = match &tag.std {
            Some(StandardTag::TrackTitle(value)) => (&mut tags.title, value),
            Some(StandardTag::Artist(value)) => (&mut tags.artist, value),
            _ => continue,
        };
        if slot.is_none() && !value.trim().is_empty() {
            *slot = Some(value.trim().to_owned());
        }
    }
    tags
}

fn decode(path: &Path) -> Result<Stereo> {
    let mut format = probe(path)?;
    let track = format
        .default_track(TrackType::Audio)
        .context("o arquivo não tem áudio")?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .context("codec de áudio desconhecido")?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .context("codec de áudio não suportado")?;

    let mut channels = [Vec::new(), Vec::new()];
    let mut interleaved = Vec::<f32>::new();
    let mut layout = None;
    while let Some(packet) = format.next_packet()? {
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(DecodeError::DecodeError(_)) => continue,
            Err(error) => return Err(error.into()),
        };
        let current = (decoded.spec().rate(), decoded.spec().channels().count());
        if *layout.get_or_insert(current) != current {
            bail!("o formato do áudio muda no meio do arquivo");
        }
        interleaved.resize(decoded.samples_interleaved(), 0.0);
        decoded.copy_to_slice_interleaved(&mut interleaved);
        push_stereo(&interleaved, current.1, &mut channels);
    }
    let (sample_rate, _) = layout.context("nenhum áudio pôde ser decodificado")?;
    ensure!(!channels[0].is_empty(), "o arquivo de áudio está vazio");
    Ok(Stereo {
        channels,
        sample_rate,
    })
}

/// Mono é duplicado. Em multicanal, o terceiro canal (centro) vai para os dois lados.
fn push_stereo(interleaved: &[f32], count: usize, output: &mut [Vec<f32>; 2]) {
    for frame in interleaved.chunks_exact(count) {
        let (left, right) = match frame {
            [mono] => (*mono, *mono),
            [left, right] => (*left, *right),
            [left, right, center, ..] => {
                let center = center * std::f32::consts::FRAC_1_SQRT_2;
                (left + center, right + center)
            }
            [] => return,
        };
        output[0].push(left);
        output[1].push(right);
    }
}

/// Converte a taxa de amostragem.
pub fn resample(audio: Stereo, sample_rate: u32) -> Result<Stereo> {
    if audio.sample_rate == sample_rate {
        return Ok(audio);
    }
    let frames = audio.frames();
    let interleaved: Vec<f32> = audio.channels[0]
        .iter()
        .zip(&audio.channels[1])
        .flat_map(|(left, right)| [*left, *right])
        .collect();
    let input = InterleavedSlice::new(&interleaved, 2, frames)?;
    let mut resampler = Fft::<f32>::new(
        audio.sample_rate as usize,
        sample_rate as usize,
        1024,
        2,
        FixedSync::Both,
    )?;
    let output = resampler.process_all(&input, frames, None)?;
    let mut channels = [Vec::new(), Vec::new()];
    for (index, channel) in channels.iter_mut().enumerate() {
        channel.resize(output.frames(), 0.0);
        output.copy_from_channel_to_slice(index, 0, channel);
    }
    Ok(Stereo {
        channels,
        sample_rate,
    })
}

/// Grava em WAV de 32 bits (ponto flutuante), sem perda nem corte de picos.
pub fn write_wav(path: &Path, audio: &Stereo) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: audio.sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(path, spec)
        .with_context(|| format!("não foi possível gravar {}", path.display()))?;
    for (left, right) in audio.channels[0].iter().zip(&audio.channels[1]) {
        writer.write_sample(*left)?;
        writer.write_sample(*right)?;
    }
    writer.finalize()?;
    Ok(())
}

/// Folga da biblioteca: uma faixa separada pode passar do pico da música original.
pub const LIBRARY_HEADROOM: f32 = 2.0;

/// Formato interno da biblioteca: WAV de 16 bits com `LIBRARY_HEADROOM`.
pub fn write_library_wav(path: &Path, audio: &Stereo) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: audio.sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)
        .with_context(|| format!("não foi possível gravar {}", path.display()))?;
    for (left, right) in audio.channels[0].iter().zip(&audio.channels[1]) {
        for value in [left, right] {
            writer.write_sample((value / LIBRARY_HEADROOM * 32_768.0).round() as i16)?;
        }
    }
    writer.finalize()?;
    Ok(())
}

pub const PEAKS_PER_SECOND: usize = 50;

/// Um valor de 0 a 255 para cada 1/50 de segundo, para desenhar a forma de onda.
pub fn peaks(audio: &Stereo) -> Vec<u8> {
    let size = audio.sample_rate as usize / PEAKS_PER_SECOND;
    audio.channels[0]
        .chunks(size)
        .zip(audio.channels[1].chunks(size))
        .map(|(left, right)| {
            let peak = left
                .iter()
                .chain(right)
                .fold(0.0f32, |peak, v| peak.max(v.abs()));
            (peak.min(1.0) * 255.0).round() as u8
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, frames: u32) -> Vec<f32> {
        (0..frames)
            .map(|i| {
                ((f64::from(i) * 440.0 * std::f64::consts::TAU / f64::from(rate)).sin() * 0.5)
                    as f32
            })
            .collect()
    }

    #[test]
    fn mono_and_center_reach_both_sides() {
        let mut output = [Vec::new(), Vec::new()];
        push_stereo(&[0.5], 1, &mut output);
        push_stereo(&[0.0, 0.0, 1.0, 0.0, 0.0, 0.0], 6, &mut output);
        assert_eq!(output[0], output[1]);
        assert!((output[0][1] - 0.707).abs() < 1e-3);
    }

    #[test]
    fn resampling_keeps_duration_and_alignment() {
        let samples = tone(48_000, 48_000);
        let audio = Stereo {
            channels: [samples.clone(), samples],
            sample_rate: 48_000,
        };
        let result = resample(audio, 44_100).unwrap();
        assert_eq!(result.frames(), 44_100);
        let expected = tone(44_100, 44_100);
        let error = (2_000..42_000)
            .map(|i| (result.channels[1][i] - expected[i]).abs())
            .fold(0.0, f32::max);
        // O conversor pode deslocar o sinal em até meia amostra (cerca de 11 µs).
        assert!(error < 0.02, "erro máximo {error}");
    }

    #[test]
    fn wav_round_trip_is_lossless() {
        let path = std::env::temp_dir().join(format!("musie-wav-{}.wav", std::process::id()));
        let audio = Stereo {
            channels: [tone(44_100, 5_000), vec![1.5; 5_000]],
            sample_rate: 44_100,
        };
        write_wav(&path, &audio).unwrap();
        let loaded = load(&path, 44_100);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(loaded.unwrap().channels, audio.channels);
    }
}
