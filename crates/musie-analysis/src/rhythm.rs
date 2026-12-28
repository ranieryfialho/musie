//! Transforma a saída do modelo em batidas regulares e compassos.

/// Quadros por segundo da saída do modelo.
pub const FPS: usize = 50;

/// Intervalo entre batidas, em quadros: de 214 a 50 por minuto.
const SHORTEST: usize = 14;
const LONGEST: usize = 60;
const TEMPOS: usize = LONGEST - SHORTEST + 1;
/// Resistência a mudar de andamento entre duas batidas.
const STEADINESS: f32 = 100.0;
/// Uma batida ocupa cerca de 1/16 do intervalo.
const REST_FRAMES: f32 = 15.0;
/// Quadros em que o modelo costuma marcar uma mesma batida.
const WIDTH: usize = 3;
/// Limite que permite atravessar uma pausa mantendo o andamento.
const FLOOR: f32 = 0.005;
/// Abaixo disso, o início e o fim da música não têm batidas.
const AUDIBLE: f32 = 0.05;
const FEWEST: usize = 8;

fn probability(logit: f32) -> f32 {
    1.0 / (1.0 + (-logit).exp())
}

/// Maior valor nos quadros vizinhos.
fn nearby(values: &[f32], frame: usize, reach: usize) -> f32 {
    values[frame.saturating_sub(reach)..(frame + reach + 1).min(values.len())]
        .iter()
        .fold(f32::MIN, |max, value| max.max(*value))
}

/// Andamento preferido, em quadros por batida (110 por minuto), quando o modelo hesita.
const USUAL: f64 = 60.0 * FPS as f64 / 110.0;
/// Batidas seguidas no dobro ou na metade do andamento que indicam hesitação.
const DOUBTFUL: usize = 4;
/// Certeza mínima do modelo para aceitar que uma parte tenha outro andamento.
const CONVINCING: f64 = 0.7;

/// Batidas da música, em quadros, contadas do mesmo jeito do começo ao fim: o modelo às
/// vezes marca colcheias em uma parte e semínimas em outra.
pub fn beats(logits: &[f32], downbeats: &[f32]) -> Vec<f64> {
    let beats = track(logits, None, SHORTEST..=LONGEST);
    match steady_interval(logits, &beats) {
        Some(interval) => {
            let shortest = ((interval / 1.4) as usize).max(SHORTEST);
            let longest = ((interval * 1.4) as usize + 1).min(LONGEST);
            track(logits, Some(downbeats), shortest..=longest)
        }
        None => beats,
    }
}

/// Intervalo a usar na música toda, se houver partes no dobro ou na metade do andamento, ou
/// em outro andamento sem batidas claras, como o eco no fim da música.
fn steady_interval(logits: &[f32], beats: &[f64]) -> Option<f64> {
    let intervals: Vec<f64> = beats.windows(2).map(|pair| pair[1] - pair[0]).collect();
    let local: Vec<f64> = (0..intervals.len())
        .map(|i| median(&intervals[i.saturating_sub(2)..(i + 3).min(intervals.len())]))
        .collect();
    if local.is_empty() {
        return None;
    }
    let typical = median(&local);
    let distance = |interval: f64| (interval / USUAL).log2().abs();
    let hesitation = [typical / 2.0, typical * 2.0]
        .into_iter()
        .find_map(|other| {
            let near: Vec<f64> = local
                .iter()
                .copied()
                .filter(|interval| (interval / other).log2().abs() < 0.2)
                .collect();
            (near.len() >= DOUBTFUL).then(|| {
                let other = median(&near);
                if distance(other) < distance(typical) {
                    other
                } else {
                    typical
                }
            })
        });
    let certainty: Vec<f64> = local
        .iter()
        .zip(beats)
        .filter(|(interval, _)| (*interval / typical).log2().abs() > 0.49)
        .map(|(_, beat)| f64::from(probability(nearby(logits, beat.round() as usize, 2))))
        .collect();
    let vague = certainty.len() >= DOUBTFUL && median(&certainty) < CONVINCING;
    hesitation.or_else(|| vague.then_some(typical))
}

fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[sorted.len() / 2]
}

