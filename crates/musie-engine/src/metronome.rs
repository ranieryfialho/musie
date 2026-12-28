use std::f32::consts::TAU;

use musie_domain::{Beat, Click, ClickRate, SAMPLE_RATE, clicks};

const LENGTH: usize = SAMPLE_RATE as usize / 20;

/// Gera os cliques já na velocidade final, então o timbre nunca muda.
pub struct Metronome {
    beats: Vec<Beat>,
    rate: ClickRate,
    /// Quadro da música e se é o primeiro tempo do compasso, em ordem.
    clicks: Vec<(f64, bool)>,
    /// Sons do primeiro tempo e dos demais.
    sounds: [Vec<f32>; 2],
    /// Cliques soando: qual som e quanto dele já tocou.
    active: Vec<(usize, usize)>,
}

impl Metronome {
    pub fn new() -> Self {
        Self {
            beats: Vec::new(),
            rate: ClickRate::default(),
            clicks: Vec::new(),
            sounds: [sound(1_760.0, 0.5), sound(1_175.0, 0.35)],
            active: Vec::new(),
        }
    }

    pub fn set_beats(&mut self, beats: Vec<Beat>) {
        self.beats = beats;
        self.update();
    }

    pub fn set_rate(&mut self, rate: ClickRate) {
        if self.rate != rate {
            self.rate = rate;
            self.update();
        }
    }

    fn update(&mut self) {
        self.clicks = clicks(&self.beats, self.rate)
            .iter()
            .map(|Click { time, strong }| ((time * f64::from(SAMPLE_RATE)).round(), *strong))
            .collect();
    }

    /// Interrompe os cliques que ainda soam.
    pub fn silence(&mut self) {
        self.active.clear();
    }

    /// Cliques de um bloco que começa em `position` e avança `speed` quadros da música
    /// por amostra. A saída é mono e substitui o conteúdo de `output`.
    pub fn render(
        &mut self,
        mut position: f64,
        speed: f64,
        region: Option<(i64, i64)>,
        output: &mut [f32],
    ) {
        output.fill(0.0);
        for active in &mut self.active {
            active.1 += mix(&self.sounds[active.0][active.1..], output);
        }
        let mut done = 0;
        while done < output.len() {
            let left = output.len() - done;
            // Na repetição, o bloco pode atravessar o fim do trecho mais de uma vez.
            let count = match region {
                Some((_, end)) => {
                    left.min(((end as f64 - position) / speed).ceil().max(1.0) as usize)
                }
                None => left,
            };
            // Meio quadro de tolerância: a posição acumula arredondamentos.
            let from = position - 0.5;
            let mut to = from + count as f64 * speed;
            if let Some((_, end)) = region {
                to = to.min(end as f64 - 0.5);
            }
            let first = self.clicks.partition_point(|(frame, _)| *frame < from);
            for (frame, strong) in self.clicks[first..]
                .iter()
                .take_while(|(frame, _)| *frame < to)
            {
                let offset = ((frame - position) / speed).round().max(0.0) as usize;
                let start = (done + offset).min(output.len());
                let sound = usize::from(!strong);
                let played = mix(&self.sounds[sound], &mut output[start..]);
                self.active.push((sound, played));
            }
            position += count as f64 * speed;
            if let Some((start, end)) = region
                && position >= end as f64
            {
                position -= (end - start) as f64;
            }
            done += count;
        }
        self.active.retain(|(_, played)| *played < LENGTH);
    }
}

fn mix(sound: &[f32], output: &mut [f32]) -> usize {
    let count = sound.len().min(output.len());
    for (value, sample) in output.iter_mut().zip(sound) {
        *value += sample;
    }
    count
}

/// Toque curto e seco, com um harmônico para se destacar da música.
fn sound(frequency: f32, level: f32) -> Vec<f32> {
    (0..LENGTH)
        .map(|i| {
            let seconds = i as f32 / SAMPLE_RATE as f32;
            let phase = seconds * frequency * TAU;
            let attack = (i as f32 / 30.0).min(1.0);
            let release = ((LENGTH - i) as f32 / 200.0).min(1.0);
            let tone = phase.sin() + 0.4 * (phase * 2.0).sin();
            tone * attack * release * (-seconds * 90.0).exp() * level
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metronome(times: &[f64]) -> Metronome {
        let mut metronome = Metronome::new();
        let beat = |time: &f64| Beat {
            time: *time,
            downbeat: false,
            chord: None,
            offbeat: None,
        };
        metronome.set_beats(times.iter().map(beat).collect());
        metronome
    }

    /// Amostras em que um clique começa.
    fn starts(output: &[f32]) -> Vec<usize> {
        let mut starts = Vec::new();
        let mut quiet = LENGTH;
        for (i, value) in output.iter().enumerate() {
            if *value == 0.0 {
                quiet += 1;
            } else {
                if quiet > 100 {
                    starts.push(i);
                }
                quiet = 0;
            }
        }
        starts
    }

    fn render(
        metronome: &mut Metronome,
        start: f64,
        speed: f64,
        region: Option<(i64, i64)>,
        samples: usize,
    ) -> Vec<f32> {
        let mut output = vec![0.0; samples];
        let mut position = start;
        for block in output.chunks_mut(512) {
            metronome.render(position, speed, region, block);
            position += block.len() as f64 * speed;
            if let Some((start, end)) = region {
                while position >= end as f64 {
                    position -= (end - start) as f64;
                }
            }
        }
        output
    }

    fn assert_starts(output: &[f32], expected: &[usize]) {
        let found = starts(output);
        assert_eq!(found.len(), expected.len(), "{found:?}");
        for (a, b) in found.iter().zip(expected) {
            assert!(a.abs_diff(*b) <= 2, "{found:?} em vez de {expected:?}");
        }
    }

    #[test]
    fn clicks_follow_the_speed() {
        let beats = [0.0, 0.5, 1.0];
        let output = render(&mut metronome(&beats), 0.0, 1.0, None, 66_000);
        assert_starts(&output, &[0, 22_050, 44_100]);
        let output = render(&mut metronome(&beats), 0.0, 0.5, None, 100_000);
        assert_starts(&output, &[0, 44_100, 88_200]);
    }

    #[test]
    fn region_repeats_its_clicks_without_the_one_at_the_end() {
        let mut metronome = metronome(&[0.0, 0.5, 1.0, 1.5]);
        let region = Some((22_050, 44_100));
        let output = render(&mut metronome, 22_050.0, 1.0, region, 60_000);
        assert_starts(&output, &[0, 22_050, 44_100]);
    }
}
