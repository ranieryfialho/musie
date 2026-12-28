//! Equalizador, compressor, eco e reverb de uma faixa.
//!
//! Todo ajuste desliza até o valor novo, então ligar, desligar e mexer nos controles
//! não causa estalos. Um efeito desligado não altera nenhuma amostra.

use std::f32::consts::{FRAC_1_SQRT_2, TAU};

use musie_domain::{ECHO_RANGE, Effects, SAMPLE_RATE};

type Frame = [f32; 2];

const RATE: f32 = SAMPLE_RATE as f32;
/// Amostras entre dois recálculos dos ajustes.
const STEP: usize = 32;

pub struct Chain {
    equalizer: Equalizer,
    compressor: Compressor,
    echo: Echo,
    reverb: Reverb,
}

impl Chain {
    pub fn new() -> Self {
        Self {
            equalizer: Equalizer::new(),
            compressor: Compressor::new(),
            echo: Echo::new(),
            reverb: Reverb::new(),
        }
    }

    pub fn set(&mut self, effects: &Effects) {
        let effects = effects.sanitized();
        let equalizer = effects.equalizer;
        let gains = [equalizer.low, equalizer.mid, equalizer.high];
        for (band, gain) in self.equalizer.bands.iter_mut().zip(gains) {
            band.gain.target = if equalizer.on { gain } else { 0.0 };
        }
        let amount = |on: bool, amount: f32| if on { amount } else { 0.0 };
        self.compressor.amount.target = amount(effects.compressor.on, effects.compressor.amount);
        self.echo.amount.target = amount(effects.echo.on, effects.echo.amount);
        self.echo.time.target = effects.echo.time;
        self.reverb.amount.target = amount(effects.reverb.on, effects.reverb.amount);
    }

    /// Esquece o que já tocou e assume os ajustes de imediato, como ao saltar na música.
    pub fn reset(&mut self) {
        for band in &mut self.equalizer.bands {
            band.gain.jump();
            band.clear();
        }
        self.compressor.amount.jump();
        self.compressor.clear();
        self.echo.amount.jump();
        self.echo.time.jump();
        self.echo.clear();
        self.reverb.amount.jump();
        self.reverb.clear();
    }

    pub fn process(&mut self, audio: &mut [Frame]) {
        for block in audio.chunks_mut(STEP) {
            self.equalizer.process(block);
            self.compressor.process(block);
            self.echo.process(block);
            self.reverb.process(block);
        }
    }
}

/// Valor que desliza até o alvo em cerca de 50 ms.
#[derive(Clone, Copy)]
struct Smooth {
    value: f32,
    target: f32,
}

impl Smooth {
    const fn new(value: f32) -> Self {
        Self {
            value,
            target: value,
        }
    }

    const fn jump(&mut self) {
        self.value = self.target;
    }

    /// Avança um bloco e devolve o valor no começo e no fim dele.
    fn advance(&mut self) -> (f32, f32) {
        let from = self.value;
        self.value += (self.target - self.value) * 0.05;
        if (self.target - self.value).abs() < 1e-4 {
            self.value = self.target;
        }
        (from, self.value)
    }

    const fn off(&self) -> bool {
        self.value == 0.0 && self.target == 0.0
    }
}

#[derive(Clone, Copy)]
enum Shape {
    LowShelf,
    Peak,
    HighShelf,
}

struct Equalizer {
    bands: [Band; 3],
}

impl Equalizer {
    fn new() -> Self {
        Self {
            bands: [
                Band::new(Shape::LowShelf, 180.0),
                Band::new(Shape::Peak, 1_000.0),
                Band::new(Shape::HighShelf, 4_500.0),
            ],
        }
    }

    fn process(&mut self, audio: &mut [Frame]) {
        for band in &mut self.bands {
            band.process(audio);
        }
    }
}

/// Filtro de segunda ordem, com as fórmulas de Robert Bristow-Johnson.
struct Band {
    shape: Shape,
    frequency: f32,
    gain: Smooth,
    state: [Frame; 2],
}

impl Band {
    const fn new(shape: Shape, frequency: f32) -> Self {
        Self {
            shape,
            frequency,
            gain: Smooth::new(0.0),
            state: [[0.0; 2]; 2],
        }
    }

    const fn clear(&mut self) {
        self.state = [[0.0; 2]; 2];
    }

