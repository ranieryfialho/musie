use std::collections::VecDeque;

/// Limitador com antecipação: abaixa o ganho antes do pico, sem distorcer.
/// Abaixo do teto, o sinal sai intacto (apenas atrasado em `DELAY`).
pub struct Limiter {
    delay: VecDeque<[f32; 2]>,
    /// Mínimos candidatos da janela: (índice, ganho), em ordem crescente de ganho.
    minima: VecDeque<(u64, f32)>,
    recent: VecDeque<f32>,
    sum: f64,
    held: f32,
    index: u64,
}

const CEILING: f32 = 0.98;
/// Cerca de 3 ms a 44,1 kHz.
pub const DELAY: usize = 128;
const RELEASE: f32 = 0.0002;

impl Limiter {
    pub fn new() -> Self {
        Self {
            delay: VecDeque::from(vec![[0.0; 2]; DELAY]),
            minima: VecDeque::with_capacity(DELAY + 2),
            recent: VecDeque::from(vec![1.0; DELAY]),
            sum: DELAY as f64,
            held: 1.0,
            index: 0,
        }
    }

    pub fn process(&mut self, samples: &mut [f32]) {
        for frame in samples.as_chunks_mut::<2>().0 {
            let peak = frame[0].abs().max(frame[1].abs());
            let needed = if peak > CEILING { CEILING / peak } else { 1.0 };
            while self.minima.back().is_some_and(|(_, gain)| *gain >= needed) {
                self.minima.pop_back();
            }
            self.minima.push_back((self.index, needed));
            while self
                .minima
                .front()
                .is_some_and(|(at, _)| at + DELAY as u64 <= self.index)
            {
                self.minima.pop_front();
            }
            self.index += 1;

            let minimum = self.minima.front().map_or(1.0, |(_, gain)| *gain);
            self.held = minimum.min(self.held + (1.0 - self.held) * RELEASE);
            if self.held > 0.9999 {
                self.held = minimum;
            }
            self.recent.push_back(self.held);
            self.sum += f64::from(self.held);
            if let Some(oldest) = self.recent.pop_front() {
                self.sum -= f64::from(oldest);
            }
            let gain = ((self.sum / DELAY as f64) as f32).min(1.0);
            // Elimina o resíduo de arredondamento quando não há nada a limitar.
            let gain = if gain > 0.999_99 { 1.0 } else { gain };

            self.delay.push_back(*frame);
            let delayed = self.delay.pop_front().unwrap_or_default();
            *frame = delayed.map(|value| value * gain);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_audio_is_only_delayed() {
        let input: Vec<f32> = (0..4000).map(|i| (i as f32 * 0.03).sin() * 0.9).collect();
        let mut output = input.clone();
        Limiter::new().process(&mut output);
        assert_eq!(&output[DELAY * 2..], &input[..input.len() - DELAY * 2]);
    }

    #[test]
    fn loud_audio_never_passes_the_ceiling() {
        let mut audio: Vec<f32> = (0..200_000)
            .map(|i| (i as f32 * 0.07).sin() * if i % 30_000 < 9_000 { 5.0 } else { 0.5 })
            .collect();
        Limiter::new().process(&mut audio);
        let peak = audio.iter().fold(0.0f32, |peak, v| peak.max(v.abs()));
        assert!(peak <= CEILING + 1e-3, "pico {peak}");
        assert!(peak > 0.9);
    }
}
