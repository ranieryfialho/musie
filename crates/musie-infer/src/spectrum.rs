//! STFT e iSTFT com as mesmas convenções do Demucs.

use std::sync::Arc;

use anyhow::Result;
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

const FFT_SIZE: usize = 4096;
const HOP: usize = FFT_SIZE / 4;
const PAD: usize = HOP / 2 * 3;
/// Soma das janelas de Hann ao quadrado com 75% de sobreposição.
const WINDOW_ENERGY: f32 = 1.5;

/// O Demucs descarta a frequência mais alta.
pub const BINS: usize = FFT_SIZE / 2;

pub struct Spectrum {
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    window: Vec<f32>,
    scale: f32,
}

impl Spectrum {
    pub fn new() -> Self {
        let mut planner = RealFftPlanner::new();
        let window = (0..FFT_SIZE)
            .map(|i| {
                let phase = std::f64::consts::TAU * i as f64 / FFT_SIZE as f64;
                (0.5 - 0.5 * phase.cos()) as f32
            })
            .collect();
        Self {
            forward: planner.plan_fft_forward(FFT_SIZE),
            inverse: planner.plan_fft_inverse(FFT_SIZE),
            window,
            scale: 1.0 / (FFT_SIZE as f32).sqrt(),
        }
    }

    pub const fn frames(samples: usize) -> usize {
        samples.div_ceil(HOP)
    }

    /// Escreve as partes real e imaginária, cada uma como `[BINS, frames]`.
    pub fn analyze(&self, signal: &[f32], real: &mut [f32], imaginary: &mut [f32]) -> Result<()> {
        let frames = Self::frames(signal.len());
        let mut buffer = self.forward.make_input_vec();
        let mut bins = self.forward.make_output_vec();
        for frame in 0..frames {
            for (offset, (value, window)) in buffer.iter_mut().zip(&self.window).enumerate() {
                let position = (frame * HOP + offset) as isize - PAD as isize;
                *value = signal[reflect(position, signal.len())] * window;
            }
            self.forward.process(&mut buffer, &mut bins)?;
            for (bin, value) in bins[..BINS].iter().enumerate() {
                real[bin * frames + frame] = value.re * self.scale;
                imaginary[bin * frames + frame] = value.im * self.scale;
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
        let frames = Self::frames(output.len());
        let mut bins = self.inverse.make_input_vec();
        let mut buffer = self.inverse.make_output_vec();
        let gain = self.scale / WINDOW_ENERGY;
        for frame in 0..frames {
            for (bin, value) in bins[..BINS].iter_mut().enumerate() {
                let index = bin * frames + frame;
                *value = Complex32::new(real[index], imaginary[index]);
            }
            bins[0].im = 0.0;
            bins[BINS] = Complex32::ZERO;
            self.inverse.process(&mut bins, &mut buffer)?;
            for (offset, (value, window)) in buffer.iter().zip(&self.window).enumerate() {
                if let Some(target) = (frame * HOP + offset).checked_sub(PAD)
                    && let Some(sample) = output.get_mut(target)
                {
                    *sample += value * window * gain;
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
        let signal: Vec<f32> = (0..40_000).map(|i| (i as f32 * 0.05).sin() * 0.4).collect();
        let size = BINS * Spectrum::frames(signal.len());
        let (mut real, mut imaginary) = (vec![0.0; size], vec![0.0; size]);
        let spectrum = Spectrum::new();
        spectrum
            .analyze(&signal, &mut real, &mut imaginary)
            .unwrap();
        let mut output = vec![0.0; signal.len()];
        spectrum
            .synthesize_into(&real, &imaginary, &mut output)
            .unwrap();
        for index in FFT_SIZE..signal.len() - FFT_SIZE {
            assert!(
                (signal[index] - output[index]).abs() < 1e-4,
                "amostra {index}"
            );
        }
    }
}