/// Sequência de batidas mais provável com andamento quase constante, em quadros.
/// Diferente de escolher só os picos, não pula nem duplica batidas isoladas.
fn track(
    logits: &[f32],
    downbeats: Option<&[f32]>,
    allowed: std::ops::RangeInclusive<usize>,
) -> Vec<f64> {
    let audible = |logit: &f32| probability(*logit) >= AUDIBLE;
    let (Some(first), Some(last)) = (
        logits.iter().position(audible),
        logits.iter().rposition(audible),
    ) else {
        return Vec::new();
    };
    let whole = logits;
    let logits = &whole[first..=last];
    let count = logits.len();
    if count < LONGEST * 2 {
        return Vec::new();
    }

    // Soma acumulada de não haver batida em cada quadro.
    let mut rest = vec![0.0f32; count + 1];
    for (i, logit) in logits.iter().enumerate() {
        let silent = (1.0 - probability(*logit)).max(FLOOR) / REST_FRAMES;
        rest[i + 1] = rest[i] + silent.ln();
    }
    let side = WIDTH / 2;
    let between = |from: usize, to: usize| {
        let (from, to) = (from + side + 1, to.saturating_sub(side));
        if to > from {
            rest[to] - rest[from]
        } else {
            0.0
        }
    };
    let beat = |frame: usize| {
        let strong = downbeats.map_or(0.0, |values| probability(values[first + frame]));
        WIDTH as f32 * probability(nearby(logits, frame, side)).max(FLOOR).ln() + strong
    };
    let mut change = [[0.0f32; TEMPOS]; TEMPOS];
    for (to, row) in change.iter_mut().enumerate() {
        for (from, cost) in row.iter_mut().enumerate() {
            let ratio = (to + SHORTEST) as f32 / (from + SHORTEST) as f32;
            *cost = STEADINESS * (ratio - 1.0).abs();
        }
    }

    // Melhor pontuação com uma batida no quadro, para cada intervalo até a anterior.
    let mut scores = vec![[f32::NEG_INFINITY; TEMPOS]; count];
    let mut previous = vec![[0u8; TEMPOS]; count];
    for frame in 0..count {
        let observed = beat(frame);
        for tempo in 0..TEMPOS {
            let interval = tempo + SHORTEST;
            if !allowed.contains(&interval) {
                continue;
            }
            if frame < interval {
                scores[frame][tempo] = rest[frame.saturating_sub(side)] + observed;
                continue;
            }
            let before = &scores[frame - interval];
            let (mut best, mut from) = (f32::NEG_INFINITY, 0);
            for (candidate, (score, cost)) in before.iter().zip(&change[tempo]).enumerate() {
                if score - cost > best {
                    (best, from) = (score - cost, candidate);
                }
            }
            scores[frame][tempo] = best + between(frame - interval, frame) + observed;
            previous[frame][tempo] = from as u8;
        }
    }

    let mut end = (f32::NEG_INFINITY, 0, 0);
    for (frame, row) in scores.iter().enumerate().skip(count - LONGEST) {
        let tail = between(frame, count);
        for (tempo, score) in row.iter().enumerate() {
            if score + tail > end.0 {
                end = (score + tail, frame, tempo);
            }
        }
    }
    let (_, mut frame, mut tempo) = end;
    let mut path = vec![frame];
    while frame >= tempo + SHORTEST {
        let from = usize::from(previous[frame][tempo]);
        frame -= tempo + SHORTEST;
        tempo = from;
        path.push(frame);
    }
    if path.len() < FEWEST {
        return Vec::new();
    }
    path.iter()
        .rev()
        .map(|frame| refined(whole, first + frame))
        .collect()
}

/// Ajusta a batida ao pico mais próximo, com precisão maior que a de um quadro.
fn refined(logits: &[f32], frame: usize) -> f64 {
    let near = frame.saturating_sub(2)..(frame + 3).min(logits.len());
    let Some(peak) = near.max_by(|a, b| logits[*a].total_cmp(&logits[*b])) else {
        return frame as f64;
    };
    if logits[peak] < 0.0 || peak == 0 || peak + 1 == logits.len() {
        return frame as f64;
    }
    let (left, center, right) = (logits[peak - 1], logits[peak], logits[peak + 1]);
    let curve = left - 2.0 * center + right;
    // Sem um pico de verdade, a batida fica onde o andamento a colocou.
    if left > center || right > center || curve >= 0.0 {
        return frame as f64;
    }
    peak as f64 + f64::from(0.5 * (left - right) / curve)
}

const METERS: std::ops::RangeInclusive<usize> = 2..=7;
/// Custo de mudar a quantidade de tempos no meio da música.
const METER_CHANGE: f32 = 6.0;

