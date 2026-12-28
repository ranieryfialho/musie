use std::path::PathBuf;

use anyhow::{Result, ensure};
use musie_domain::{Beat, Mix, SAMPLE_RATE, Stem};
use signalsmith_stretch::Stretch;

use crate::effects::Chain;
use crate::limiter::{DELAY, Limiter};
use crate::metronome::Metronome;
use crate::source::Source;

/// Emenda da repetição A–B, cerca de 6 ms.
const CROSSFADE: i64 = 256;
/// Acima disso o tom não é deslocado linearmente, o que preserva os agudos.
const TONALITY_LIMIT: f32 = 8_000.0 / SAMPLE_RATE as f32;

struct Voice {
    source: Source,
    stretch: Stretch,
    effects: Chain,
    gains: [f32; 2],
    input: Vec<[f32; 2]>,
    output: Vec<[f32; 2]>,
}

/// Transforma as faixas do disco na mixagem final. Não conhece placa de som nem
/// threads, então o player e a exportação usam exatamente o mesmo caminho.
pub struct Renderer {
    voices: Vec<Voice>,
    metronome: Metronome,
    metronome_gains: [f32; 2],
    clicks: Vec<f32>,
    limiter: Limiter,
    mix: Mix,
    master: f32,
    frames: i64,
    /// Próximo quadro a ler das faixas.
    head: i64,
    fraction: f64,
    region: Option<(i64, i64)>,
    input_latency: usize,
    output_latency: usize,
}

