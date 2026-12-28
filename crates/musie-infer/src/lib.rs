//! Execução local dos modelos de separação.

mod runner;
mod spectrum;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use musie_domain::{Model, Place, Refusal, Stem};

use runner::{Input, Loaded, Loader, Runner};
use spectrum::Spectrum;

/// Ordem das faixas na saída dos dois modelos.
const STEMS: [Stem; 4] = [Stem::Drums, Stem::Bass, Stem::Other, Stem::Vocals];

pub type Channels = [Vec<f32>; 2];

/// Amostras que o modelo processa por vez.
const fn segment_size(model: Model) -> usize {
    match model {
        Model::Htdemucs => 343_980,
        Model::ScnetXl => 475 * 1024,
    }
}

/// Músicas mais curtas que isto não pagam o tempo de preparar a placa de vídeo.
const MIN_SEGMENTS_FOR_GRAPHICS: usize = 4;

pub struct Separator {
    loader: Loader,
    graphics: Option<PathBuf>,
    spectrum: Spectrum,
}

/// Andamento de uma separação.
#[derive(Clone, Copy, Debug)]
pub struct Progress {
    pub completed: usize,
    pub total: usize,
    pub place: Place,
}

impl Separator {
    /// `graphics` é o componente da placa de vídeo, se houver.
    pub fn new(
        runtime: &Path,
        model: Model,
        path: &Path,
        threads: usize,
        graphics: Option<&Path>,
    ) -> Result<Self> {
        let environment = ort::init_from(runtime)
            .with_context(|| format!("não foi possível carregar {}", runtime.display()))?
            .build()?;
        Ok(Self {
            loader: Loader {
                environment,
                model,
                path: path.to_owned(),
                threads,
            },
            graphics: graphics.map(Path::to_owned),
            spectrum: Spectrum::new(model, segment_size(model)),
        })
    }

    /// Separa um áudio estéreo de 44,1 kHz. `progress` recebe o andamento.
    pub fn separate(
        &mut self,
        mix: &Channels,
        mut progress: impl FnMut(Progress),
    ) -> Result<Vec<(Stem, Channels)>> {
        let length = mix[0].len();
        ensure!(
            length > 0 && length == mix[1].len(),
            "áudio vazio ou canais com tamanhos diferentes"
        );

        let segment_size = segment_size(self.loader.model);
        let stride = segment_size / 4 * 3;
        let (mean, deviation) = match self.loader.model {
            Model::Htdemucs => loudness(mix),
            Model::ScnetXl => (0.0, 1.0),
        };
        let normalized = mix.each_ref().map(|channel| {
            channel
                .iter()
                .map(|v| (v - mean) / deviation)
                .collect::<Vec<_>>()
        });
        let mut output: Vec<Channels> = STEMS
            .iter()
            .map(|_| [vec![0.0; length], vec![0.0; length]])
            .collect();
        let mut weights = vec![0.0f32; length];

        let total = length.div_ceil(stride);
        let mut report = |completed, place| {
            progress(Progress {
                completed,
                total,
                place,
            });
        };
        let loader = &self.loader;
        let mut runner = Runner::new(|| loader.processor())?;
        report(0, Place::Processor);
        if let Some(library) = &self.graphics
            && total >= MIN_SEGMENTS_FOR_GRAPHICS
        {
            match loader.graphics(library) {
                Ok(device) => runner.try_graphics(device),
                Err(error) => {
                    eprintln!("sem placa de vídeo: {error:#}");
                    runner.refuse(Refusal::Failed);
                }
            }
            report(0, runner.place());
        }
        for index in 0..total {
            let offset = index * stride;
            let size = segment_size.min(length - offset);
            let margin = (segment_size - size) / 2;
            let segment = extract(&normalized, offset as isize - margin as isize, segment_size);
            let separated = run_segment(&mut runner, &mut self.spectrum, &segment)?;
            for (stem, channels) in output.iter_mut().enumerate() {
                for (channel, target) in channels.iter_mut().enumerate() {
                    let start = (stem * 2 + channel) * segment_size + margin;
                    let source = &separated[start..start + size];
                    for (i, value) in source.iter().enumerate() {
                        target[offset + i] += value * weight(i, segment_size);
                    }
                }
            }
            for (i, value) in weights[offset..offset + size].iter_mut().enumerate() {
                *value += weight(i, segment_size);
            }
            report(index + 1, runner.place());
        }

        for channel in output.iter_mut().flatten() {
            for (value, weight) in channel.iter_mut().zip(&weights) {
                *value = *value / weight * deviation + mean;
            }
        }
        Ok(STEMS.into_iter().zip(output).collect())
    }
}

