//! Execução local dos modelos de separação.

mod spectrum;

use std::path::Path;

use anyhow::{Context, Result, ensure};
use musie_domain::Stem;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::TensorRef;

use spectrum::{BINS, Spectrum};

const SEGMENT: usize = 343_980;
const STRIDE: usize = SEGMENT / 4 * 3;
const FRAMES: usize = Spectrum::frames(SEGMENT);
const PLANE: usize = BINS * FRAMES;
/// Ordem das faixas na saída do htdemucs.
const STEMS: [Stem; 4] = [Stem::Drums, Stem::Bass, Stem::Other, Stem::Vocals];

pub type Channels = [Vec<f32>; 2];

pub struct Separator {
    session: Session,
    spectrum: Spectrum,
}

impl Separator {
    pub fn load(runtime: &Path, model: &Path, threads: usize) -> Result<Self> {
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
            .commit_from_file(model)
            .with_context(|| format!("não foi possível carregar o modelo {}", model.display()))?;
        Ok(Self {
            session,
            spectrum: Spectrum::new(),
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

        let (mean, deviation) = loudness(mix);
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

        let total = length.div_ceil(STRIDE);
        progress(0, total);
        for index in 0..total {
            let offset = index * STRIDE;
            let size = SEGMENT.min(length - offset);
            let margin = (SEGMENT - size) / 2;
            let segment = extract(&normalized, offset as isize - margin as isize);
            let separated = self.run_segment(&segment)?;
            for (stem, channels) in output.iter_mut().enumerate() {
                for (channel, target) in channels.iter_mut().enumerate() {
                    let start = (stem * 2 + channel) * SEGMENT + margin;
                    let source = &separated[start..start + size];
                    for (i, value) in source.iter().enumerate() {
                        target[offset + i] += value * weight(i);
                    }
                }
            }
            for (i, value) in weights[offset..offset + size].iter_mut().enumerate() {
                *value += weight(i);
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

    /// Recebe `[2, SEGMENT]` e devolve `[4, 2, SEGMENT]`.
    fn run_segment(&mut self, mix: &[f32]) -> Result<Vec<f32>> {
        let mut spec = vec![0.0f32; 4 * PLANE];
        for (signal, planes) in mix
            .as_chunks::<SEGMENT>()
            .0
            .iter()
            .zip(spec.as_chunks_mut::<{ 2 * PLANE }>().0)
        {
            let (real, imaginary) = planes.split_at_mut(PLANE);
            self.spectrum.analyze(signal, real, imaginary)?;
        }

        let outputs = self.session.run(ort::inputs![
            "mix" => TensorRef::from_array_view(([1usize, 2, SEGMENT], mix))?,
            "spec" => TensorRef::from_array_view(([1usize, 4, BINS, FRAMES], spec.as_slice()))?,
        ])?;
        let (_, spec_out) = outputs["spec_out"].try_extract_tensor::<f32>()?;
        let (_, wave_out) = outputs["wave_out"].try_extract_tensor::<f32>()?;
        ensure!(
            spec_out.len() == 16 * PLANE && wave_out.len() == 8 * SEGMENT,
            "o modelo devolveu um formato inesperado"
        );

        let mut result = wave_out.to_vec();
        for (planes, signal) in spec_out
            .as_chunks::<{ 2 * PLANE }>()
            .0
            .iter()
            .zip(result.as_chunks_mut::<SEGMENT>().0)
        {
            let (real, imaginary) = planes.split_at(PLANE);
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
fn extract(mix: &Channels, start: isize) -> Vec<f32> {
    let mut segment = vec![0.0; 2 * SEGMENT];
    for (source, target) in mix.iter().zip(segment.as_chunks_mut::<SEGMENT>().0) {
        let from = start.max(0) as usize;
        let to = ((start + SEGMENT as isize) as usize).min(source.len());
        let shift = (from as isize - start) as usize;
        target[shift..shift + to - from].copy_from_slice(&source[from..to]);
    }
    segment
}

/// Peso triangular que suaviza a emenda entre segmentos.
fn weight(index: usize) -> f32 {
    (index + 1).min(SEGMENT - index) as f32 / (SEGMENT / 2) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_pads_both_ends_with_silence() {
        let mix = [vec![1.0; 10], vec![2.0; 10]];
        let segment = extract(&mix, -5);
        assert_eq!(&segment[..5], &[0.0; 5]);
        assert_eq!(&segment[5..15], &[1.0; 10]);
        assert_eq!(segment[15], 0.0);
        assert_eq!(segment[SEGMENT + 5], 2.0);
    }

    #[test]
    fn weights_are_positive_and_symmetric() {
        assert!(weight(0) > 0.0);
        assert_eq!(weight(0), weight(SEGMENT - 1));
        assert_eq!(weight(SEGMENT / 2 - 1), 1.0);
    }

    #[test]
    fn silence_does_not_divide_by_zero() {
        let (mean, deviation) = loudness(&[vec![0.0; 4], vec![0.0; 4]]);
        assert_eq!(mean, 0.0);
        assert!(deviation > 0.0);
    }
}
