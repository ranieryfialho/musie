//! Espectros de entrada dos modelos, iguais aos usados no treino.

use std::f32::consts::TAU;

use anyhow::Result;
use realfft::RealFftPlanner;
use realfft::num_complex::Complex;

use crate::RATE;

pub const MEL_BANDS: usize = 128;
pub const NOTE_BINS: usize = 252;
/// Amostras entre dois quadros do espectro de notas.
pub const NOTE_HOP: usize = 512;

const MEL_HOP: usize = RATE / crate::rhythm::FPS;
const MEL_WINDOW: usize = 1024;
/// Janelas do espectro de notas, das graves às agudas. Cada nota usa a menor em que cabe.
const NOTE_WINDOWS: [usize; 3] = [32_768, 4096, 512];
/// Na última, as notas são mais curtas que um quadro: a janela dobra e a fase é ignorada.
const SHORT_WINDOW: usize = 1024;
const BINS_PER_OCTAVE: f64 = 36.0;
const BINS_PER_SEMITONE: f64 = BINS_PER_OCTAVE / 12.0;
/// Desvio de afinação, em raias, a partir do qual o espectro é refeito.
const OUT_OF_TUNE: f64 = 0.5;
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

/// Espectro com três raias por semitom, `NOTE_BINS` por quadro, acompanhando a afinação da
/// música, que pode não ser a de 440 Hz.
pub fn notes(audio: &[f32]) -> Result<Vec<f32>> {
    let spectrum = tuned_notes(audio, 0.0)?;
    let tuning = tuning(&spectrum);
    if tuning.abs() < OUT_OF_TUNE {
        return Ok(spectrum);
    }
    tuned_notes(audio, tuning)
}

/// Desvio da afinação, em raias: onde a energia se concentra dentro de cada semitom.
fn tuning(spectrum: &[f32]) -> f64 {
    /// As cinco primeiras oitavas, onde estão as fundamentais.
    const USEFUL: usize = 180;
    let mut bins = [0.0f64; USEFUL];
    for frame in spectrum.as_chunks::<NOTE_BINS>().0 {
        for (total, value) in bins.iter_mut().zip(frame) {
            *total += f64::from(*value);
        }
    }
    let turn = std::f64::consts::TAU / BINS_PER_SEMITONE;
    let sum: Complex<f64> = bins
        .iter()
        .enumerate()
        .map(|(bin, energy)| Complex::from_polar(*energy, bin as f64 * turn))
        .sum();
    sum.arg() / turn
}

fn tuned_notes(audio: &[f32], tuning: f64) -> Result<Vec<f32>> {
    let frames = audio.len() / NOTE_HOP + 1;
    let mut output = vec![0.0; frames * NOTE_BINS];
    let mut shorter = NOTE_WINDOWS.into_iter().skip(1).chain([0]);
    for longest in NOTE_WINDOWS {
        let next = shorter.next().unwrap_or(0) as f64;
        let limit = if longest == NOTE_WINDOWS[0] {
            f64::INFINITY
        } else {
            longest as f64
        };
        let range: Vec<usize> = (0..NOTE_BINS)
            .filter(|note| (next..limit).contains(&(note_length(*note, tuning) - 1e-9)))
            .collect();
        let short = longest < SHORT_WINDOW;
        let window = longest.max(SHORT_WINDOW);
        let fft = RealFftPlanner::new().plan_fft_forward(window);
        let kernels = range
            .iter()
            .map(|note| note_kernel(*note, tuning, window, short))
            .collect::<Result<Vec<_>>>()?;
        let taper: Vec<f32> = (0..window)
            .map(|i| 0.5 - 0.5 * (TAU * i as f32 / window as f32).cos())
            .collect();
        let (mut frame, mut bins) = (fft.make_input_vec(), fft.make_output_vec());
        for (index, output) in output.as_chunks_mut::<NOTE_BINS>().0.iter_mut().enumerate() {
            for (i, value) in frame.iter_mut().enumerate() {
                *value = (index * NOTE_HOP + i)
                    .checked_sub(window / 2)
                    .and_then(|position| audio.get(position))
                    .copied()
                    .unwrap_or(0.0);
            }
            if short {
                for (value, taper) in frame.iter_mut().zip(&taper) {
                    *value *= taper;
                }
            }
            fft.process(&mut frame, &mut bins)?;
            for (note, (first, kernel)) in range.iter().zip(&kernels) {
                let pairs = kernel.iter().zip(&bins[*first..]);
                output[*note] = if short {
                    pairs.map(|(k, b)| k.norm() * b.norm()).sum()
                } else {
                    pairs.map(|(k, b)| k * b).sum::<Complex<f32>>().norm()
                };
            }
        }
    }
    Ok(output)
}