impl Renderer {
    pub fn open(stems: &[(Stem, PathBuf)], mix: Mix) -> Result<Self> {
        ensure!(!stems.is_empty(), "a música não tem faixas");
        let voices = stems
            .iter()
            .map(|(stem, path)| {
                Ok(Voice {
                    source: Source::open(*stem, path)?,
                    stretch: Stretch::preset_default(2, SAMPLE_RATE),
                    effects: Chain::new(),
                    gains: [0.0; 2],
                    input: Vec::new(),
                    output: Vec::new(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let frames = voices
            .iter()
            .map(|voice| voice.source.frames)
            .max()
            .unwrap_or(0) as i64;
        let mut renderer = Self {
            input_latency: voices[0].stretch.input_latency(),
            output_latency: voices[0].stretch.output_latency(),
            voices,
            metronome: Metronome::new(),
            metronome_gains: [0.0; 2],
            clicks: Vec::new(),
            limiter: Limiter::new(),
            mix: Mix::default(),
            master: 1.0,
            frames,
            head: 0,
            fraction: 0.0,
            region: None,
        };
        renderer.apply(mix);
        renderer.seek(0.0)?;
        Ok(renderer)
    }

    /// Batidas que o metrônomo segue.
    pub fn set_beats(&mut self, beats: Vec<Beat>) {
        self.metronome.set_beats(beats);
    }

    pub fn duration(&self) -> f64 {
        self.frames as f64 / f64::from(SAMPLE_RATE)
    }

    pub fn speed(&self) -> f64 {
        self.mix.speed
    }

    /// Trecho em repetição já ajustado aos limites da música, em segundos.
    pub fn region_seconds(&self) -> Option<(f64, f64)> {
        let seconds = |frames: i64| frames as f64 / f64::from(SAMPLE_RATE);
        self.region
            .map(|(start, end)| (seconds(start), seconds(end)))
    }

    fn stretching(&self) -> bool {
        (self.mix.speed - 1.0).abs() > 1e-6 || self.mix.semitones.abs() > 1e-4
    }

    /// Aplica os ajustes. Devolve `true` se o áudio saltou (repetição alterada ou
    /// entrada e saída do modo sem alteração) e o que já foi gerado deve ser descartado.
    pub fn set_mix(&mut self, mix: Mix) -> Result<bool> {
        let position = self.position();
        let before = (self.stretching(), self.region);
        self.apply(mix);
        if before == (self.stretching(), self.region) {
            return Ok(false);
        }
        self.seek(position)?;
        Ok(true)
    }

    fn apply(&mut self, mix: Mix) {
        self.mix = mix.sanitized();
        self.metronome.set_rate(self.mix.metronome.rate);
        self.region = self.mix.region.and_then(|region| {
            let start = to_frames(region.start).clamp(0, self.frames);
            let end = to_frames(region.end).clamp(0, self.frames);
            (end - start >= CROSSFADE * 2).then_some((start, end))
        });
        for voice in &mut self.voices {
            voice.effects.set(&self.mix.effects(voice.source.stem));
            let semitones = if voice.source.stem == Stem::Drums {
                0.0
            } else {
                self.mix.semitones
            };
            voice
                .stretch
                .set_transpose_factor_semitones(semitones, Some(TONALITY_LIMIT));
        }
    }

    /// Reposiciona em segundos. A próxima amostra gerada é exatamente a desse instante.
    pub fn seek(&mut self, position: f64) -> Result<()> {
        let mut start = to_frames(position).clamp(0, self.frames);
        if let Some((from, to)) = self.region
            && !(from..to).contains(&start)
        {
            start = from;
        }
        self.fraction = 0.0;
        self.head = start;
        self.limiter = Limiter::new();
        self.master = self.mix.master;
        for voice in &mut self.voices {
            voice.gains = self.mix.channel_gains(voice.source.stem);
            voice.effects.reset();
        }
        self.metronome_gains = self.mix.metronome_gains();
        if self.stretching() {
            // Histórico anterior ao ponto, depois a antecipação que o algoritmo exige.
            let history = (self.input_latency * 2) as i64;
            let ahead = self.input_latency;
            for voice in &mut self.voices {
                voice.input.resize(history as usize + ahead, [0.0; 2]);
                let (before, after) = voice.input.split_at_mut(history as usize);
                voice.source.read(start - history, before)?;
                read_looped(&mut voice.source, start, self.region, after)?;
                voice.stretch.reset();
                voice
                    .stretch
                    .seek(voice.input.as_flattened(), self.mix.speed);
            }
            self.head = advance(start, ahead, self.region);
            let mut discarded = vec![0.0; self.output_latency * 2];
            self.produce(&mut discarded)?;
        }
        // Um clique anterior ao ponto não pode invadir o começo.
        self.metronome.silence();
        let mut discarded = [0.0; DELAY * 2];
        self.produce(&mut discarded)?;
        self.limiter.process(&mut discarded);
        Ok(())
    }

    /// Posição na música, em segundos, da próxima amostra gerada.
    pub fn position(&self) -> f64 {
        // O limitador ainda guarda as últimas amostras.
        self.frame(DELAY as f64 * self.mix.speed) / f64::from(SAMPLE_RATE)
    }

    /// Quadro da música que sai agora do ajuste de tempo, com mais `lag` de atraso.
    fn frame(&self, mut lag: f64) -> f64 {
        if self.stretching() {
            lag += self.input_latency as f64 + self.output_latency as f64 * self.mix.speed;
        }
        let mut position = self.head as f64 + self.fraction - lag;
        if let Some((start, end)) = self.region {
            let length = (end - start) as f64;
            // Tolera o arredondamento exatamente no início do trecho.
            while position < start as f64 - 1.0 {
                position += length;
            }
            position = position.max(start as f64);
        }
        position.clamp(0.0, self.frames as f64)
    }

    pub fn finished(&self) -> bool {
        self.region.is_none() && self.position() >= self.duration()
    }

    /// Gera áudio estéreo intercalado a 44,1 kHz.
    pub fn render(&mut self, output: &mut [f32]) -> Result<()> {
        self.produce(output)?;
        self.limiter.process(output);
        Ok(())
    }

    fn produce(&mut self, output: &mut [f32]) -> Result<()> {
        let count = output.len() / 2;
        output.fill(0.0);
        if count == 0 {
            return Ok(());
        }
        self.clicks.resize(count, 0.0);
        self.metronome.render(
            self.frame(0.0),
            self.mix.speed,
            self.region,
            &mut self.clicks,
        );

        let stretching = self.stretching();
        let exact = count as f64 * self.mix.speed + self.fraction;
        let needed = if stretching {
            exact.floor() as usize
        } else {
            count
        };
        self.fraction = if stretching {
            exact - needed as f64
        } else {
            0.0
        };
        let master_step = (self.mix.master - self.master) / count as f32;

        for voice in &mut self.voices {
            voice.input.resize(needed, [0.0; 2]);
            read_looped(&mut voice.source, self.head, self.region, &mut voice.input)?;
            let audio = if stretching {
                voice.output.resize(count, [0.0; 2]);
                voice
                    .stretch
                    .process(voice.input.as_flattened(), voice.output.as_flattened_mut());
                &mut voice.output
            } else {
                &mut voice.input
            };
            // Efeitos e volume entram depois do ajuste de tempo, para responder na hora.
            voice.effects.process(audio);
            let target = self.mix.channel_gains(voice.source.stem);
            let step = [0, 1].map(|c| (target[c] - voice.gains[c]) / count as f32);
            for (i, (frame, sum)) in audio.iter().zip(output.as_chunks_mut::<2>().0).enumerate() {
                let master = self.master + master_step * i as f32;
                for c in 0..2 {
                    sum[c] += frame[c] * (voice.gains[c] + step[c] * i as f32) * master;
                }
            }
            voice.gains = target;
        }

        let target = self.mix.metronome_gains();
        let step = [0, 1].map(|c| (target[c] - self.metronome_gains[c]) / count as f32);
        for (i, (click, sum)) in self
            .clicks
            .iter()
            .zip(output.as_chunks_mut::<2>().0)
            .enumerate()
        {
            let master = self.master + master_step * i as f32;
            for c in 0..2 {
                sum[c] += click * (self.metronome_gains[c] + step[c] * i as f32) * master;
            }
        }
        self.metronome_gains = target;
        self.master = self.mix.master;
        self.head = advance(self.head, needed, self.region);
        Ok(())
    }
}

fn to_frames(seconds: f64) -> i64 {
    (seconds * f64::from(SAMPLE_RATE)).round() as i64
}

fn advance(head: i64, count: usize, region: Option<(i64, i64)>) -> i64 {
    let next = head + count as i64;
    match region {
        Some((start, end)) if next >= end => start + (next - start) % (end - start),
        _ => next,
    }
}

/// Lê a partir de `head` voltando ao início da repetição, com emenda suave.
fn read_looped(
    source: &mut Source,
    mut head: i64,
    region: Option<(i64, i64)>,
    output: &mut [[f32; 2]],
) -> Result<()> {
    let Some((start, end)) = region else {
        return source.read(head, output);
    };
    let mut done = 0;
    while done < output.len() {
        let fading = head >= end - CROSSFADE;
        let limit = if fading { end } else { end - CROSSFADE };
        let count = (output.len() - done).min((limit - head) as usize);
        let part = &mut output[done..done + count];
        source.read(head, part)?;
        if fading {
            let mut entering = [[0.0; 2]; CROSSFADE as usize];
            source.read(head - (end - start), &mut entering[..count])?;
            for (i, (frame, next)) in part.iter_mut().zip(&entering).enumerate() {
                let t = (head + i as i64 - (end - CROSSFADE)) as f32 / CROSSFADE as f32;
                for c in 0..2 {
                    frame[c] += (next[c] - frame[c]) * t;
                }
            }
        }
        done += count;
        head = advance(head, count, region);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use musie_domain::LoopRegion;

    use super::*;
    use crate::testing::{Fixture, clicks, frequency, peak_time, rms, tone};

    fn render(renderer: &mut Renderer, seconds: f64) -> Vec<f32> {
        let mut output = vec![0.0; (seconds * f64::from(SAMPLE_RATE)) as usize * 2];
        for block in output.chunks_mut(1024) {
            renderer.render(block).unwrap();
        }
        output
    }

    #[test]
    fn neutral_mix_is_the_exact_sum_from_any_point() {
        let (a, b) = (tone(220.0, 3.0), tone(330.0, 3.0));
        let fixture = Fixture::new(vec![(Stem::Vocals, a.clone()), (Stem::Drums, b.clone())]);
        let mut renderer = Renderer::open(&fixture.stems, Mix::default()).unwrap();
        renderer.seek(1.0).unwrap();
        assert!((renderer.position() - 1.0).abs() < 1e-9);
        let output = render(&mut renderer, 0.5);
        for i in 0..20_000 {
            let expected = a[44_100 + i] + b[44_100 + i];
            assert!((output[i * 2] - expected).abs() < 3e-4, "amostra {i}");
        }
    }

    #[test]
    fn speed_keeps_events_aligned_with_the_position() {
        let fixture = Fixture::new(vec![(Stem::Vocals, clicks(8.0, &[3.0]))]);
        for speed in [0.5, 0.8, 1.25, 1.5] {
            let mix = Mix {
                speed,
                ..Mix::default()
            };
            let mut renderer = Renderer::open(&fixture.stems, mix).unwrap();
            renderer.seek(2.0).unwrap();
            assert!(
                (renderer.position() - 2.0).abs() < 0.001,
                "posição {}",
                renderer.position()
            );
            let heard = peak_time(&render(&mut renderer, 2.5)) * speed + 2.0;
            assert!(
                (heard - 3.0).abs() < 0.02,
                "velocidade {speed}: estalo em {heard}"
            );
        }
    }

    #[test]
    fn pitch_moves_the_tone_but_not_the_drums() {
        for (stem, expected) in [(Stem::Vocals, 880.0), (Stem::Drums, 440.0)] {
            let fixture = Fixture::new(vec![(stem, tone(440.0, 4.0))]);
            let mix = Mix {
                semitones: 12.0,
                ..Mix::default()
            };
            let mut renderer = Renderer::open(&fixture.stems, mix).unwrap();
            renderer.seek(1.0).unwrap();
            let measured = frequency(&render(&mut renderer, 2.0));
            assert!((measured - expected).abs() < 5.0, "{stem:?}: {measured} Hz");
        }
    }

    #[test]
    fn speed_does_not_change_the_pitch() {
        let fixture = Fixture::new(vec![(Stem::Other, tone(440.0, 6.0))]);
        let mix = Mix {
            speed: 0.7,
            ..Mix::default()
        };
        let mut renderer = Renderer::open(&fixture.stems, mix).unwrap();
        renderer.seek(1.0).unwrap();
        let measured = frequency(&render(&mut renderer, 2.0));
        assert!((measured - 440.0).abs() < 3.0, "{measured} Hz");
    }

    #[test]
    fn mute_takes_effect_in_the_next_block_even_when_stretching() {
        let fixture = Fixture::new(vec![(Stem::Vocals, tone(440.0, 4.0))]);
        let mut mix = Mix {
            speed: 0.8,
            ..Mix::default()
        };
        let mut renderer = Renderer::open(&fixture.stems, mix.clone()).unwrap();
        assert!(rms(&render(&mut renderer, 1.0)) > 0.1);
        mix.tracks[0].muted = true;
        assert!(!renderer.set_mix(mix).unwrap());
        let output = render(&mut renderer, 0.2);
        assert!(rms(&output[2048..]) < 1e-6);
    }

    #[test]
    fn effects_belong_to_their_track_and_answer_at_once() {
        let fixture = Fixture::new(vec![
            (Stem::Vocals, tone(8_000.0, 4.0)),
            (Stem::Bass, vec![0.0; 44_100 * 4]),
        ]);
        for speed in [1.0, 0.8] {
            let mut mix = Mix {
                speed,
                ..Mix::default()
            };
            let mut renderer = Renderer::open(&fixture.stems, mix.clone()).unwrap();
            let before = rms(&render(&mut renderer, 0.5));
            let cut = |mix: &mut Mix, stem: Stem| {
                let track = mix.tracks.iter_mut().find(|track| track.stem == stem);
                let equalizer = &mut track.unwrap().effects.equalizer;
                equalizer.on = true;
                equalizer.high = -12.0;
            };
            cut(&mut mix, Stem::Bass);
            assert!(!renderer.set_mix(mix.clone()).unwrap());
            let other = rms(&render(&mut renderer, 0.5));
            assert!((other / before - 1.0).abs() < 0.05, "{other} {before}");
            cut(&mut mix, Stem::Vocals);
            renderer.set_mix(mix).unwrap();
            render(&mut renderer, 0.1);
            let after = rms(&render(&mut renderer, 0.5));
            assert!(after < before * 0.35, "{after} {before}");
        }
    }

    #[test]
    fn region_repeats_without_a_jump() {
        let fixture = Fixture::new(vec![(Stem::Vocals, tone(441.0, 5.0))]);
        for speed in [1.0, 0.8] {
            let region = Some(LoopRegion {
                start: 1.0,
                end: 2.0,
            });
            let mix = Mix {
                region,
                speed,
                ..Mix::default()
            };
            let mut renderer = Renderer::open(&fixture.stems, mix).unwrap();
            assert!((renderer.position() - 1.0).abs() < 0.01);
            let output = render(&mut renderer, 4.0);
            let position = renderer.position();
            assert!((1.0..2.01).contains(&position), "posição {position}");
            assert!(!renderer.finished());
            let jump = output
                .windows(3)
                .map(|w| (w[2] - w[0]).abs())
                .fold(0.0f32, f32::max);
            assert!(jump < 0.05, "salto de {jump}");
        }
    }

    #[test]
    fn metronome_clicks_on_the_beat_at_any_speed() {
        let fixture = Fixture::new(vec![(Stem::Vocals, vec![0.0; 44_100 * 8])]);
        let beats: Vec<_> = (0..8)
            .map(|i| Beat {
                time: f64::from(i),
                downbeat: i == 3,
                chord: None,
                offbeat: None,
            })
            .collect();
        for speed in [0.5, 0.8, 1.0, 1.25] {
            let mut mix = Mix {
                speed,
                semitones: 3.0,
                ..Mix::default()
            };
            if speed == 1.0 {
                mix.semitones = 0.0;
            }
            let mut renderer = Renderer::open(&fixture.stems, mix.clone()).unwrap();
            renderer.set_beats(beats.clone());
            renderer.seek(2.5).unwrap();
            assert_eq!(rms(&render(&mut renderer, 1.0)), 0.0, "começa mudo");
            mix.metronome.muted = false;
            renderer.set_mix(mix).unwrap();
            renderer.seek(2.5).unwrap();
            let output = render(&mut renderer, 1.0 / speed);
            let heard = peak_time(&output) * speed + 2.5;
            assert!((heard - 3.0).abs() < 0.003, "{speed}: clique em {heard}");
            // Saltar para uma batida deixa ouvir o clique inteiro.
            renderer.seek(5.0).unwrap();
            assert!(peak_time(&render(&mut renderer, 0.4)) < 0.003);
        }
    }

    #[test]
    fn finishes_at_the_end() {
        let fixture = Fixture::new(vec![(Stem::Bass, tone(100.0, 1.0))]);
        let mut renderer = Renderer::open(&fixture.stems, Mix::default()).unwrap();
        render(&mut renderer, 0.9);
        assert!(!renderer.finished());
        render(&mut renderer, 0.2);
        assert!(renderer.finished());
    }
}
