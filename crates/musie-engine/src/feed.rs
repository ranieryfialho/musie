use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rtrb::Consumer;

/// Estado trocado com a thread de áudio, só por operações atômicas.
#[derive(Default)]
pub struct Link {
    pub playing: AtomicBool,
    /// Quadros já retirados da fila.
    pub read: AtomicU64,
    /// Quadros anteriores a este índice ficaram velhos após um salto.
    pub discard_until: AtomicU64,
    pub underruns: AtomicU64,
    /// Instante, em microssegundos, em que o quadro zero teria saído da placa.
    origin: AtomicI64,
    /// Quadros por segundo da placa; zero antes do primeiro bloco.
    rate: AtomicU32,
}

static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);

fn now() -> i64 {
    EPOCH.elapsed().as_micros() as i64
}

/// Maior atraso da placa que ainda parece verdadeiro.
const LONGEST_DELAY: Duration = Duration::from_millis(500);
/// Diferenças maiores que esta são um recomeço, e não oscilação do sistema.
const JITTER: i64 = 30_000;

impl Link {
    /// Quadro que sai agora da placa. O último lido ainda está a caminho do ouvido.
    pub fn audible(&self) -> u64 {
        self.audible_at(now())
    }

    fn audible_at(&self, now: i64) -> u64 {
        let read = self.read.load(Ordering::Acquire);
        let discard = self.discard_until.load(Ordering::Acquire);
        let rate = self.rate.load(Ordering::Acquire);
        if rate == 0 || !self.playing.load(Ordering::Acquire) {
            return read.max(discard);
        }
        let elapsed = (now - self.origin.load(Ordering::Acquire)).max(0) as f64 / 1e6;
        let oldest = read.saturating_sub(delay_frames(rate));
        ((elapsed * f64::from(rate)) as u64)
            .clamp(oldest, read)
            .max(discard)
    }

    /// Anota que o quadro `first` sai da placa `delay` depois de `now`.
    fn schedule(&self, first: u64, now: i64, delay: Duration, rate: u32) {
        let delay = delay.min(LONGEST_DELAY).as_micros() as i64;
        let measured = now + delay - (first as f64 / f64::from(rate) * 1e6) as i64;
        let previous = self.origin.load(Ordering::Relaxed);
        let known = self.rate.swap(rate, Ordering::AcqRel) == rate;
        let error = measured - previous;
        let origin = if known && error.abs() < JITTER {
            previous + error / 8
        } else {
            measured
        };
        self.origin.store(origin, Ordering::Release);
    }
}

/// Quadros que a placa pode ainda não ter tocado.
pub fn delay_frames(rate: u32) -> u64 {
    (LONGEST_DELAY.as_secs_f64() * f64::from(rate)) as u64
}

/// Lado da placa de som. Nunca bloqueia, aloca memória ou acessa o disco.
pub struct Feed {
    link: Arc<Link>,
    queue: Consumer<f32>,
    last: [f32; 2],
    tail: [f32; 2],
    fade: f32,
}

/// Rampa de cerca de 5 ms que evita estalos ao pausar, retomar e saltar.
const FADE_STEP: f32 = 1.0 / 220.0;
const TAIL_DECAY: f32 = 0.97;

impl Feed {
    pub fn new(link: Arc<Link>, queue: Consumer<f32>) -> Self {
        Self {
            link,
            queue,
            last: [0.0; 2],
            tail: [0.0; 2],
            fade: 0.0,
        }
    }

    /// Como `fill`, para um bloco que sai da placa depois de `delay`.
    pub fn play(
        &mut self,
        frames: usize,
        delay: Duration,
        rate: u32,
        write: impl FnMut(usize, [f32; 2]),
    ) {
        let now = now();
        let available = self.fill(frames, write);
        if available > 0 {
            let first = self.link.read.load(Ordering::Relaxed) - available as u64;
            self.link.schedule(first, now, delay, rate);
        }
    }

    /// Entrega cada quadro estéreo a `write` e diz quantos vieram da fila.
    pub fn fill(&mut self, frames: usize, mut write: impl FnMut(usize, [f32; 2])) -> usize {
        let mut read = self.link.read.load(Ordering::Relaxed);
        let discard = self.link.discard_until.load(Ordering::Acquire);
        if read < discard {
            let stale = ((discard - read) as usize * 2).min(self.queue.slots());
            if let Ok(chunk) = self.queue.read_chunk(stale) {
                chunk.commit_all();
                read += stale as u64 / 2;
            }
            self.interrupt();
        }

        let playing = self.link.playing.load(Ordering::Acquire);
        if !playing && self.fade > 0.0 {
            self.interrupt();
        }
        let available = if playing {
            (self.queue.slots() / 2).min(frames)
        } else {
            0
        };
        for index in 0..frames {
            let mut frame = [0.0; 2];
            if index < available {
                for value in &mut frame {
                    *value = self.queue.pop().unwrap_or(0.0) * self.fade;
                }
                self.fade = (self.fade + FADE_STEP).min(1.0);
                self.last = frame;
            } else if index == available && playing {
                self.link.underruns.fetch_add(1, Ordering::Relaxed);
                self.interrupt();
            }
            for c in 0..2 {
                frame[c] += self.tail[c];
                self.tail[c] *= TAIL_DECAY;
                if self.tail[c].abs() < 1e-6 {
                    self.tail[c] = 0.0;
                }
            }
            write(index, frame);
        }
        self.link
            .read
            .store(read + available as u64, Ordering::Release);
        available
    }

    fn interrupt(&mut self) {
        for c in 0..2 {
            self.tail[c] += self.last[c];
        }
        self.last = [0.0; 2];
        self.fade = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_discounts_the_delay_of_the_device() {
        let link = Link::default();
        link.playing.store(true, Ordering::Release);
        link.read.store(1024, Ordering::Release);
        assert_eq!(link.audible_at(0), 1024);
        // O bloco que começa no quadro zero só é ouvido 100 ms depois.
        link.schedule(0, 1_000_000, Duration::from_millis(100), 48_000);
        assert_eq!(link.audible_at(1_050_000), 0);
        assert_eq!(link.audible_at(1_110_000), 480);
        assert_eq!(link.audible_at(2_000_000), 1024);
        // Depois de um salto, espera o som novo.
        link.discard_until.store(5000, Ordering::Release);
        assert_eq!(link.audible_at(1_110_000), 5000);
        link.playing.store(false, Ordering::Release);
        assert_eq!(link.audible_at(1_110_000), 5000);
    }
}
