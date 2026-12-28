use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::Result;
use musie_domain::{Beat, Mix, SAMPLE_RATE, Stem};
use rtrb::{Producer, RingBuffer};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use serde::Serialize;

use crate::feed::{Feed, Link, delay_frames};
use crate::output::Device;
use crate::renderer::Renderer;

const BLOCK: usize = 512;
/// Áudio pronto à frente da placa. Curto o bastante para o mudo parecer imediato.
const AHEAD: Duration = Duration::from_millis(60);
const RETRY: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Default, Serialize)]
pub struct PlayerState {
    pub position: f64,
    pub duration: f64,
    pub playing: bool,
    pub underruns: u64,
    pub error: Option<String>,
}

enum Message {
    Open(Box<Renderer>),
    Close,
    Play,
    Pause,
    Seek(f64),
    SetMix(Mix),
    SetBeats(Vec<Beat>),
}

/// Relaciona os quadros enviados à placa com a posição na música.
struct Marker {
    frame: u64,
    position: f64,
    /// Segundos de música por quadro da placa.
    rate: f64,
}

#[derive(Default)]
struct Clock {
    markers: VecDeque<Marker>,
    duration: f64,
    region: Option<(f64, f64)>,
    error: Option<String>,
}

impl Clock {
    fn position(&self, frame: u64) -> f64 {
        let marker = self
            .markers
            .iter()
            .rev()
            .find(|marker| marker.frame <= frame);
        let Some(marker) = marker.or(self.markers.front()) else {
            return 0.0;
        };
        let mut position =
            marker.position + frame.saturating_sub(marker.frame) as f64 * marker.rate;
        if let Some((start, end)) = self.region
            && position >= end
            && marker.position < end
        {
            position = start + (position - end);
        }
        position.min(self.duration)
    }
}

/// Controle do player. Uma thread própria lê o disco e gera o áudio com
/// antecedência; a thread da placa de som só consome a fila.
pub struct Player {
    messages: Sender<Message>,
    link: Arc<Link>,
    clock: Arc<Mutex<Clock>>,
}

impl Player {
    pub fn spawn() -> Self {
        let (messages, receiver) = mpsc::channel();
        let link = Arc::new(Link::default());
        let clock = Arc::new(Mutex::new(Clock::default()));
        let engine = Engine::new(Arc::clone(&link), Arc::clone(&clock));
        std::thread::Builder::new()
            .name("musie-audio".into())
            .spawn(move || engine.run(&receiver))
            .expect("não foi possível criar a thread de áudio");
        Self {
            messages,
            link,
            clock,
        }
    }

    pub fn open(&self, stems: &[(Stem, PathBuf)], mix: Mix) -> Result<f64> {
        let renderer = Renderer::open(stems, mix)?;
        let duration = renderer.duration();
        self.send(Message::Open(Box::new(renderer)));
        Ok(duration)
    }

    pub fn close(&self) {
        self.send(Message::Close);
    }

    pub fn play(&self) {
        self.send(Message::Play);
    }

    pub fn pause(&self) {
        self.send(Message::Pause);
    }

    pub fn seek(&self, position: f64) {
        self.send(Message::Seek(position));
    }

    pub fn set_mix(&self, mix: Mix) {
        self.send(Message::SetMix(mix));
    }

    /// Batidas da música aberta, para o metrônomo.
    pub fn set_beats(&self, beats: Vec<Beat>) {
        self.send(Message::SetBeats(beats));
    }

    pub fn state(&self) -> PlayerState {
        let clock = lock(&self.clock);
        PlayerState {
            position: clock.position(self.link.audible()),
            duration: clock.duration,
            playing: self.link.playing.load(Ordering::Acquire),
            underruns: self.link.underruns.load(Ordering::Relaxed),
            error: clock.error.clone(),
        }
    }

    fn send(&self, message: Message) {
        let _ = self.messages.send(message);
    }
}

fn lock(clock: &Mutex<Clock>) -> MutexGuard<'_, Clock> {
    clock.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Engine {
    link: Arc<Link>,
    clock: Arc<Mutex<Clock>>,
    lost: Arc<AtomicBool>,
    renderer: Option<Box<Renderer>>,
    queue: Option<Producer<f32>>,
    stream: Option<cpal::Stream>,
    resampler: Option<Fft<f32>>,
    rate: u32,
    written: u64,
    retry_at: Option<Instant>,
}

