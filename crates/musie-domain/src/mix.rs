use serde::{Deserialize, Serialize};

use crate::{ClickRate, Effects, Stem};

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
    /// Ausente nos ajustes salvos antes dos efeitos.
    #[serde(default)]
    pub effects: Effects,
}

impl Track {
    pub fn new(stem: Stem) -> Self {
        Self {
            stem,
            gain: 1.0,
            pan: 0.0,
            muted: false,
            solo: false,
            effects: Effects::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Metronome {
    pub gain: f32,
    pub pan: f32,
    pub muted: bool,
    pub solo: bool,
    pub rate: ClickRate,
}

impl Default for Metronome {
    /// Começa mudo: só toca quando o usuário pede.
    fn default() -> Self {
        Self {
            gain: 1.0,
            pan: 0.0,
            muted: true,
            solo: false,
            rate: ClickRate::Normal,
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
    /// Ausente nos ajustes salvos pelas primeiras versões.
    #[serde(default)]
    pub metronome: Metronome,
}

impl Default for Mix {
    fn default() -> Self {
        Self {
            tracks: Stem::BASIC.map(Track::new).to_vec(),
            master: 1.0,
            speed: 1.0,
            semitones: 0.0,
            region: None,
            metronome: Metronome::default(),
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
            track.effects = track.effects.sanitized();
        }
        self.metronome.gain = finite(self.metronome.gain, 1.0).clamp(0.0, MAX_GAIN);
        self.metronome.pan = finite(self.metronome.pan, 0.0).clamp(-1.0, 1.0);
        self.master = finite(self.master, 1.0).clamp(0.0, 1.0);
        self.semitones = finite(self.semitones, 0.0).clamp(SEMITONE_RANGE.0, SEMITONE_RANGE.1);
        if !self.speed.is_finite() {
            self.speed = 1.0;
        }
        self.speed = self.speed.clamp(SPEED_RANGE.0, SPEED_RANGE.1);
        self
    }

    /// Deixa uma faixa para cada item de `stems`, nessa ordem. As que saíram da faixa
    /// "outros" começam com os ajustes dela.
    #[must_use]
    pub fn with_stems(mut self, stems: impl IntoIterator<Item = Stem>) -> Self {
        let find = |stem| self.tracks.iter().find(|track| track.stem == stem);
        self.tracks = stems
            .into_iter()
            .map(|stem| match find(stem).or_else(|| find(Stem::Other)) {
                Some(track) => Track {
                    stem,
                    ..track.clone()
                },
                None => Track::new(stem),
            })
            .collect();
        self
    }

    pub fn effects(&self, stem: Stem) -> Effects {
        let track = self.tracks.iter().find(|track| track.stem == stem);
        track.map(|track| track.effects).unwrap_or_default()
    }

    /// Ganho dos dois canais. Solo silencia as demais; mudo sempre vence.
    pub fn channel_gains(&self, stem: Stem) -> [f32; 2] {
        match self.tracks.iter().find(|track| track.stem == stem) {
            Some(track) => self.gains(track.gain, track.pan, track.muted, track.solo),
            None => [1.0, 1.0],
        }
    }

    pub fn metronome_gains(&self) -> [f32; 2] {
        let metronome = &self.metronome;
        self.gains(
            metronome.gain,
            metronome.pan,
            metronome.muted,
            metronome.solo,
        )
    }

    fn gains(&self, gain: f32, pan: f32, muted: bool, solo: bool) -> [f32; 2] {
        let any_solo = self.metronome.solo || self.tracks.iter().any(|track| track.solo);
        if muted || (any_solo && !solo) {
            return [0.0, 0.0];
        }
        [gain * (1.0 - pan).min(1.0), gain * (1.0 + pan).min(1.0)]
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
    fn metronome_starts_muted_and_takes_part_in_solo() {
        let mut mix = Mix::default();
        assert_eq!(mix.metronome_gains(), [0.0, 0.0]);
        mix.metronome.muted = false;
        assert_eq!(mix.metronome_gains(), [1.0, 1.0]);
        mix.metronome.solo = true;
        assert_eq!(mix.channel_gains(Stem::Vocals), [0.0, 0.0]);
        mix.metronome.solo = false;
        mix.tracks[0].solo = true;
        assert_eq!(mix.metronome_gains(), [0.0, 0.0]);
    }

    #[test]
    fn mixes_saved_before_the_metronome_and_effects_still_open() {
        let mut saved = serde_json::to_value(Mix::default()).unwrap();
        saved.as_object_mut().unwrap().remove("metronome");
        for track in saved["tracks"].as_array_mut().unwrap() {
            track.as_object_mut().unwrap().remove("effects");
        }
        let mix: Mix = serde_json::from_value(saved).unwrap();
        assert_eq!(mix, Mix::default());
    }

    #[test]
    fn new_tracks_keep_the_sound_of_the_one_they_came_from() {
        let mut mix = Mix::default();
        mix.tracks[0].gain = 0.5;
        mix.tracks[3].pan = -0.5;
        mix.tracks[3].muted = true;
        let mix = mix.with_stems(Stem::ALL);
        let settings: Vec<_> = mix
            .tracks
            .iter()
            .map(|track| (track.stem, track.gain, track.pan, track.muted))
            .collect();
        let expected = [
            (Stem::Vocals, 0.5, 0.0, false),
            (Stem::Drums, 1.0, 0.0, false),
            (Stem::Bass, 1.0, 0.0, false),
            (Stem::Guitar, 1.0, -0.5, true),
            (Stem::Piano, 1.0, -0.5, true),
            (Stem::Other, 1.0, -0.5, true),
        ];
        assert_eq!(settings, expected);
        assert_eq!(mix.clone().with_stems(Stem::ALL), mix);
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