    /// Coeficientes `[b0, b1, b2, a1, a2]`.
    fn coefficients(&self, decibels: f32) -> [f32; 5] {
        let a = 10f32.powf(decibels / 40.0);
        let (sin, cos) = (TAU * self.frequency / RATE).sin_cos();
        let alpha = sin / (2.0 * FRAC_1_SQRT_2);
        let root = 2.0 * a.sqrt() * alpha;
        // As duas prateleiras são espelhadas: muda só o sinal do cosseno.
        let shelf = |sign: f32| {
            let cos = cos * sign;
            [
                a * ((a + 1.0) - (a - 1.0) * cos + root),
                sign * 2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                a * ((a + 1.0) - (a - 1.0) * cos - root),
                (a + 1.0) + (a - 1.0) * cos + root,
                sign * -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                (a + 1.0) + (a - 1.0) * cos - root,
            ]
        };
        let [b0, b1, b2, a0, a1, a2] = match self.shape {
            Shape::LowShelf => shelf(1.0),
            Shape::HighShelf => shelf(-1.0),
            Shape::Peak => [
                1.0 + alpha * a,
                -2.0 * cos,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos,
                1.0 - alpha / a,
            ],
        };
        [b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0]
    }

    fn process(&mut self, audio: &mut [Frame]) {
        if self.gain.off() {
            self.clear();
            return;
        }
        let (_, gain) = self.gain.advance();
        let [b0, b1, b2, a1, a2] = self.coefficients(gain);
        for frame in audio {
            for (c, sample) in frame.iter_mut().enumerate() {
                let input = *sample;
                let output = b0 * input + self.state[0][c];
                self.state[0][c] = b1 * input - a1 * output + self.state[1][c];
                self.state[1][c] = quiet(b2 * input - a2 * output);
                *sample = output;
            }
        }
    }
}

/// Aproxima os trechos fracos dos fortes. Os dois canais recebem o mesmo ganho.
struct Compressor {
    amount: Smooth,
    /// Volume recente, em decibéis.
    level: f32,
}

impl Compressor {
    const SILENCE: f32 = -90.0;

    const fn new() -> Self {
        Self {
            amount: Smooth::new(0.0),
            level: Self::SILENCE,
        }
    }

    const fn clear(&mut self) {
        self.level = Self::SILENCE;
    }

    fn process(&mut self, audio: &mut [Frame]) {
        if self.amount.off() {
            self.clear();
            return;
        }
        let (_, amount) = self.amount.advance();
        let threshold = -12.0 - 20.0 * amount;
        let slope = 1.0 - 1.0 / (1.0 + 5.0 * amount);
        // Devolve metade do que um som no volume máximo perderia.
        let makeup = -threshold * slope * 0.5;
        let attack = 1.0 - (-1.0 / (0.005 * RATE)).exp();
        let release = 1.0 - (-1.0 / (0.12 * RATE)).exp();
        for frame in audio {
            let peak = frame[0].abs().max(frame[1].abs());
            let now = (20.0 * peak.max(1e-5).log10()).max(Self::SILENCE);
            let speed = if now > self.level { attack } else { release };
            self.level += (now - self.level) * speed;
            let gain = makeup - (self.level - threshold).max(0.0) * slope;
            let gain = 10f32.powf(gain / 20.0);
            frame[0] *= gain;
            frame[1] *= gain;
        }
    }
}

/// Repetições que vão sumindo.
struct Echo {
    amount: Smooth,
    time: Smooth,
    memory: Vec<Frame>,
    next: usize,
    used: bool,
}

impl Echo {
    fn new() -> Self {
        Self {
            amount: Smooth::new(0.0),
            time: Smooth::new(ECHO_RANGE.0),
            memory: vec![[0.0; 2]; (ECHO_RANGE.1 * RATE) as usize + 4],
            next: 0,
            used: false,
        }
    }

    fn clear(&mut self) {
        if self.used {
            self.memory.fill([0.0; 2]);
            self.used = false;
        }
    }

    fn process(&mut self, audio: &mut [Frame]) {
        if self.amount.off() {
            self.time.jump();
            self.clear();
            return;
        }
        self.used = true;
        let (from, to) = self.amount.advance();
        let (time, next_time) = self.time.advance();
        let (size, count) = (self.memory.len(), audio.len() as f32);
        for (i, frame) in audio.iter_mut().enumerate() {
            let t = i as f32 / count;
            let amount = from + (to - from) * t;
            let delay = (time + (next_time - time) * t) * RATE;
            let (whole, fraction) = (delay as usize, delay.fract());
            let newer = self.memory[(self.next + size - whole) % size];
            let older = self.memory[(self.next + size - whole - 1) % size];
            for c in 0..2 {
                let echo = newer[c] + (older[c] - newer[c]) * fraction;
                self.memory[self.next][c] = quiet(frame[c] + echo * (0.2 + 0.4 * amount));
                frame[c] += echo * amount * 0.7;
            }
            self.next = (self.next + 1) % size;
        }
    }
}