/// Diz quais batidas começam um compasso.
pub fn downbeats(logits: &[f32], beats: &[f64]) -> Vec<bool> {
    // Compassos de 3 e 4 tempos são muito mais comuns.
    let rarity = |meter: usize| if matches!(meter, 3 | 4) { 0.0 } else { 2.0 };
    let states: Vec<(usize, usize)> = METERS
        .flat_map(|meter| (0..meter).map(move |position| (meter, position)))
        .collect();
    let index = |meter: usize, position: usize| {
        states
            .iter()
            .position(|state| *state == (meter, position))
            .expect("estado existente")
    };
    let score = |beat: f64, (meter, position): (usize, usize)| {
        let frame = (beat.round() as usize).min(logits.len() - 1);
        let strong = probability(nearby(logits, frame, 2)).clamp(0.02, 0.98);
        if position == 0 {
            strong.ln() - rarity(meter)
        } else {
            (1.0 - strong).ln()
        }
    };

    let Some((first, others)) = beats.split_first() else {
        return Vec::new();
    };
    let mut scores: Vec<f32> = states.iter().map(|state| score(*first, *state)).collect();
    let mut history = Vec::with_capacity(others.len());
    for beat in others {
        let mut next = vec![0.0; states.len()];
        let mut from = vec![0; states.len()];
        for (i, &(meter, position)) in states.iter().enumerate() {
            let (best, origin) = if position > 0 {
                (scores[i - 1], i - 1)
            } else {
                METERS
                    .map(|other| {
                        let last = index(other, other - 1);
                        let cost = if other == meter { 0.0 } else { METER_CHANGE };
                        (scores[last] - cost, last)
                    })
                    .max_by(|a, b| a.0.total_cmp(&b.0))
                    .expect("há compassos possíveis")
            };
            next[i] = best + score(*beat, (meter, position));
            from[i] = origin;
        }
        scores = next;
        history.push(from);
    }
    let mut state = (0..states.len())
        .max_by(|a, b| scores[*a].total_cmp(&scores[*b]))
        .expect("há estados");
    let mut strong = vec![states[state].1 == 0];
    for from in history.iter().rev() {
        state = from[state];
        strong.push(states[state].1 == 0);
    }
    strong.reverse();
    strong
}

/// Andamento típico, em batidas por minuto.
pub fn tempo(times: &[f64]) -> Option<f64> {
    const SPAN: usize = 4;
    let mut intervals: Vec<f64> = times
        .windows(SPAN + 1)
        .map(|window| (window[SPAN] - window[0]) / SPAN as f64)
        .collect();
    intervals.sort_by(f64::total_cmp);
    intervals
        .get(intervals.len() / 2)
        .map(|median| 60.0 / median)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Saída do modelo com picos nas posições pedidas, em quadros.
    fn logits(length: usize, peaks: &[f64]) -> Vec<f32> {
        (0..length)
            .map(|frame| {
                let distance = peaks
                    .iter()
                    .map(|peak| (frame as f64 - peak).abs())
                    .fold(f64::MAX, f64::min);
                (4.0 - 4.0 * distance * distance).max(-9.0) as f32
            })
            .collect()
    }

    fn grid(count: usize, interval: f64) -> Vec<f64> {
        (0..count).map(|i| 10.0 + i as f64 * interval).collect()
    }

    fn found(logits: &[f32]) -> Vec<f64> {
        beats(logits, &vec![-9.0; logits.len()])
    }

    fn assert_near(found: &[f64], expected: &[f64], tolerance: f64) {
        assert_eq!(found.len(), expected.len(), "{found:?}");
        for (a, b) in found.iter().zip(expected) {
            assert!((a - b).abs() <= tolerance, "{a} em vez de {b}");
        }
    }

    #[test]
    fn finds_beats_between_frames() {
        let expected = grid(40, 24.4);
        assert_near(&found(&logits(1000, &expected)), &expected, 0.05);
    }

    #[test]
    fn missing_and_extra_beats_are_corrected() {
        let expected = grid(40, 25.0);
        let mut seen = expected.clone();
        seen.remove(20);
        seen.remove(10);
        seen.push(expected[30] + 9.0);
        assert_near(&found(&logits(1000, &seen)), &expected, 0.6);
    }

    #[test]
    fn beats_are_counted_the_same_way_in_the_whole_song() {
        // Semínimas a 100 por minuto; na primeira metade, o modelo também marca colcheias.
        let expected = grid(60, 30.0);
        let mut seen = expected.clone();
        seen.extend(expected[..30].iter().map(|beat| beat + 15.0));
        assert_near(&found(&logits(1900, &seen)), &expected, 0.6);
    }

    #[test]
    fn follows_a_gradual_change_of_tempo() {
        let mut expected = vec![10.0];
        for i in 0..50 {
            let last = expected[i];
            expected.push(last + 30.0 - i as f64 * 0.2);
        }
        assert_near(&found(&logits(1300, &expected)), &expected, 0.1);
    }

    #[test]
    fn silence_has_no_beats() {
        assert!(found(&[-9.0; 2000]).is_empty());
        assert!(found(&[]).is_empty());
        assert!(downbeats(&[-9.0; 10], &[]).is_empty());
        assert_eq!(tempo(&[]), None);
    }

    #[test]
    fn bars_survive_a_missing_downbeat() {
        for meter in [3, 4] {
            let all = grid(48, 25.0);
            let strong: Vec<f64> = all
                .iter()
                .enumerate()
                .filter(|(i, _)| i % meter == 1 && i / meter != 5)
                .map(|(_, beat)| *beat)
                .collect();
            let found = downbeats(&logits(1300, &strong), &all);
            for (i, downbeat) in found.iter().enumerate() {
                assert_eq!(*downbeat, i % meter == 1, "compasso de {meter}, batida {i}");
            }
        }
    }

    #[test]
    fn tempo_is_the_usual_one() {
        let times: Vec<f64> = (0..20).map(|i| f64::from(i) * 0.5).collect();
        assert!((tempo(&times).unwrap() - 120.0).abs() < 1e-9);
    }
}
