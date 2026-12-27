use musie_domain::LoopRegion;

use super::*;
use crate::testing::{Fixture, clicks, peak_time, rms, tone};

/// Placa de som simulada: consome a fila em blocos, no lugar do dispositivo.
struct Rig {
    engine: Engine,
    feed: Feed,
    rate: u32,
}

impl Rig {
    fn new(fixture: &Fixture, mix: Mix, rate: u32) -> Self {
        let link = Arc::new(Link::default());
        let mut engine = Engine::new(Arc::clone(&link), Arc::default());
        let (producer, consumer) = RingBuffer::new(queue_samples(rate));
        engine.attach(Some(producer), rate).unwrap();
        let renderer = Renderer::open(&fixture.stems, mix).unwrap();
        engine.handle(Message::Open(Box::new(renderer))).unwrap();
        Self {
            engine,
            feed: Feed::new(link, consumer),
            rate,
        }
    }

    fn send(&mut self, message: Message) {
        self.engine.handle(message).unwrap();
    }

    fn listen(&mut self, seconds: f64) -> Vec<f32> {
        let mut output = Vec::new();
        while (output.len() / 2) < (seconds * f64::from(self.rate)) as usize {
            self.engine.advance().unwrap();
            self.feed.fill(512, |_, frame| output.extend(frame));
        }
        output
    }

    fn position(&self) -> f64 {
        lock(&self.engine.clock).position(self.engine.heard())
    }

    fn playing(&self) -> bool {
        self.engine.link.playing.load(Ordering::Acquire)
    }
}

fn largest_step(samples: &[f32]) -> f32 {
    samples
        .windows(3)
        .map(|w| (w[2] - w[0]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn position_follows_what_is_heard() {
    let fixture = Fixture::new(vec![(Stem::Vocals, clicks(10.0, &[2.0]))]);
    for (speed, rate) in [(1.0, 44_100), (0.5, 44_100), (1.0, 48_000), (1.5, 48_000)] {
        let mut rig = Rig::new(
            &fixture,
            Mix {
                speed,
                ..Mix::default()
            },
            rate,
        );
        rig.send(Message::Seek(1.0));
        rig.send(Message::Play);
        let output = rig.listen(3.0);
        let elapsed = peak_time(&output) * 44_100.0 / f64::from(rate);
        assert!(
            (1.0 + elapsed * speed - 2.0).abs() < 0.025,
            "{speed}x a {rate}: {elapsed}"
        );
        let expected = 1.0 + output.len() as f64 / 2.0 / f64::from(rate) * speed;
        assert!(
            (rig.position() - expected).abs() < 0.02,
            "{} != {expected}",
            rig.position()
        );
        assert_eq!(rig.engine.link.underruns.load(Ordering::Relaxed), 0);
    }
}

#[test]
fn pause_seek_and_resume_do_not_click() {
    let fixture = Fixture::new(vec![(Stem::Vocals, tone(200.0, 10.0))]);
    let mut rig = Rig::new(&fixture, Mix::default(), 44_100);
    rig.send(Message::Play);
    let mut output = rig.listen(0.3);
    rig.send(Message::Pause);
    let paused = rig.listen(0.3);
    assert!(rms(&paused[paused.len() / 2..]) < 1e-5);
    let position = rig.position();
    output.extend(paused);
    rig.send(Message::Play);
    output.extend(rig.listen(0.3));
    assert!((rig.position() - position - 0.3).abs() < 0.02);
    rig.send(Message::Seek(5.0));
    assert!((rig.position() - 5.0).abs() < 1e-6);
    output.extend(rig.listen(0.3));
    assert!((rig.position() - 5.3).abs() < 0.02);
    assert!(
        largest_step(&output) < 0.05,
        "estalo de {}",
        largest_step(&output)
    );
}

#[test]
fn speed_change_keeps_the_place() {
    let fixture = Fixture::new(vec![(Stem::Vocals, tone(200.0, 10.0))]);
    let mut rig = Rig::new(&fixture, Mix::default(), 44_100);
    rig.send(Message::Play);
    rig.listen(1.0);
    let before = rig.position();
    rig.send(Message::SetMix(Mix {
        speed: 0.5,
        ..Mix::default()
    }));
    assert!((rig.position() - before).abs() < 0.001);
    rig.listen(1.0);
    assert!(
        (rig.position() - before - 0.5).abs() < 0.02,
        "{}",
        rig.position()
    );
}

#[test]
fn region_position_stays_inside() {
    let fixture = Fixture::new(vec![(Stem::Vocals, tone(200.0, 10.0))]);
    let region = Some(LoopRegion {
        start: 2.0,
        end: 3.0,
    });
    let mut rig = Rig::new(
        &fixture,
        Mix {
            region,
            ..Mix::default()
        },
        44_100,
    );
    rig.send(Message::Play);
    for _ in 0..60 {
        rig.listen(0.05);
        assert!((2.0..=3.0).contains(&rig.position()), "{}", rig.position());
    }
}

#[test]
fn stops_at_the_end_and_plays_again() {
    let fixture = Fixture::new(vec![(Stem::Vocals, tone(200.0, 0.5))]);
    let mut rig = Rig::new(&fixture, Mix::default(), 44_100);
    rig.send(Message::Play);
    rig.listen(0.8);
    assert!(!rig.playing());
    assert!((rig.position() - 0.5).abs() < 0.02);
    rig.send(Message::Play);
    rig.listen(0.2);
    assert!(rig.playing());
    assert!((rig.position() - 0.2).abs() < 0.03, "{}", rig.position());
}