/// Reverberação de Schroeder: ecos densos em paralelo, depois difundidos em série.
struct Reverb {
    amount: Smooth,
    combs: [[Comb; 8]; 2],
    diffusers: [[Diffuser; 4]; 2],
    used: bool,
}

impl Reverb {
    /// Tamanhos sem divisor comum, para os ecos não coincidirem.
    const COMBS: [usize; 8] = [1_116, 1_188, 1_277, 1_356, 1_422, 1_491, 1_557, 1_617];
    const DIFFUSERS: [usize; 4] = [556, 441, 341, 225];
    /// Diferença entre os dois lados, que abre o som.
    const SPREAD: usize = 23;

    fn new() -> Self {
        let side = |side: usize| side * Self::SPREAD;
        Self {
            amount: Smooth::new(0.0),
            combs: [0, 1].map(|s| Self::COMBS.map(|size| Comb::new(size + side(s)))),
            diffusers: [0, 1].map(|s| Self::DIFFUSERS.map(|size| Diffuser::new(size + side(s)))),
            used: false,
        }
    }

    fn clear(&mut self) {
        if !self.used {
            return;
        }
        for comb in self.combs.as_flattened_mut() {
            comb.memory.fill(0.0);
            comb.dark = 0.0;
        }
        for diffuser in self.diffusers.as_flattened_mut() {
            diffuser.memory.fill(0.0);
        }
        self.used = false;
    }

    fn process(&mut self, audio: &mut [Frame]) {
        if self.amount.off() {
            self.clear();
            return;
        }
        self.used = true;
        let (from, to) = self.amount.advance();
        // Mais intensidade também aumenta a sala.
        let feedback = 0.78 + 0.16 * to;
        let count = audio.len() as f32;
        for (i, frame) in audio.iter_mut().enumerate() {
            let amount = from + (to - from) * (i as f32 / count);
            let input = (frame[0] + frame[1]) * 0.03;
            for (c, sample) in frame.iter_mut().enumerate() {
                let mut wet: f32 = self.combs[c]
                    .iter_mut()
                    .map(|comb| comb.process(input, feedback))
                    .sum();
                for diffuser in &mut self.diffusers[c] {
                    wet = diffuser.process(wet);
                }
                *sample = *sample * (1.0 - 0.3 * amount) + wet * amount * 1.6;
            }
        }
    }
}

struct Comb {
    memory: Vec<f32>,
    next: usize,
    /// Os agudos somem antes, como em uma sala de verdade.
    dark: f32,
}

impl Comb {
    fn new(size: usize) -> Self {
        Self {
            memory: vec![0.0; size],
            next: 0,
            dark: 0.0,
        }
    }

    fn process(&mut self, input: f32, feedback: f32) -> f32 {
        let output = self.memory[self.next];
        self.dark = quiet(output * 0.75 + self.dark * 0.25);
        self.memory[self.next] = input + self.dark * feedback;
        self.next = (self.next + 1) % self.memory.len();
        output
    }
}

struct Diffuser {
    memory: Vec<f32>,
    next: usize,
}

impl Diffuser {
    fn new(size: usize) -> Self {
        Self {
            memory: vec![0.0; size],
            next: 0,
        }
    }

    fn process(&mut self, input: f32) -> f32 {
        let stored = self.memory[self.next];
        self.memory[self.next] = quiet(input + stored * 0.5);
        self.next = (self.next + 1) % self.memory.len();
        stored - input
    }
}

/// Valores minúsculos deixam o processador muito mais lento, então viram zero.
fn quiet(value: f32) -> f32 {
    if value.abs() < 1e-15 { 0.0 } else { value }
}

#[cfg(test)]
mod tests {
    use musie_domain::{Amount, Echo, Equalizer};

    use super::*;
    use crate::testing::{rms, tone};

    fn frames(samples: Vec<f32>) -> Vec<Frame> {
        samples.into_iter().map(|v| [v, v]).collect()
    }

    fn apply(effects: Effects, audio: &[Frame]) -> Vec<Frame> {
        let mut chain = Chain::new();
        chain.set(&effects);
        chain.reset();
        let mut audio = audio.to_vec();
        chain.process(&mut audio);
        audio
    }

