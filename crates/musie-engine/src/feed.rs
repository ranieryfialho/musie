use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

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

    /// Entrega cada quadro estéreo a `write`.
    pub fn fill(&mut self, frames: usize, mut write: impl FnMut(usize, [f32; 2])) {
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
    }

    fn interrupt(&mut self) {
        for c in 0..2 {
            self.tail[c] += self.last[c];
        }
        self.last = [0.0; 2];
        self.fade = 0.0;
    }
}
