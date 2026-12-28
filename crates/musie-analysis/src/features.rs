//! Espectros de entrada dos modelos, iguais aos usados no treino.

use std::f32::consts::TAU;

use anyhow::Result;
use realfft::RealFftPlanner;
use realfft::num_complex::Complex;

use crate::RATE;

pub const MEL_BANDS: usize = 128;
pub const NOTE_BINS: usize = 144;
/// Amostras entre dois quadros do espectro de notas.
pub const NOTE_HOP: usize = 2048;

const MEL_HOP: usize = RATE / crate::rhythm::FPS;
const MEL_WINDOW: usize = 1024;
const NOTE_WINDOW: usize = 32_768;
const BINS_PER_OCTAVE: f64 = 24.0;
/// Dó 1, em Hz.
const LOWEST_NOTE: f64 = 32.703_195_662_574_83;

/// Espectrograma mel em logaritmo, `MEL_BANDS` valores por quadro.
pub fn mel(audio: &[f32]) -> Result<Vec<f32>> {
    let fft = RealFftPlanner::new().plan_fft_forward(MEL_WINDOW);
    let window: Vec<f32> = (0..MEL_WINDOW)
        .map(|i| 0.5 - 0.5 * (TAU * i as f32 / MEL_WINDOW as f32).cos())
        .collect();
    let filters = mel_filters(MEL_BANDS, MEL_WINDOW, RATE, 30.0, 11_000.0, false);
    let scale = (MEL_WINDOW as f32).sqrt().recip();
    let (mut frame, mut bins) = (fft.make_input_vec(), fft.make_output_vec());
    let mut output = Vec::new();
    for center in (0..=audio.len()).step_by(MEL_HOP) {
        for (i, value) in frame.iter_mut().enumerate() {
            let position = (center + i) as isize - (MEL_WINDOW / 2) as isize;
            *value = reflected(audio, position) * window[i];
        }
        fft.process(&mut frame, &mut bins)?;
        output.extend(filters.iter().map(|(first, weights)| {
            let energy: f32 = weights
                .iter()
                .zip(&bins[*first..])
                .map(|(weight, bin)| weight * bin.norm() * scale)
                .sum();
            (1000.0 * energy).ln_1p()
        }));
    }
    Ok(output)
}

/// Espectrograma mel de um trecho de fala de até 30 s, completado com silêncio e com
/// uma linha por banda, como o Whisper espera.
pub fn speech_mel(audio: &[f32], bands: usize) -> Result<Vec<f32>> {
    const WINDOW: usize = 400;
    const HOP: usize = 160;
    const FRAMES: usize = 3000;
    let rate = crate::lyrics::RATE;
    let fft = RealFftPlanner::new().plan_fft_forward(WINDOW);
    let window: Vec<f32> = (0..WINDOW)
        .map(|i| 0.5 - 0.5 * (TAU * i as f32 / WINDOW as f32).cos())
        .collect();
    let filters = mel_filters(bands, WINDOW, rate, 0.0, rate as f64 / 2.0, true);
    let (mut frame, mut bins) = (fft.make_input_vec(), fft.make_output_vec());
    let mut output = vec![0.0f32; bands * FRAMES];
    for index in 0..FRAMES {
        for (i, value) in frame.iter_mut().enumerate() {
            let position = (index * HOP + i) as isize - (WINDOW / 2) as isize;
            let sample = audio.get(position.unsigned_abs()).copied().unwrap_or(0.0);
            *value = sample * window[i];
        }
        fft.process(&mut frame, &mut bins)?;
        for (band, (first, weights)) in filters.iter().enumerate() {
            let energy: f32 = weights
                .iter()
                .zip(&bins[*first..])
                .map(|(weight, bin)| weight * bin.norm_sqr())
                .sum();
            output[band * FRAMES + index] = energy.max(1e-10).log10();
        }
    }
    let floor = output.iter().copied().fold(f32::MIN, f32::max) - 8.0;
    for value in &mut output {
        *value = (value.max(floor) + 4.0) / 4.0;
    }
    Ok(output)
}

/// Fora dos limites, o áudio é espelhado.
fn reflected(audio: &[f32], position: isize) -> f32 {
    let last = audio.len() as isize - 1;
    let position = position.abs();
    let position = if position > last {
        2 * last - position
    } else {
        position
    };
    usize::try_from(position)
        .ok()
        .and_then(|position| audio.get(position))
        .copied()
        .unwrap_or(0.0)
}

/// Filtros triangulares na escala mel de Slaney: primeira raia e pesos.
fn mel_filters(
    bands: usize,
    window: usize,
    rate: usize,
    lowest: f64,
    highest: f64,
    equal_area: bool,
) -> Vec<(usize, Vec<f32>)> {
    let step = 6.4f64.ln() / 27.0;
    let to_mel = |hz: f64| {
        if hz < 1000.0 {
            hz * 3.0 / 200.0
        } else {
            15.0 + (hz / 1000.0).ln() / step
        }
    };
    let to_hz = |mel: f64| {
        if mel < 15.0 {
            mel * 200.0 / 3.0
        } else {
            1000.0 * (step * (mel - 15.0)).exp()
        }
    };
    let (low, high) = (to_mel(lowest), to_mel(highest));
    let edges: Vec<f64> = (0..bands + 2)
        .map(|i| to_hz(low + (high - low) * i as f64 / (bands + 1) as f64))
        .collect();
    edges
        .windows(3)
        .map(|edge| {
            let scale = if equal_area {
                2.0 / (edge[2] - edge[0])
            } else {
                1.0
            };
            let weights: Vec<f32> = (0..=window / 2)
                .map(|bin| {
                    let hz = bin as f64 * rate as f64 / window as f64;
                    let rising = (hz - edge[0]) / (edge[1] - edge[0]);
                    let falling = (edge[2] - hz) / (edge[2] - edge[1]);
                    (rising.min(falling).max(0.0) * scale) as f32
                })
                .collect();
            trimmed(&weights, |weight| *weight > 0.0)
        })
        .collect()
}