impl Engine {
    fn new(link: Arc<Link>, clock: Arc<Mutex<Clock>>) -> Self {
        Self {
            link,
            clock,
            lost: Arc::default(),
            renderer: None,
            queue: None,
            stream: None,
            resampler: None,
            rate: SAMPLE_RATE,
            written: 0,
            retry_at: None,
        }
    }

    fn run(mut self, messages: &Receiver<Message>) {
        loop {
            let playing = self.link.playing.load(Ordering::Relaxed);
            let wait = if playing {
                Duration::from_millis(4)
            } else {
                Duration::from_millis(200)
            };
            match messages.recv_timeout(wait) {
                Ok(message) => {
                    // Arrastar um controle gera muitos ajustes; só o último importa.
                    let mut pending = Some(message);
                    while let Some(current) = pending.take() {
                        pending = messages.try_recv().ok();
                        if matches!(
                            (&current, &pending),
                            (Message::SetMix(_), Some(Message::SetMix(_)))
                        ) {
                            continue;
                        }
                        if let Err(error) = self.handle(current) {
                            self.fail(&error);
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if let Err(error) = self.advance() {
                self.fail(&error);
            }
        }
    }

    fn fail(&mut self, error: &anyhow::Error) {
        self.link.playing.store(false, Ordering::Release);
        lock(&self.clock).error = Some(format!("{error:#}"));
    }

    fn handle(&mut self, message: Message) -> Result<()> {
        match message {
            Message::Open(renderer) => {
                self.link.playing.store(false, Ordering::Release);
                lock(&self.clock).error = None;
                self.renderer = Some(renderer);
                self.restart();
            }
            Message::Close => {
                self.link.playing.store(false, Ordering::Release);
                self.renderer = None;
                self.stream = None;
                self.queue = None;
                *lock(&self.clock) = Clock::default();
            }
            Message::Play if self.renderer.is_some() => {
                lock(&self.clock).error = None;
                if self.queue.is_none() {
                    self.connect()?;
                }
                if let Some(renderer) = &mut self.renderer
                    && renderer.finished()
                {
                    renderer.seek(0.0)?;
                    self.restart();
                }
                // Enche a fila antes de começar, para não faltar áudio no início.
                self.top_up()?;
                self.link.playing.store(true, Ordering::Release);
            }
            Message::Pause => self.link.playing.store(false, Ordering::Release),
            Message::Seek(position) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.seek(position)?;
                    self.restart();
                }
            }
            Message::SetMix(mix) => self.set_mix(mix)?,
            Message::SetBeats(beats) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.set_beats(beats);
                }
            }
            Message::Play => {}
        }
        Ok(())
    }

    fn set_mix(&mut self, mix: Mix) -> Result<()> {
        let audible = {
            let clock = lock(&self.clock);
            clock.position(self.heard())
        };
        if let Some(renderer) = &mut self.renderer
            && renderer.set_mix(mix)?
        {
            // O gerador está um pouco à frente do que se ouve; volta ao ponto ouvido.
            renderer.seek(audible)?;
            self.restart();
        }
        Ok(())
    }

    fn heard(&self) -> u64 {
        self.link
            .read
            .load(Ordering::Acquire)
            .max(self.link.discard_until.load(Ordering::Acquire))
    }

    /// Descarta o que estava na fila e recomeça na posição atual do gerador.
    fn restart(&mut self) {
        self.link
            .discard_until
            .store(self.written, Ordering::Release);
        if let Some(resampler) = &mut self.resampler {
            resampler.reset();
        }
        let Some(renderer) = &self.renderer else {
            return;
        };
        let mut clock = lock(&self.clock);
        clock.markers.clear();
        clock.markers.push_back(Marker {
            frame: self.written,
            position: renderer.position(),
            rate: renderer.speed() / f64::from(self.rate),
        });
        clock.duration = renderer.duration();
        clock.region = renderer.region_seconds();
    }

