use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use musie_audio::{Stereo, write_library_wav};
use musie_domain::{SAMPLE_RATE, Stem};

/// Faixas temporárias, apagadas ao fim do teste.
pub struct Fixture {
    dir: PathBuf,
    pub stems: Vec<(Stem, PathBuf)>,
}

impl Fixture {
    pub fn new(tracks: Vec<(Stem, Vec<f32>)>) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "musie-engine-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir(&dir).unwrap();
        let stems = tracks
            .into_iter()
            .map(|(stem, samples)| {
                let path = dir.join(stem.file_stem());
                let audio = Stereo {
                    channels: [samples.clone(), samples],
                    sample_rate: SAMPLE_RATE,
                };
                write_library_wav(&path, &audio).unwrap();
                (stem, path)
            })
            .collect();
        Self { dir, stems }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn tone(frequency: f64, seconds: f64) -> Vec<f32> {
    (0..(seconds * f64::from(SAMPLE_RATE)) as usize)
        .map(|i| {
            let phase = i as f64 * frequency * std::f64::consts::TAU / f64::from(SAMPLE_RATE);
            (phase.sin() * 0.3) as f32
        })
        .collect()
}

/// Um estalo curto em cada instante pedido.
pub fn clicks(seconds: f64, at: &[f64]) -> Vec<f32> {
    let mut samples = vec![0.0; (seconds * f64::from(SAMPLE_RATE)) as usize];
    for time in at {
        let start = (time * f64::from(SAMPLE_RATE)) as usize;
        for (i, sample) in samples[start..start + 200].iter_mut().enumerate() {
            *sample = (i as f32 * 0.6).sin() * 0.6 * (1.0 - i as f32 / 200.0);
        }
    }
    samples
}

/// Frequência estimada pela contagem de cruzamentos por zero (canal esquerdo).
pub fn frequency(interleaved: &[f32]) -> f64 {
    let left: Vec<f32> = interleaved.iter().step_by(2).copied().collect();
    let crossings = left
        .windows(2)
        .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
        .count();
    crossings as f64 * f64::from(SAMPLE_RATE) / left.len() as f64
}

pub fn peak_time(interleaved: &[f32]) -> f64 {
    let (index, _) = interleaved
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .unwrap();
    (index / 2) as f64 / f64::from(SAMPLE_RATE)
}

pub fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|v| v * v).sum::<f32>() / samples.len() as f32).sqrt()
}
