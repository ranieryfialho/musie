//! Vocabulário do Whisper e as regras para escolher cada pedaço de texto.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use musie_domain::{Language, Transcriber};
use serde::Deserialize;

/// Fim do trecho. Os números menores são texto.
const END: usize = 50_257;
pub const START: i64 = 50_258;
/// Duração de cada passo das marcas de tempo, em segundos.
const TICK: f64 = 0.02;
/// Símbolos e rubricas que não são letra, como `♪` e `[`.
const NOT_LYRICS: [usize; 82] = [
    1, 2, 7, 8, 9, 10, 14, 25, 26, 27, 28, 29, 31, 58, 59, 60, 61, 62, 63, 90, 91, 92, 93, 359,
    503, 522, 542, 873, 893, 902, 918, 922, 931, 1350, 1853, 1982, 2460, 2627, 3246, 3253, 3268,
    3536, 3846, 3961, 4183, 4667, 6585, 6647, 7273, 9061, 9383, 10428, 10929, 11938, 12033, 12331,
    12562, 13793, 14157, 14635, 15265, 15618, 16553, 16604, 18362, 18956, 20075, 21675, 22520,
    26130, 26161, 26435, 28279, 29464, 31650, 32302, 32470, 36865, 42863, 47425, 49870, 50254,
];
const SPACE: usize = 220;

pub const fn language(language: Language) -> i64 {
    match language {
        Language::En => 50_259,
        Language::De => 50_261,
        Language::Es => 50_262,
        Language::Ko => 50_264,
        Language::Fr => 50_265,
        Language::Ja => 50_266,
        Language::Pt => 50_267,
        Language::It => 50_274,
    }
}

/// O modelo maior tem um idioma a mais, que desloca os números seguintes.
const fn shift(model: Transcriber) -> usize {
    match model {
        Transcriber::Small => 0,
        Transcriber::Turbo => 1,
    }
}

pub const fn transcribe(model: Transcriber) -> i64 {
    50_359 + shift(model) as i64
}

/// Escolhe o próximo número, ou `None` se o trecho acabou.
pub struct Rules {
    /// Marca de tempo zero.
    zero: usize,
}

impl Rules {
    pub const fn new(model: Transcriber) -> Self {
        Self {
            zero: 50_364 + shift(model),
        }
    }

    pub fn next(&self, scores: &[f32], chosen: &[usize]) -> Option<usize> {
        let zero = self.zero;
        let mut scores = scores.to_vec();
        let mut ban = |range: std::ops::Range<usize>| scores[range].fill(f32::NEG_INFINITY);
        ban(END + 1..zero);
        for token in NOT_LYRICS {
            ban(token..token + 1);
        }
        let is_time = |token: Option<&usize>| token.is_some_and(|token| *token >= zero);
        let last_is_time = is_time(chosen.last());
        let opened = is_time(chosen.iter().rev().nth(1)) || chosen.len() < 2;
        let count = scores.len();
        let mut ban = |range: std::ops::Range<usize>| scores[range].fill(f32::NEG_INFINITY);
        match chosen.iter().rev().find(|token| **token >= zero) {
            // Começa sempre por uma marca de tempo, no primeiro segundo.
            None if chosen.is_empty() => {
                ban(0..zero);
                ban((zero + 51).min(count)..count);
            }
            // As marcas vêm em pares, no fim de uma frase e no começo da outra, e só avançam.
            Some(time) if last_is_time && !opened => {
                ban(0..END);
                ban(zero..*time);
            }
            Some(_) if last_is_time => {
                ban(zero..count);
                ban(SPACE..SPACE + 1);
                if chosen.len() == 1 {
                    ban(END..END + 1);
                }
            }
            Some(time) => ban(zero..time + 1),
            None => {}
        }

        let best = |range: std::ops::Range<usize>| {
            range
                .max_by(|a, b| scores[*a].total_cmp(&scores[*b]))
                .unwrap_or(END)
        };
        let (text, time) = (best(0..zero), best(zero..count));
        // Se as marcas de tempo, juntas, são mais prováveis que qualquer texto, vale uma delas.
        let times: f32 = scores[zero..]
            .iter()
            .filter(|score| score.is_finite())
            .map(|score| (score - scores[text]).exp())
            .sum();
        let token = if times > 1.0 { time } else { text };
        (token != END).then_some(token)
    }

    /// Frases do trecho: começo, fim e texto. `length` é a duração, em segundos.
    pub fn lines(
        &self,
        tokens: &[usize],
        vocabulary: &Vocabulary,
        length: f64,
    ) -> Vec<(f64, f64, String)> {
        let mut lines = Vec::new();
        let (mut start, mut bytes) = (0.0, Vec::new());
        let mut close = |start: f64, end: f64, bytes: &mut Vec<u8>| {
            let text = String::from_utf8_lossy(bytes).replace('\u{fffd}', "");
            bytes.clear();
            lines.push((start, end, text.trim().to_owned()));
        };
        for token in tokens {
            if *token < self.zero {
                bytes.extend(vocabulary.bytes(*token));
                continue;
            }
            let time = ((token - self.zero) as f64 * TICK).min(length);
            if !bytes.is_empty() {
                close(start, time, &mut bytes);
            }
            start = time;
        }
        if !bytes.is_empty() {
            close(start, length, &mut bytes);
        }
        lines
    }
}

