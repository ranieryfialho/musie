use serde::{Deserialize, Serialize};

use crate::Stem;

pub const MAX_GAIN: f32 = 2.0;
pub const SPEED_RANGE: (f64, f64) = (0.5, 1.5);
pub const SEMITONE_RANGE: (f32, f32) = (-12.0, 12.0);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub stem: Stem,
    /// Volume linear, de 0 a `MAX_GAIN`.
    pub gain: f32,
    /// De -1 (esquerda) a 1 (direita).
    pub pan: f32,
    pub muted: bool,
    pub solo: bool,
}

impl Track {
    pub const fn new(stem: Stem) -> Self {
        Self {
            stem,
            gain: 1.0,
            pan: 0.0,
            muted: false,
            solo: false,
        }
    }
}

/// Trecho repetido, em segundos.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoopRegion {
    pub start: f64,
    pub end: f64,
}

/// Tudo que o usuário ajusta no player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mix {
    pub tracks: Vec<Track>,
    pub master: f32,
    pub speed: f64,
    pub semitones: f32,
    pub region: Option<LoopRegion>,
}

impl Default for Mix {
    fn default() -> Self {
        Self {
            tracks: Stem::ALL.map(Track::new).to_vec(),
            master: 1.0,
            speed: 1.0,
            semitones: 0.0,
            region: None,
        }
    }
}

impl Mix {
    /// Traz todos os valores para as faixas permitidas.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        for track in &mut self.tracks {
            track.gain = finite(track.gain, 1.0).clamp(0.0, MAX_GAIN);
            track.pan = finite(track.pan, 0.0).clamp(-1.0, 1.0);
        }
        self.master = finite(self.master, 1.0).clamp(0.0, 1.0);
        self.semitones = finite(self.semitones, 0.0).clamp(SEMITONE_RANGE.0, SEMITONE_RANGE.1);
        if !self.speed.is_finite() {
            self.speed = 1.0;
        }
        self.speed = self.speed.clamp(SPEED_RANGE.0, SPEED_RANGE.1);
        self
    }

    /// Ganho dos dois canais. Solo silencia as demais; mudo sempre vence.
    pub fn channel_gains(&self, stem: Stem) -> [f32; 2] {
        let any_solo = self.tracks.iter().any(|track| track.solo);
        let Some(track) = self.tracks.iter().find(|track| track.stem == stem) else {
            return [1.0, 1.0];
        };
        if track.muted || (any_solo && !track.solo) {
            return [0.0, 0.0];
        }
        [
            track.gain * (1.0 - track.pan).min(1.0),
            track.gain * (1.0 + track.pan).min(1.0),
        ]
    }
}

fn finite(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_silences_the_others_and_mute_wins() {
        let mut mix = Mix::default();
        mix.tracks[0].solo = true;
        assert_eq!(mix.channel_gains(mix.tracks[0].stem), [1.0, 1.0]);
        assert_eq!(mix.channel_gains(mix.tracks[1].stem), [0.0, 0.0]);
        mix.tracks[0].muted = true;
        assert_eq!(mix.channel_gains(mix.tracks[0].stem), [0.0, 0.0]);
    }

    #[test]
    fn pan_only_lowers_the_opposite_side() {
        let mut mix = Mix::default();
        mix.tracks[0].pan = 0.5;
        assert_eq!(mix.channel_gains(mix.tracks[0].stem), [0.5, 1.0]);
    }

    #[test]
    fn invalid_values_are_corrected() {
        let mix = Mix {
            speed: f64::NAN,
            semitones: 99.0,
            master: -1.0,
            ..Mix::default()
        }
        .sanitized();
        assert_eq!((mix.speed, mix.semitones, mix.master), (1.0, 12.0, 0.0));
    }
}