    fn level(audio: &[Frame]) -> f32 {
        20.0 * rms(audio.as_flattened()).log10()
    }

    /// Todos ligados e no máximo.
    fn everything() -> Effects {
        let full = Amount {
            on: true,
            amount: 1.0,
        };
        Effects {
            equalizer: Equalizer {
                on: true,
                low: 12.0,
                mid: 12.0,
                high: 12.0,
            },
            compressor: full,
            echo: Echo {
                on: true,
                amount: 1.0,
                time: 0.1,
            },
            reverb: full,
        }
    }

    #[test]
    fn turned_off_changes_nothing() {
        let mut effects = everything();
        effects.equalizer.on = false;
        effects.compressor.on = false;
        effects.echo.on = false;
        effects.reverb.on = false;
        let audio = frames(tone(440.0, 0.5));
        assert_eq!(apply(effects, &audio), audio);
    }

    #[test]
    fn each_band_moves_only_its_range() {
        for (band, touched, others) in [
            (0, 40.0, [1_500.0, 10_000.0]),
            (1, 1_000.0, [30.0, 15_000.0]),
            (2, 15_000.0, [100.0, 700.0]),
        ] {
            let mut gains = [0.0; 3];
            gains[band] = -12.0;
            let effects = Effects {
                equalizer: Equalizer {
                    on: true,
                    low: gains[0],
                    mid: gains[1],
                    high: gains[2],
                },
                ..Effects::default()
            };
            let change = |frequency: f64| {
                let audio = frames(tone(frequency, 0.5));
                level(&apply(effects, &audio)[8_000..]) - level(&audio[8_000..])
            };
            let moved = change(touched);
            assert!((-12.5..-11.0).contains(&moved), "banda {band}: {moved} dB");
            for other in others {
                assert!(
                    change(other).abs() < 1.0,
                    "banda {band} mexeu em {other} Hz"
                );
            }
        }
    }

    #[test]
    fn compressor_brings_loud_and_soft_closer() {
        let loud = frames(tone(440.0, 1.0));
        let soft: Vec<_> = loud.iter().map(|f| f.map(|v| v * 0.05)).collect();
        let effects = Effects {
            compressor: Amount {
                on: true,
                amount: 0.8,
            },
            ..Effects::default()
        };
        let distance = |a: &[Frame], b: &[Frame]| level(&a[20_000..]) - level(&b[20_000..]);
        let before = distance(&loud, &soft);
        let after = distance(&apply(effects, &loud), &apply(effects, &soft));
        assert!(after < before - 10.0, "de {before} para {after} dB");
    }

    #[test]
    fn echo_repeats_after_the_chosen_time() {
        let mut audio = vec![[0.0; 2]; 44_100];
        audio[0] = [1.0; 2];
        let effects = Effects {
            echo: Echo {
                on: true,
                amount: 0.5,
                time: 0.25,
            },
            ..Effects::default()
        };
        let output = apply(effects, &audio);
        let heard: Vec<_> = (1..output.len()).filter(|i| output[*i][0] > 0.1).collect();
        assert_eq!(heard, [11_025, 22_050]);
    }

    #[test]
    fn reverb_leaves_a_tail_that_fades() {
        let mut audio = frames(tone(440.0, 4.0));
        audio[22_050..].fill([0.0; 2]);
        let effects = Effects {
            reverb: Amount {
                on: true,
                amount: 0.6,
            },
            ..Effects::default()
        };
        let output = apply(effects, &audio);
        let (early, late) = (level(&output[24_000..34_000]), level(&output[160_000..]));
        assert!(early > -45.0, "{early}");
        assert!(late < early - 25.0, "{early} {late}");
        assert_ne!(output[30_000][0], output[30_000][1]);
    }

    #[test]
    fn switching_everything_makes_no_jump_and_stays_bounded() {
        let audio = frames(tone(110.0, 4.0));
        let mut chain = Chain::new();
        let mut output = audio.clone();
        for (i, block) in output.chunks_mut(441 * 50).enumerate() {
            let effects = if i % 2 == 1 {
                everything()
            } else {
                Effects::default()
            };
            chain.set(&effects);
            chain.process(block);
        }
        let jump = output
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]).abs())
            .fold(0.0, f32::max);
        let peak = output.iter().map(|f| f[0].abs()).fold(0.0, f32::max);
        assert!(peak < 6.0, "pico {peak}");
        assert!(jump < 0.15, "salto {jump}");
    }
}