/// Recebe os dois canais em sequência e devolve as quatro faixas, também em sequência.
fn run_segment<L: FnMut() -> Result<Loaded>>(
    runner: &mut Runner<Loaded, L>,
    spectrum: &mut Spectrum,
    mix: &[f32],
) -> Result<Vec<f32>> {
    let size = mix.len() / 2;
    let plane = spectrum.plane();
    let mut spec = vec![0.0f32; 4 * plane];
    for (signal, planes) in mix.chunks_exact(size).zip(spec.chunks_exact_mut(2 * plane)) {
        let (real, imaginary) = planes.split_at_mut(plane);
        spectrum.analyze(signal, real, imaginary)?;
    }
    let output = runner.run(Input {
        wave: mix,
        spectrum: &spec,
        bins: spectrum.bins,
        frames: spectrum.frames,
    })?;
    let mut result = output.wave;
    if result.is_empty() {
        result.resize(8 * size, 0.0);
    }
    ensure!(
        output.spectrum.len() == 16 * plane && result.len() == 8 * size,
        "o modelo devolveu um formato inesperado"
    );
    for (planes, signal) in output
        .spectrum
        .chunks_exact(2 * plane)
        .zip(result.chunks_exact_mut(size))
    {
        let (real, imaginary) = planes.split_at(plane);
        spectrum.synthesize_into(real, imaginary, signal)?;
    }
    Ok(result)
}

/// Média e desvio padrão da soma mono, usados pelo Demucs para normalizar a entrada.
fn loudness(mix: &Channels) -> (f32, f32) {
    let mono = || {
        mix[0]
            .iter()
            .zip(&mix[1])
            .map(|(l, r)| (f64::from(*l) + f64::from(*r)) / 2.0)
    };
    let count = mix[0].len() as f64;
    let mean = mono().sum::<f64>() / count;
    let variance = mono().map(|v| (v - mean).powi(2)).sum::<f64>() / (count - 1.0).max(1.0);
    (mean as f32, (variance.sqrt() + 1e-8) as f32)
}

/// Copia um segmento a partir de `start`, com silêncio fora dos limites da música.
fn extract(mix: &Channels, start: isize, size: usize) -> Vec<f32> {
    let mut segment = vec![0.0; 2 * size];
    for (source, target) in mix.iter().zip(segment.chunks_exact_mut(size)) {
        let from = start.max(0) as usize;
        let to = ((start + size as isize) as usize).min(source.len());
        let shift = (from as isize - start) as usize;
        target[shift..shift + to - from].copy_from_slice(&source[from..to]);
    }
    segment
}

/// Peso triangular que suaviza a emenda entre segmentos.
fn weight(index: usize, size: usize) -> f32 {
    (index + 1).min(size - index) as f32 / (size / 2) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_pads_both_ends_with_silence() {
        let mix = [vec![1.0; 10], vec![2.0; 10]];
        let segment = extract(&mix, -5, 40);
        assert_eq!(&segment[..5], &[0.0; 5]);
        assert_eq!(&segment[5..15], &[1.0; 10]);
        assert_eq!(segment[15], 0.0);
        assert_eq!(segment[45], 2.0);
    }

    #[test]
    fn weights_are_positive_and_symmetric() {
        assert!(weight(0, 100) > 0.0);
        assert_eq!(weight(0, 100), weight(99, 100));
        assert_eq!(weight(49, 100), 1.0);
    }

    #[test]
    fn silence_does_not_divide_by_zero() {
        let (mean, deviation) = loudness(&[vec![0.0; 4], vec![0.0; 4]]);
        assert_eq!(mean, 0.0);
        assert!(deviation > 0.0);
    }
}
