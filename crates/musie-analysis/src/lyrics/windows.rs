//! Divide a voz em trechos que o modelo recebe por vez, cortando nos silêncios.

use std::ops::Range;

use super::RATE;

/// Quadros de 20 ms.
const FRAME: usize = RATE / 50;
/// O modelo recebe no máximo 30 segundos.
const LONGEST: usize = 30 * 50;
/// Um corte fora do silêncio só acontece depois disso.
const SHORTEST: usize = 18 * 50;
/// Silêncio que encerra o trecho.
const PAUSE: usize = 4 * 50;
/// Folga em volta da voz, para não cortar o começo nem o fim das palavras.
const MARGIN: usize = 15;

/// Volume da voz ao longo da música.
pub struct Voice {
    /// Duração, em amostras.
    length: usize,
    levels: Vec<f32>,
    threshold: f32,
}

impl Voice {
    pub fn new(audio: &[f32]) -> Self {
        let raw: Vec<f32> = audio
            .chunks(FRAME)
            .map(|frame| (frame.iter().map(|v| v * v).sum::<f32>() / frame.len() as f32).sqrt())
            .collect();
        let levels: Vec<f32> = (0..raw.len())
            .map(|i| {
                let near = &raw[i.saturating_sub(3)..(i + 4).min(raw.len())];
                near.iter().sum::<f32>() / near.len() as f32
            })
            .collect();
        let mut sorted = levels.clone();
        sorted.sort_by(f32::total_cmp);
        let loud = sorted.get(sorted.len() * 95 / 100).copied();
        Self {
            length: audio.len(),
            levels,
            // Abaixo disso é silêncio ou vazamento dos outros instrumentos.
            threshold: (loud.unwrap_or(0.0) * 0.08).max(0.002),
        }
    }

    fn sings(&self, frame: usize) -> bool {
        self.levels[frame] > self.threshold
    }

    /// Fração do intervalo, em segundos, em que há voz.
    pub fn presence(&self, start: f64, end: f64) -> f64 {
        let frame = |seconds: f64| ((seconds * 50.0) as usize).min(self.levels.len());
        let range = frame(start)..frame(end).max(frame(start));
        let count = range.len().max(1);
        range.filter(|frame| self.sings(*frame)).count() as f64 / count as f64
    }

    /// Trechos com voz, em amostras.
    pub fn windows(&self) -> Vec<Range<usize>> {
        let mut windows = Vec::new();
        let mut next = 0;
        while let Some(first) = (next..self.levels.len()).find(|frame| self.sings(*frame)) {
            let start = first.saturating_sub(MARGIN).max(next);
            let limit = (start + LONGEST).min(self.levels.len());
            let mut last = first;
            for frame in first..limit {
                if self.sings(frame) {
                    last = frame;
                } else if frame - last > PAUSE {
                    break;
                }
            }
            let mut end = (last + MARGIN).min(limit);
            let continues = (end..(end + PAUSE).min(self.levels.len())).any(|f| self.sings(f));
            if end == limit && continues {
                end = self.quietest(start + SHORTEST..limit);
            }
            windows.push(start * FRAME..(end * FRAME).min(self.length));
            next = end.max(start + 1);
        }
        windows
    }

    /// Metades de um trecho, cortado no ponto mais silencioso perto do meio.
    pub fn halves(&self, window: &Range<usize>) -> [Range<usize>; 2] {
        let (start, end) = (window.start / FRAME, window.end / FRAME);
        let quarter = (end - start) / 4;
        let middle = self.quietest(start + quarter..end - quarter) * FRAME;
        [window.start..middle, middle..window.end]
    }

    fn quietest(&self, range: Range<usize>) -> usize {
        let end = range.end;
        range
            .min_by(|a, b| self.levels[*a].total_cmp(&self.levels[*b]))
            .unwrap_or(end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Voz nos intervalos dados, em segundos.
    fn voice(length: usize, sung: &[(usize, usize)]) -> Voice {
        let audio: Vec<f32> = (0..length * RATE)
            .map(|i| {
                let sings = sung
                    .iter()
                    .any(|(from, to)| (*from..*to).contains(&(i / RATE)));
                if sings {
                    (i as f32 * 0.2).sin() * 0.3
                } else {
                    0.0
                }
            })
            .collect();
        Voice::new(&audio)
    }

    fn seconds(windows: &[Range<usize>]) -> Vec<(usize, usize)> {
        let round = |samples: usize| (samples as f64 / RATE as f64).round() as usize;
        windows
            .iter()
            .map(|w| (round(w.start), round(w.end)))
            .collect()
    }

    #[test]
    fn long_silences_are_skipped() {
        let windows = voice(100, &[(10, 20), (22, 30), (70, 80)]).windows();
        assert_eq!(seconds(&windows), [(10, 30), (70, 80)]);
        assert!(voice(10, &[]).windows().is_empty());
    }

    #[test]
    fn cuts_at_a_breath() {
        let windows = voice(60, &[(0, 25), (26, 50)]).windows();
        assert_eq!(windows.len(), 2);
        assert!((25..=26).contains(&seconds(&windows)[0].1), "{windows:?}");
        assert!(windows.iter().all(|w| w.len() <= 30 * RATE));
        assert!(windows[0].end <= windows[1].start);
    }

    #[test]
    fn singing_without_a_breath_still_advances() {
        let windows = voice(95, &[(0, 95)]).windows();
        assert!((4..=6).contains(&windows.len()), "{windows:?}");
        assert!(windows.windows(2).all(|pair| pair[0].end == pair[1].start));
        assert_eq!(windows.last().unwrap().end, 95 * RATE);
    }
}
