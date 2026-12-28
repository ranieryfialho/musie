use serde::{Deserialize, Serialize};

/// O que se sabe sobre o ritmo e a harmonia de uma música.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Analysis {
    /// Ausente quando não há batidas suficientes.
    pub bpm: Option<f64>,
    pub key: Option<Key>,
    pub beats: Vec<Beat>,
}

impl Analysis {
    /// Batidas para o metrônomo. Sem andamento, elas só servem para mostrar os acordes.
    pub fn pulse(&self) -> &[Beat] {
        if self.bpm.is_some() { &self.beats } else { &[] }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Beat {
    /// Em segundos.
    pub time: f64,
    /// Primeiro tempo do compasso.
    pub downbeat: bool,
    /// Acorde que soa a partir desta batida.
    pub chord: Option<Chord>,
    /// Acorde que soa do meio desta batida até a próxima.
    pub offbeat: Option<Chord>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Chord {
    /// De 0 (dó) a 11 (si).
    pub root: u8,
    pub quality: Quality,
}

/// Na ordem em que o modelo de acordes os numera.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Min,
    Maj,
    Dim,
    Aug,
    Min6,
    Maj6,
    Min7,
    MinMaj7,
    Maj7,
    Dominant7,
    Dim7,
    HalfDim7,
    Sus2,
    Sus4,
}

impl Quality {
    pub const ALL: [Self; 14] = [
        Self::Min,
        Self::Maj,
        Self::Dim,
        Self::Aug,
        Self::Min6,
        Self::Maj6,
        Self::Min7,
        Self::MinMaj7,
        Self::Maj7,
        Self::Dominant7,
        Self::Dim7,
        Self::HalfDim7,
        Self::Sus2,
        Self::Sus4,
    ];

    /// Semitons acima da fundamental.
    pub const fn intervals(self) -> &'static [usize] {
        match self {
            Self::Min => &[0, 3, 7],
            Self::Maj => &[0, 4, 7],
            Self::Dim => &[0, 3, 6],
            Self::Aug => &[0, 4, 8],
            Self::Min6 => &[0, 3, 7, 9],
            Self::Maj6 => &[0, 4, 7, 9],
            Self::Min7 => &[0, 3, 7, 10],
            Self::MinMaj7 => &[0, 3, 7, 11],
            Self::Maj7 => &[0, 4, 7, 11],
            Self::Dominant7 => &[0, 4, 7, 10],
            Self::Dim7 => &[0, 3, 6, 9],
            Self::HalfDim7 => &[0, 3, 6, 10],
            Self::Sus2 => &[0, 2, 7],
            Self::Sus4 => &[0, 5, 7],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    /// De 0 (dó) a 11 (si).
    pub tonic: u8,
    pub minor: bool,
}

/// Quantos cliques o metrônomo dá por batida.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClickRate {
    Half,
    #[default]
    Normal,
    Double,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Click {
    pub time: f64,
    pub strong: bool,
}

/// Instantes em que o metrônomo soa.
pub fn clicks(beats: &[Beat], rate: ClickRate) -> Vec<Click> {
    let click = |beat: &Beat| Click {
        time: beat.time,
        strong: beat.downbeat,
    };
    match rate {
        ClickRate::Normal => beats.iter().map(click).collect(),
        ClickRate::Double => {
            let middle = |pair: &[Beat]| Click {
                time: (pair[0].time + pair[1].time) / 2.0,
                strong: false,
            };
            let mut clicks: Vec<_> = beats.iter().map(click).collect();
            clicks.extend(beats.windows(2).map(middle));
            clicks.sort_by(|a, b| a.time.total_cmp(&b.time));
            clicks
        }
        // Em compasso ímpar, metade das batidas cairia fora do lugar: soa só o primeiro tempo.
        ClickRate::Half => beats
            .chunk_by(|_, next| !next.downbeat)
            .flat_map(|bar| {
                let step = if bar.len() % 2 == 0 { 2 } else { bar.len() };
                bar.iter().step_by(step).map(click)
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beats(bars: usize, meter: usize) -> Vec<Beat> {
        (0..bars * meter)
            .map(|i| Beat {
                time: i as f64,
                downbeat: i % meter == 0,
                chord: None,
                offbeat: None,
            })
            .collect()
    }

    fn times(beats: &[Beat], rate: ClickRate) -> Vec<f64> {
        clicks(beats, rate).iter().map(|click| click.time).collect()
    }

    #[test]
    fn rate_changes_the_number_of_clicks() {
        let four = beats(2, 4);
        assert_eq!(clicks(&four, ClickRate::Normal).len(), 8);
        assert_eq!(times(&four, ClickRate::Half), [0.0, 2.0, 4.0, 6.0]);
        assert_eq!(times(&beats(2, 3), ClickRate::Half), [0.0, 3.0]);
        assert_eq!(
            times(&beats(1, 3), ClickRate::Double),
            [0.0, 0.5, 1.0, 1.5, 2.0]
        );
        assert!(clicks(&[], ClickRate::Double).is_empty());
    }
}