fn note_frequency(note: usize, tuning: f64) -> f64 {
    LOWEST_NOTE * 2f64.powf((note as f64 + tuning) / BINS_PER_OCTAVE)
}

/// Duração da nota analisada, em amostras: as graves precisam de mais tempo.
fn note_length(note: usize, tuning: f64) -> f64 {
    let step = 2f64.powf(2.0 / BINS_PER_OCTAVE);
    (step + 1.0) / (step - 1.0) * RATE as f64 / note_frequency(note, tuning)
}

/// Resposta em frequência de uma nota: primeira raia e pesos.
fn note_kernel(
    note: usize,
    tuning: f64,
    window: usize,
    short: bool,
) -> Result<(usize, Vec<Complex<f32>>)> {
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(window);
    let frequency = note_frequency(note, tuning);
    let length = note_length(note, tuning);
    let start = (-length / 2.0).floor() as isize;
    let count = ((length / 2.0).floor() as isize - start) as usize;
    // A nota é complexa: as partes real e imaginária são transformadas em separado.
    let mut parts = [fft.make_input_vec(), fft.make_input_vec()];
    // A soma da janela é metade do tamanho; a raiz compensa a duração da nota.
    let scale = if short {
        length / (window as f64).sqrt()
    } else {
        length.sqrt()
    };
    let gain = scale / (count as f64 / 2.0) / window as f64;
    for i in 0..count {
        let taper = 0.5 - 0.5 * (i as f64 / count as f64 * std::f64::consts::TAU).cos();
        let phase = (start + i as isize) as f64 * frequency / RATE as f64;
        let (sin, cos) = (phase * std::f64::consts::TAU).sin_cos();
        // As notas mais graves passam um pouco da janela.
        let position = (window / 2)
            .checked_add_signed(start + i as isize)
            .filter(|position| *position < window);
        if let Some(position) = position {
            parts[0][position] = (taper * cos * gain) as f32;
            parts[1][position] = (taper * sin * gain) as f32;
        }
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
        // Lá 3 (220 Hz): 33 semitons acima do dó 1, três raias por semitom. As outras duas
        // notas usam janelas menores.
        for (frequency, bin) in [(220.0, 99), (880.0, 171), (3520.0, 243)] {
            let spectrum = tuned_notes(&tone(frequency), 0.0).unwrap();
            assert_eq!(loudest(&spectrum[80 * NOTE_BINS..81 * NOTE_BINS]), bin);
        }
    }

    #[test]
    fn follows_the_tuning_of_the_song() {
        for cents in [-45.0, -30.0, 30.0, 45.0f32] {
            let audio = tone(220.0 * 2f32.powf(cents / 1200.0));
            let found = tuning(&tuned_notes(&audio, 0.0).unwrap()) * 100.0 / BINS_PER_SEMITONE;
            assert!(
                (found - f64::from(cents)).abs() < 5.0,
                "{found} em vez de {cents}"
            );
            let spectrum = notes(&audio).unwrap();
            assert_eq!(loudest(&spectrum[80 * NOTE_BINS..81 * NOTE_BINS]), 99);
        }
    }

    #[test]
    fn mel_has_one_frame_every_twenty_milliseconds() {
        let spectrum = mel(&tone(220.0)).unwrap();
        assert_eq!(spectrum.len(), 201 * MEL_BANDS);
        assert!(loudest(&spectrum[100 * MEL_BANDS..101 * MEL_BANDS]) < 20);
    }
}
