//! Execução local dos modelos de separação.

mod spectrum;

use std::path::Path;

use anyhow::{Context, Result, ensure};
use musie_domain::{Model, Stem};
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::TensorRef;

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

pub struct Separator {
    model: Model,
    session: Session,
    spectrum: Spectrum,
}

impl Separator {
    pub fn load(runtime: &Path, model: Model, path: &Path, threads: usize) -> Result<Self> {
        let environment = ort::init_from(runtime)
            .with_context(|| format!("não foi possível carregar {}", runtime.display()))?
            .build()?;
        let session = Session::builder(&environment)?
            .with_optimization_level(GraphOptimizationLevel::All)
            .map_err(ort::Error::<()>::from)?
            .with_intra_threads(threads)
            .map_err(ort::Error::<()>::from)?
            // Sem reaproveitar blocos, o pico de memória cai pela metade e o tempo sobe uns 8%.
            .with_memory_pattern(false)
            .map_err(ort::Error::<()>::from)?
            .with_execution_providers([ort::ep::CPU::default().with_arena_allocator(false).build()])
            .map_err(ort::Error::<()>::from)?
            .commit_from_file(path)
            .with_context(|| format!("não foi possível carregar o modelo {}", path.display()))?;
        Ok(Self {
            model,
            session,
            spectrum: Spectrum::new(model, segment_size(model)),
        })
    }

    /// Separa um áudio estéreo de 44,1 kHz. `progress` recebe (concluídos, total).
    pub fn separate(
        &mut self,
        mix: &Channels,
        mut progress: impl FnMut(usize, usize),
    ) -> Result<Vec<(Stem, Channels)>> {
        let length = mix[0].len();
        ensure!(
            length > 0 && length == mix[1].len(),
            "áudio vazio ou canais com tamanhos diferentes"
        );

        let segment_size = segment_size(self.model);
        let stride = segment_size / 4 * 3;
        let (mean, deviation) = match self.model {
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
        progress(0, total);
        for index in 0..total {
            let offset = index * stride;
            let size = segment_size.min(length - offset);
            let margin = (segment_size - size) / 2;
            let segment = extract(&normalized, offset as isize - margin as isize, segment_size);
            let separated = self.run_segment(&segment)?;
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
            progress(index + 1, total);
        }

        for channel in output.iter_mut().flatten() {
            for (value, weight) in channel.iter_mut().zip(&weights) {
                *value = *value / weight * deviation + mean;
            }
        }
        Ok(STEMS.into_iter().zip(output).collect())
    }

    /// Recebe os dois canais em sequência e devolve as quatro faixas, também em sequência.
    fn run_segment(&mut self, mix: &[f32]) -> Result<Vec<f32>> {
        let size = mix.len() / 2;
        let plane = self.spectrum.plane();
        let mut spec = vec![0.0f32; 4 * plane];
        for (signal, planes) in mix.chunks_exact(size).zip(spec.chunks_exact_mut(2 * plane)) {
            let (real, imaginary) = planes.split_at_mut(plane);
            self.spectrum.analyze(signal, real, imaginary)?;
        }

        let shape = [1, 4, self.spectrum.bins, self.spectrum.frames];
        let spec = TensorRef::from_array_view((shape, spec.as_slice()))?;
        let outputs = match self.model {
            Model::Htdemucs => self.session.run(ort::inputs![
                "mix" => TensorRef::from_array_view(([1, 2, size], mix))?,
                "spec" => spec,
            ])?,
            Model::ScnetXl => self.session.run(ort::inputs!["spec" => spec])?,
        };
        // O htdemucs também devolve uma parte já em forma de onda.
        let mut result = match self.model {
            Model::Htdemucs => outputs["wave_out"].try_extract_tensor::<f32>()?.1.to_vec(),
            Model::ScnetXl => vec![0.0; 8 * size],
        };
        let (_, spec_out) = outputs["spec_out"].try_extract_tensor::<f32>()?;
        ensure!(
            spec_out.len() == 16 * plane && result.len() == 8 * size,
            "o modelo devolveu um formato inesperado"
        );
        for (planes, signal) in spec_out
            .chunks_exact(2 * plane)
            .zip(result.chunks_exact_mut(size))
        {
            let (real, imaginary) = planes.split_at(plane);
            self.spectrum.synthesize_into(real, imaginary, signal)?;
        }
        Ok(result)
    }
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
