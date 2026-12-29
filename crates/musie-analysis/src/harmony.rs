//! Transforma a saída do modelo em dois acordes por batida e no tom da música.

use musie_domain::{Chord, Key, Quality};

/// Rótulos do modelo: 12 fundamentais × 14 tipos, "outro" e "sem acorde".
pub const LABELS: usize = 12 * Quality::ALL.len() + 2;

/// Resistência a trocar de acorde, para ignorar notas de passagem. Quase toda troca
/// acontece no começo do compasso ou na metade dele.
#[derive(Clone, Copy)]
pub enum Moment {
    Bar,
    HalfBar,
    Beat,
    Offbeat,
}

impl Moment {
    const fn resistance(self) -> f32 {
        match self {
            Self::Bar => 16.0,
            Self::HalfBar => 24.0,
            Self::Beat => 32.0,
            Self::Offbeat => 56.0,
        }
    }
}

/// Momento de cada batida, dado quais começam um compasso.
pub fn moments(downbeats: &[bool]) -> Vec<Moment> {
    let bars: Vec<usize> = (0..downbeats.len()).filter(|i| downbeats[*i]).collect();
    let mut moments = vec![Moment::Beat; downbeats.len()];
    for (index, bar) in bars.iter().enumerate() {
        moments[*bar] = Moment::Bar;
        // O último compasso segue o tamanho do anterior.
        let size = match (bars.get(index + 1), index.checked_sub(1)) {
            (Some(next), _) => next - bar,
            (None, Some(previous)) => bar - bars[previous],
            (None, None) => continue,
        };
        if size % 2 == 0
            && let Some(moment) = moments.get_mut(bar + size / 2)
        {
            *moment = Moment::HalfBar;
        }
    }
    moments
}

fn chord(label: usize) -> Option<Chord> {
    let quality = Quality::ALL[label % Quality::ALL.len()];
    let root = (label / Quality::ALL.len()) as u8;
    (root < 12).then_some(Chord { root, quality })
}

/// Se o quadro parece ter um acorde.
pub fn sounds(scores: &[f32; LABELS]) -> bool {
    chord(strongest(scores)).is_some()
}

/// Um acorde para cada intervalo entre dois limites, em quadros. `moments` diz onde cada
/// intervalo começa e `scores` traz `LABELS` log-probabilidades por quadro.
pub fn chords(scores: &[f32], limits: &[f64], moments: &[Moment]) -> Vec<Option<Chord>> {
    let frames = scores.as_chunks::<LABELS>().0;
    let mut totals = vec![0.0f32; LABELS];
    let mut history = Vec::with_capacity(limits.len());
    for (span, moment) in limits.windows(2).zip(moments) {
        let best = strongest(&totals);
        let change = totals[best] - moment.resistance();
        let mut from: Vec<usize> = (0..LABELS).collect();
        for (total, from) in totals.iter_mut().zip(&mut from) {
            if *total < change {
                (*total, *from) = (change, best);
            }
        }
        // O quadro é centrado no seu instante e conta só pela parte dentro do intervalo.
        let (start, end) = (span[0], span[1]);
        let first = (start + 0.5).max(0.0) as usize;
        for (number, frame) in frames.iter().enumerate().skip(first) {
            let center = number as f64;
            let inside = (end.min(center + 0.5) - start.max(center - 0.5)) as f32;
            if inside <= 0.0 {
                break;
            }
            for (total, score) in totals.iter_mut().zip(frame) {
                *total += score * inside;
            }
        }
        history.push(from);
    }
    let mut label = strongest(&totals);
    let mut chords: Vec<_> = history
        .iter()
        .rev()
        .map(|from| {
            let current = label;
            label = from[current];
            chord(current)
        })
        .collect();
    chords.reverse();
    chords
}

fn strongest(values: &[f32]) -> usize {
    (0..values.len())
        .max_by(|a, b| values[*a].total_cmp(&values[*b]))
        .unwrap_or(0)
}

/// Importância de cada grau da escala, medida por Krumhansl e Kessler.
const MAJOR: [f64; 12] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];
const MINOR: [f64; 12] = [
    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];

/// Tom que melhor explica os acordes; `None` se não houver nenhum.
pub fn key(chords: &[Option<Chord>]) -> Option<Key> {
    let mut notes = [0.0; 12];
    for chord in chords.iter().flatten() {
        for interval in chord.quality.intervals() {
            // A fundamental pesa mais: é ela que o baixo costuma tocar.
            let weight = if *interval == 0 { 2.0 } else { 1.0 };
            notes[(usize::from(chord.root) + interval) % 12] += weight;
        }
    }
    if notes.iter().all(|weight| *weight == 0.0) {
        return None;
    }
    (0..24)
        .map(|index| Key {
            tonic: (index % 12) as u8,
            minor: index >= 12,
        })
        .map(|key| {
            let profile = if key.minor { &MINOR } else { &MAJOR };
            let tonic = usize::from(key.tonic);
            (correlation(|i| notes[(i + tonic) % 12], profile), key)
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, key)| key)
}

