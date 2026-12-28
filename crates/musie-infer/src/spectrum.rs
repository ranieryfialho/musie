//! STFT e iSTFT com as convenções de cada modelo.

use std::sync::Arc;

use anyhow::Result;
use musie_domain::Model;
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

const FFT_SIZE: usize = 4096;
const HOP: usize = FFT_SIZE / 4;

pub struct Spectrum {
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    window: Vec<f32>,
    /// Amostras refletidas antes do início do sinal.
    pad: usize,
    pub bins: usize,
    pub frames: usize,
    /// Quanto as janelas somam em cada amostra do trecho reconstruído.
    energy: Vec<f32>,
}

impl Spectrum {
    /// Prepara a transformada para trechos de `samples` amostras.
    pub fn new(model: Model, samples: usize) -> Self {
        let mut planner = RealFftPlanner::new();
        let (window, pad, bins, frames) = match model {
            // O Demucs usa Hann e descarta a frequência mais alta.
            Model::Htdemucs | Model::Instruments => (
                (0..FFT_SIZE)
                    .map(|i| {
                        let phase = std::f64::consts::TAU * i as f64 / FFT_SIZE as f64;
                        (0.5 - 0.5 * phase.cos()) as f32
                    })
                    .collect(),
                HOP / 2 * 3,
                FFT_SIZE / 2,
                samples.div_ceil(HOP),
            ),
            // O SCNet foi treinado sem janela.
            Model::ScnetXl => (
                vec![1.0; FFT_SIZE],
                FFT_SIZE / 2,
                FFT_SIZE / 2 + 1,
                samples / HOP + 1,
            ),
        };
        let energy = match model {
            // Hann ao quadrado com 75% de sobreposição soma sempre 1,5.
            Model::Htdemucs | Model::Instruments => vec![1.5; samples],
            Model::ScnetXl => (0..samples)
                .map(|sample| {
                    let position = sample + pad;
                    let last = (position / HOP).min(frames - 1);
                    let first = (position + 1).saturating_sub(FFT_SIZE).div_ceil(HOP);
                    (last + 1 - first) as f32
                })
                .collect(),
        };
        Self {
            forward: planner.plan_fft_forward(FFT_SIZE),
            inverse: planner.plan_fft_inverse(FFT_SIZE),
            window,
            pad,
            bins,
            frames,
            energy,
        }
    }

    /// Valores de cada parte, real ou imaginária, organizados como `[bins, frames]`.
    pub fn plane(&self) -> usize {
        self.bins * self.frames
    }

    fn scale() -> f32 {
        1.0 / (FFT_SIZE as f32).sqrt()
    }

    pub fn analyze(&self, signal: &[f32], real: &mut [f32], imaginary: &mut [f32]) -> Result<()> {
        let mut buffer = self.forward.make_input_vec();
        let mut bins = self.forward.make_output_vec();
        for frame in 0..self.frames {
            for (offset, (value, window)) in buffer.iter_mut().zip(&self.window).enumerate() {
                let position = (frame * HOP + offset) as isize - self.pad as isize;
                *value = signal[reflect(position, signal.len())] * window;
            }
            self.forward.process(&mut buffer, &mut bins)?;
            for (bin, value) in bins[..self.bins].iter().enumerate() {
                real[bin * self.frames + frame] = value.re * Self::scale();
                imaginary[bin * self.frames + frame] = value.im * Self::scale();
            }
        }
        Ok(())
    }

    /// Reconstrói o sinal e o soma em `output`.
    pub fn synthesize_into(
        &self,
        real: &[f32],
        imaginary: &[f32],
        output: &mut [f32],
    ) -> Result<()> {
        let mut bins = self.inverse.make_input_vec();
        let mut buffer = self.inverse.make_output_vec();
        for frame in 0..self.frames {
            bins.fill(Complex32::ZERO);
            for (bin, value) in bins[..self.bins].iter_mut().enumerate() {
                let index = bin * self.frames + frame;
                *value = Complex32::new(real[index], imaginary[index]);
            }
            // Os extremos de um sinal real não têm parte imaginária.
            bins[0].im = 0.0;
            bins[FFT_SIZE / 2].im = 0.0;
            self.inverse.process(&mut bins, &mut buffer)?;
            for (offset, (value, window)) in buffer.iter().zip(&self.window).enumerate() {
                if let Some(target) = (frame * HOP + offset).checked_sub(self.pad)
                    && let Some(sample) = output.get_mut(target)
                {
                    *sample += value * window * Self::scale() / self.energy[target];
                }
            }
        }
        Ok(())
    }
}

fn reflect(position: isize, length: usize) -> usize {
    let last = length as isize - 1;
    let position = position.abs();
    (if position > last {
        2 * last - position
    } else {
        position
    }) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflects_without_repeating_the_edge() {
        assert_eq!(
            [-2, -1, 0, 9, 10, 11].map(|p| reflect(p, 10)),
            [2, 1, 0, 9, 8, 7]
        );
    }

    #[test]
    fn round_trip_restores_the_signal() {
        let signal: Vec<f32> = (0..HOP * 39)
            .map(|i| (i as f32 * 0.05).sin() * 0.4)
            .collect();
        // O Demucs perde as bordas, que são cobertas pela sobreposição dos trechos.
        for (model, edge) in [(Model::Htdemucs, FFT_SIZE), (Model::ScnetXl, 0)] {
            let spectrum = Spectrum::new(model, signal.len());
            let (mut real, mut imaginary) =
                (vec![0.0; spectrum.plane()], vec![0.0; spectrum.plane()]);
            spectrum
                .analyze(&signal, &mut real, &mut imaginary)
                .unwrap();
            let mut output = vec![0.0; signal.len()];
            spectrum
                .synthesize_into(&real, &imaginary, &mut output)
                .unwrap();
            for index in edge..signal.len() - edge {
                assert!(
                    (signal[index] - output[index]).abs() < 1e-4,
                    "{model:?}, amostra {index}"
                );
            }
        }
    }
}