/// Tamanho do começo que vale, se o fim for o mesmo trecho repetido sem parar.
/// É como o modelo falha; um refrão tem marcas de tempo diferentes a cada volta.
pub fn before_loop(tokens: &[usize]) -> Option<usize> {
    (1..=16).find_map(|size| {
        let pattern = tokens
            .len()
            .checked_sub(size)
            .map(|start| &tokens[start..])?;
        let repeats = tokens
            .rchunks_exact(size)
            .take_while(|chunk| *chunk == pattern)
            .count();
        (repeats >= 5 && repeats * size >= 40).then(|| tokens.len() - (repeats - 1) * size)
    })
}

pub struct Vocabulary(Vec<Vec<u8>>);

impl Vocabulary {
    pub fn load(path: &Path) -> Result<Self> {
        #[derive(Deserialize)]
        struct File {
            model: Model,
        }
        #[derive(Deserialize)]
        struct Model {
            vocab: HashMap<String, usize>,
        }
        let json = std::fs::read(path)
            .with_context(|| format!("não foi possível ler {}", path.display()))?;
        let file: File = serde_json::from_slice(&json).context("vocabulário inválido")?;
        let bytes = byte_symbols();
        let mut words = vec![Vec::new(); END];
        for (text, token) in file.model.vocab {
            if let Some(word) = words.get_mut(token) {
                *word = text
                    .chars()
                    .filter_map(|c| bytes.get(&c).copied())
                    .collect();
            }
        }
        Ok(Self(words))
    }

    fn bytes(&self, token: usize) -> &[u8] {
        self.0.get(token).map_or(&[], Vec::as_slice)
    }
}

/// O vocabulário escreve cada byte como um caractere visível.
fn byte_symbols() -> HashMap<char, u8> {
    let mut hidden = 0x100;
    (0..=255u8)
        .map(|byte| {
            let visible = matches!(byte, b'!'..=b'~' | 0xa1..=0xac | 0xae..=0xff);
            let symbol = if visible {
                char::from(byte)
            } else {
                hidden += 1;
                char::from_u32(hidden - 1).expect("sempre abaixo de 0x200")
            };
            (symbol, byte)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZERO: usize = 50_364;
    const RULES: Rules = Rules::new(Transcriber::Small);

    fn scores(liked: &[(usize, f32)]) -> Vec<f32> {
        let mut scores = vec![-20.0; ZERO + 1501];
        for (token, score) in liked {
            scores[*token] = *score;
        }
        scores
    }

    #[test]
    fn times_come_in_pairs_and_never_go_back() {
        assert_eq!(
            RULES.next(&scores(&[(400, 9.0), (ZERO + 5, 1.0)]), &[]),
            Some(ZERO + 5)
        );
        // Depois da marca que abre a frase, só texto.
        assert_eq!(
            RULES.next(&scores(&[(400, 1.0), (ZERO + 9, 9.0)]), &[ZERO]),
            Some(400)
        );
        // A que fecha pede outra, nunca anterior.
        let closed = [ZERO, 400, ZERO + 100];
        assert_eq!(
            RULES.next(
                &scores(&[(400, 9.0), (ZERO + 50, 8.0), (ZERO + 100, 1.0)]),
                &closed
            ),
            Some(ZERO + 100)
        );
        assert_eq!(RULES.next(&scores(&[(END, 9.0)]), &closed), None);
    }

    #[test]
    fn symbols_are_never_chosen() {
        assert_eq!(
            RULES.next(&scores(&[(503, 9.0), (400, 1.0)]), &[ZERO]),
            Some(400)
        );
    }

    #[test]
    fn finds_loops_but_keeps_choruses() {
        let mut stuck = vec![ZERO, 7000, 7001];
        stuck.extend([10_000, 10_001, 10_002].repeat(14));
        assert_eq!(before_loop(&stuck), Some(6));
        let chorus: Vec<usize> = (0..20).flat_map(|i| [ZERO + i, 300, 301, 302]).collect();
        assert_eq!(before_loop(&chorus), None);
        assert_eq!(before_loop(&[300; 12]), None);
    }

    #[test]
    fn bytes_become_accented_text() {
        let bytes = byte_symbols();
        let text: Vec<u8> = "Ġcoração"
            .chars()
            .map(|c| bytes.get(&c).copied().unwrap_or(0))
            .collect();
        assert_eq!(text[0], b' ');
        assert_eq!(bytes.len(), 256);
        let mut words = vec![Vec::new(); 3];
        words[0] = b" cora".to_vec();
        words[1] = vec![0xc3];
        words[2] = vec![0xa7];
        let lines = RULES.lines(
            &[ZERO, 0, 1, 2, ZERO + 100, ZERO + 100, 0],
            &Vocabulary(words),
            3.0,
        );
        assert_eq!(
            lines,
            [
                (0.0, 2.0, "coraç".to_owned()),
                (2.0, 3.0, "cora".to_owned())
            ]
        );
    }
}