fn correlation(notes: impl Fn(usize) -> f64, profile: &[f64; 12]) -> f64 {
    let notes: [f64; 12] = std::array::from_fn(notes);
    let mean = |values: &[f64; 12]| values.iter().sum::<f64>() / 12.0;
    let (a, b) = (mean(&notes), mean(profile));
    let product: f64 = (0..12).map(|i| (notes[i] - a) * (profile[i] - b)).sum();
    let spread = |values: &[f64; 12], mean: f64| {
        values
            .iter()
            .map(|v| (v - mean).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    product / (spread(&notes, a) * spread(profile, b)).max(1e-12)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(roots: &[(u8, Quality)]) -> Vec<Option<Chord>> {
        roots
            .iter()
            .map(|&(root, quality)| Some(Chord { root, quality }))
            .collect()
    }

    #[test]
    fn finds_major_and_minor_keys() {
        use Quality::{Dominant7, Maj, Min};
        let c = song(&[(0, Maj), (5, Maj), (7, Maj), (0, Maj)]);
        assert_eq!(
            key(&c),
            Some(Key {
                tonic: 0,
                minor: false
            })
        );
        let a = song(&[(9, Min), (2, Min), (4, Dominant7), (9, Min)]);
        assert_eq!(
            key(&a),
            Some(Key {
                tonic: 9,
                minor: true
            })
        );
        assert_eq!(key(&[None, None]), None);
    }

    /// Batida e meio dela, alternados.
    fn alternating() -> [Moment; 8] {
        std::array::from_fn(|i| [Moment::Beat, Moment::Offbeat][i % 2])
    }

    #[test]
    fn a_brief_doubt_does_not_change_the_chord() {
        let mut scores = vec![-6.0; LABELS * 160];
        let maj = |root: usize| root * 14 + 1;
        for frame in 0..160 {
            let label = if frame < 80 { maj(0) } else { maj(7) };
            scores[frame * LABELS + label] = -0.1;
        }
        // Uma nota de passagem aponta outro acorde.
        for frame in 26..30 {
            scores[frame * LABELS + maj(0)] = -2.0;
            scores[frame * LABELS + maj(9)] = -0.2;
        }
        let limits: Vec<_> = (0..9).map(|i| f64::from(i) * 20.0 - 0.5).collect();
        let roots: Vec<_> = chords(&scores, &limits, &alternating())
            .into_iter()
            .map(|chord| chord.unwrap().root)
            .collect();
        assert_eq!(roots, [0, 0, 0, 0, 7, 7, 7, 7]);
    }

    #[test]
    fn a_chord_may_start_between_beats() {
        let mut scores = vec![-6.0; LABELS * 160];
        for frame in 0..160 {
            let root = if frame < 60 { 0 } else { 7 };
            scores[frame * LABELS + root * 14 + 1] = -0.1;
        }
        let limits: Vec<_> = (0..9).map(|i| f64::from(i) * 20.0 - 0.5).collect();
        let roots: Vec<_> = chords(&scores, &limits, &alternating())
            .into_iter()
            .map(|chord| chord.unwrap().root)
            .collect();
        assert_eq!(roots, [0, 0, 0, 7, 7, 7, 7, 7]);
    }

    #[test]
    fn a_doubtful_change_goes_to_the_start_of_the_bar() {
        // O acorde muda um pouco antes do compasso, mas sem certeza.
        let mut scores = vec![-6.0; LABELS * 160];
        for frame in 0..160 {
            let (old, new) = match frame {
                0..70 => (-0.1, -5.0),
                70..80 => (-2.0, -0.4),
                _ => (-5.0, -0.1),
            };
            scores[frame * LABELS + 1] = old;
            scores[frame * LABELS + 7 * 14 + 1] = new;
        }
        let limits: Vec<_> = (0..9).map(|i| f64::from(i) * 20.0 - 0.5).collect();
        let bars = moments(&[true, false, true, false]);
        let moments: Vec<_> = bars.iter().flat_map(|m| [*m, Moment::Offbeat]).collect();
        let roots: Vec<_> = chords(&scores, &limits, &moments)
            .into_iter()
            .map(|chord| chord.unwrap().root)
            .collect();
        assert_eq!(roots, [0, 0, 0, 0, 7, 7, 7, 7]);
    }

    #[test]
    fn bars_are_split_in_half() {
        let mut downbeats = [false; 11];
        for bar in [1, 5, 8] {
            downbeats[bar] = true;
        }
        let kinds: String = moments(&downbeats)
            .into_iter()
            .map(|moment| match moment {
                Moment::Bar => 'C',
                Moment::HalfBar => 'M',
                Moment::Beat => '.',
                Moment::Offbeat => '-',
            })
            .collect();
        assert_eq!(kinds, ".C.M.C..C..");
    }

    #[test]
    fn last_two_labels_are_not_chords() {
        assert_eq!(chord(LABELS - 1), None);
        assert_eq!(chord(LABELS - 2), None);
        let quality = Quality::Sus4;
        assert_eq!(chord(LABELS - 3), Some(Chord { root: 11, quality }));
    }
}