/// Espectro com uma raia a cada quarto de tom, em logaritmo, `NOTE_BINS` por quadro.
pub fn notes(audio: &[f32]) -> Result<Vec<f32>> {
    let fft = RealFftPlanner::new().plan_fft_forward(NOTE_WINDOW);
    let kernels = note_kernels()?;
    let (mut frame, mut bins) = (fft.make_input_vec(), fft.make_output_vec());
    let mut output = Vec::new();
    for center in (0..=audio.len()).step_by(NOTE_HOP) {
        for (i, value) in frame.iter_mut().enumerate() {
            *value = (center + i)
                .checked_sub(NOTE_WINDOW / 2)
                .and_then(|position| audio.get(position))
                .copied()
                .unwrap_or(0.0);
        }
        fft.process(&mut frame, &mut bins)?;
        output.extend(kernels.iter().map(|(first, kernel)| {
            let sum: Complex<f32> = kernel.iter().zip(&bins[*first..]).map(|(k, b)| k * b).sum();
            (sum.norm() + 1e-6).ln()
        }));
    }
    Ok(output)
}

/// Resposta em frequência de cada nota: primeira raia e pesos.
fn note_kernels() -> Result<Vec<(usize, Vec<Complex<f32>>)>> {
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(NOTE_WINDOW);
    let quality = 1.0 / (2f64.powf(1.0 / BINS_PER_OCTAVE) - 1.0);
    (0..NOTE_BINS)
        .map(|note| {
            let frequency = LOWEST_NOTE * 2f64.powf(note as f64 / BINS_PER_OCTAVE);
            let length = quality * RATE as f64 / frequency;
            let start = (-length / 2.0).floor() as isize;
            let count = ((length / 2.0).floor() as isize - start) as usize;
            // A nota é complexa: as partes real e imaginária são transformadas em separado.
            let mut parts = [fft.make_input_vec(), fft.make_input_vec()];
            // A soma da janela é metade do tamanho; a raiz compensa a duração da nota.
            let gain = length.sqrt() / (count as f64 / 2.0) / NOTE_WINDOW as f64;
            for i in 0..count {
                let window = 0.5 - 0.5 * (i as f64 / count as f64 * std::f64::consts::TAU).cos();
                let phase = (start + i as isize) as f64 * frequency / RATE as f64;
                let (sin, cos) = (phase * std::f64::consts::TAU).sin_cos();
                let position = (NOTE_WINDOW / 2).wrapping_add_signed(start + i as isize);
                parts[0][position] = (window * cos * gain) as f32;
                parts[1][position] = (window * sin * gain) as f32;
            }
            let mut spectra = [fft.make_output_vec(), fft.make_output_vec()];
            for (part, spectrum) in parts.iter_mut().zip(&mut spectra) {
                fft.process(part, spectrum)?;
            }
            let kernel: Vec<_> = spectra[0]
                .iter()
                .zip(&spectra[1])
                .map(|(real, imaginary)| (real + imaginary * Complex::i()).conj())
                .collect();
            let peak = kernel.iter().map(|k| k.norm()).fold(0.0, f32::max);
            Ok(trimmed(&kernel, |k| k.norm() > peak * 1e-3))
        })
        .collect()
}

/// Descarta as pontas sem relevância e devolve onde o que restou começa.
fn trimmed<T: Copy>(values: &[T], relevant: impl Fn(&T) -> bool) -> (usize, Vec<T>) {
    let first = values.iter().position(&relevant).unwrap_or(0);
    let end = values.iter().rposition(&relevant).map_or(first, |i| i + 1);
    (first, values[first..end].to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frequency: f32) -> Vec<f32> {
        (0..RATE * 4)
            .map(|i| (i as f32 / RATE as f32 * frequency * TAU).sin() * 0.3)
            .collect()
    }

    fn loudest(frame: &[f32]) -> usize {
        (0..frame.len())
            .max_by(|a, b| frame[*a].total_cmp(&frame[*b]))
            .unwrap()
    }

    #[test]
    fn a_note_lands_in_its_bin() {
        // Lá 3 (220 Hz): 33 semitons acima do dó 1, duas raias por semitom.
        let spectrum = notes(&tone(220.0)).unwrap();
        assert_eq!(loudest(&spectrum[20 * NOTE_BINS..21 * NOTE_BINS]), 66);
    }

    #[test]
    fn mel_has_one_frame_every_twenty_milliseconds() {
        let spectrum = mel(&tone(220.0)).unwrap();
        assert_eq!(spectrum.len(), 201 * MEL_BANDS);
        assert!(loudest(&spectrum[100 * MEL_BANDS..101 * MEL_BANDS]) < 20);
    }
}