    fn advance(&mut self) -> Result<()> {
        if self.lost.swap(false, Ordering::AcqRel) {
            self.stream = None;
            self.queue = None;
            self.retry_at = Some(Instant::now());
        }
        if self.retry_at.is_some_and(|at| at <= Instant::now()) {
            self.retry_at = None;
            if let Err(error) = self.connect() {
                self.retry_at = Some(Instant::now() + RETRY);
                self.fail(&error.context("a saída de som foi desconectada"));
            } else {
                lock(&self.clock).error = None;
            }
        }
        if !self.link.playing.load(Ordering::Acquire) {
            return Ok(());
        }
        self.top_up()?;
        let ended = self
            .renderer
            .as_ref()
            .is_some_and(|renderer| renderer.finished());
        if ended && self.link.read.load(Ordering::Acquire) >= self.written {
            self.link.playing.store(false, Ordering::Release);
        }
        Ok(())
    }

    fn connect(&mut self) -> Result<()> {
        let device = Device::default(SAMPLE_RATE)?;
        let rate = device.sample_rate();
        let position = lock(&self.clock).position(self.heard());
        let link = Arc::clone(&self.link);
        let mut queue = None;
        let stream = device.start(
            || {
                let (producer, consumer) = RingBuffer::new(queue_samples(rate));
                queue = Some(producer);
                Feed::new(Arc::clone(&link), consumer)
            },
            &self.lost,
        )?;
        self.attach(queue, rate)?;
        self.stream = Some(stream);
        if let Some(renderer) = &mut self.renderer {
            renderer.seek(position)?;
        }
        self.restart();
        Ok(())
    }

    fn attach(&mut self, queue: Option<Producer<f32>>, rate: u32) -> Result<()> {
        self.queue = queue;
        self.rate = rate;
        // A fila nova está vazia: a contagem recomeça alinhada com o que já foi lido.
        self.written = self.heard();
        self.link.read.store(self.written, Ordering::Release);
        self.resampler = if rate == SAMPLE_RATE {
            None
        } else {
            Some(Fft::new(
                SAMPLE_RATE as usize,
                rate as usize,
                BLOCK,
                2,
                FixedSync::Input,
            )?)
        };
        Ok(())
    }

    fn top_up(&mut self) -> Result<()> {
        let (Some(queue), Some(renderer)) = (&mut self.queue, &mut self.renderer) else {
            return Ok(());
        };
        let target = (AHEAD.as_secs_f64() * f64::from(self.rate)) as u64;
        while self
            .written
            .saturating_sub(self.link.read.load(Ordering::Acquire))
            < target
            && !renderer.finished()
        {
            let input = self
                .resampler
                .as_ref()
                .map_or(BLOCK, Resampler::input_frames_next);
            let largest = self
                .resampler
                .as_ref()
                .map_or(BLOCK, Resampler::output_frames_max);
            if queue.slots() < largest * 2 {
                break;
            }
            let marker_position = renderer.position();
            let mut samples = vec![0.0; input * 2];
            renderer.render(&mut samples)?;
            if let Some(resampler) = &mut self.resampler {
                let block = InterleavedSlice::new(&samples, 2, input)?;
                samples = resampler.process(&block, None)?.take_data();
            }
            let frames = samples.len() as u64 / 2;
            {
                let mut clock = lock(&self.clock);
                clock.markers.push_back(Marker {
                    frame: self.written,
                    position: marker_position,
                    rate: renderer.speed() / f64::from(self.rate),
                });
                // A tela ainda mostra quadros lidos que não saíram da placa.
                let heard = self.link.read.load(Ordering::Acquire);
                let heard = heard.saturating_sub(delay_frames(self.rate));
                while clock
                    .markers
                    .get(1)
                    .is_some_and(|marker| marker.frame <= heard)
                {
                    clock.markers.pop_front();
                }
            }
            for sample in samples {
                let _ = queue.push(sample);
            }
            self.written += frames;
        }
        Ok(())
    }
}

fn queue_samples(rate: u32) -> usize {
    // Folga além de AHEAD, para sempre caber um bloco inteiro.
    (rate as usize / 4) * 2
}

#[cfg(test)]
mod tests;
