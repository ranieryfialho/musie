//! Letra a partir da faixa de voz, com o Whisper.

mod tokens;
mod windows;

use std::borrow::Cow;
use std::ops::Range;
use std::path::Path;

use anyhow::{Context, Result};
use musie_domain::{Language, Line, Lyrics, Transcriber};
use ort::session::{Session, SessionInputValue};
use ort::value::{DynValue, Tensor, TensorRef};

use crate::features;
use tokens::{Rules, Vocabulary};
use windows::Voice;

/// Taxa de amostragem que o modelo espera.
pub const RATE: usize = 16_000;

/// O modelo não passa disso em um trecho.
const MOST_TOKENS: usize = 220;
/// Trechos menores que isto não são divididos quando o modelo se perde.
const SMALLEST_SPLIT: usize = 10 * RATE;
/// Frases que o Whisper inventa quando não entende, vindas de legendas de vídeos.
const INVENTED: [&str; 7] = [
    "amara.org",
    "legendas pela comunidade",
    "legenda adriana zanotto",
    "obrigado por assistir",
    "thanks for watching",
    "thank you for watching",
    "subtítulos realizados por",
];
const LABELS: [&str; 5] = [
    "música",
    "music",
    "música de fundo",
    "instrumental",
    "aplausos",
];

struct Shape {
    mel_bands: usize,
    layers: usize,
    heads: usize,
    head_size: usize,
}

const fn shape(model: Transcriber) -> Shape {
    match model {
        Transcriber::Small => Shape {
            mel_bands: 80,
            layers: 12,
            heads: 12,
            head_size: 64,
        },
        Transcriber::Turbo => Shape {
            mel_bands: 128,
            layers: 4,
            heads: 20,
            head_size: 64,
        },
    }
}

pub struct Options<'a> {
    pub model: Transcriber,
    /// Pasta com `encoder.onnx`, `decoder.onnx` e `tokenizer.json`.
    pub model_dir: &'a Path,
    /// `None` reconhece o idioma.
    pub language: Option<Language>,
    pub runtime: &'a Path,
    pub threads: usize,
}

/// Transcreve a voz, em áudio mono na taxa `RATE`. `progress` recebe (concluídos, total).
pub fn transcribe(
    audio: &[f32],
    options: &Options,
    mut progress: impl FnMut(usize, usize),
) -> Result<Lyrics> {
    let voice = Voice::new(audio);
    let windows = voice.windows();
    progress(0, windows.len());
    let mut lyrics = Lyrics {
        language: options.language.unwrap_or(Language::Pt),
        model: options.model,
        lines: Vec::new(),
    };
    if windows.is_empty() {
        return Ok(lyrics);
    }
    let mut whisper = Whisper::load(options)?;

    // Os primeiros trechos decidem o idioma e já ficam prontos para a transcrição.
    let mut ready = Vec::new();
    if options.language.is_none() {
        for window in windows.iter().take(2) {
            ready.push(whisper.encode(&audio[window.clone()])?);
        }
        lyrics.language = whisper.detect(&ready)?;
    }
    let mut ready = ready.into_iter();
    for (index, window) in windows.iter().enumerate() {
        let hidden = match ready.next() {
            Some(hidden) => hidden,
            None => whisper.encode(&audio[window.clone()])?,
        };
        whisper.window(
            audio,
            &voice,
            window,
            &hidden,
            lyrics.language,
            &mut lyrics.lines,
        )?;
        progress(index + 1, windows.len());
    }
    lyrics
        .lines
        .retain(|line| is_lyric(&line.text) && voice.presence(line.start, line.end) > 0.15);
    Ok(lyrics)
}

fn is_lyric(text: &str) -> bool {
    let text = text.to_lowercase();
    let plain = text.trim_matches(|c: char| !c.is_alphanumeric());
    !plain.is_empty()
        && !LABELS.contains(&plain)
        && !INVENTED.iter().any(|invented| text.contains(invented))
}

struct Whisper {
    encoder: Session,
    decoder: Session,
    vocabulary: Vocabulary,
    model: Transcriber,
    shape: Shape,
}

/// O que o decodificador já calculou, para não refazer a cada palavra.
type Memory = Vec<(String, DynValue)>;

impl Whisper {
    fn load(options: &Options) -> Result<Self> {
        let load = crate::loader(options.runtime, options.threads)?;
        Ok(Self {
            encoder: load(&options.model_dir.join("encoder.onnx"))?,
            decoder: load(&options.model_dir.join("decoder.onnx"))?,
            vocabulary: Vocabulary::load(&options.model_dir.join("tokenizer.json"))?,
            model: options.model,
            shape: shape(options.model),
        })
    }

    fn encode(&mut self, audio: &[f32]) -> Result<DynValue> {
        let bands = self.shape.mel_bands;
        let mel = features::speech_mel(audio, bands)?;
        let shape = [1, bands, mel.len() / bands];
        let mut results = self.encoder.run(ort::inputs![
            "input_features" => TensorRef::from_array_view((shape, mel.as_slice()))?
        ])?;
        results
            .remove("last_hidden_state")
            .context("resposta inesperada do modelo de letra")
    }

    fn detect(&mut self, windows: &[DynValue]) -> Result<Language> {
        let mut totals = [0.0f32; Language::ALL.len()];
        for hidden in windows {
            let (scores, _) = self.step(&[tokens::START], hidden, None)?;
            let chosen = Language::ALL.map(|l| scores[tokens::language(l) as usize]);
            let sum: f32 = chosen.iter().map(|score| score.exp()).sum();
            for (total, score) in totals.iter_mut().zip(chosen) {
                *total += score - sum.ln();
            }
        }
        let best = (0..totals.len()).max_by(|a, b| totals[*a].total_cmp(&totals[*b]));
        Ok(Language::ALL[best.unwrap_or(0)])
    }

    /// Transcreve um trecho. Se o modelo se perder repetindo, tenta de novo em duas metades.
    fn window(
        &mut self,
        audio: &[f32],
        voice: &Voice,
        window: &Range<usize>,
        hidden: &DynValue,
        language: Language,
        lines: &mut Vec<Line>,
    ) -> Result<()> {
        let mut chosen = self.decode(hidden, language)?;
        if let Some(valid) = tokens::before_loop(&chosen) {
            if window.len() >= SMALLEST_SPLIT {
                for half in voice.halves(window) {
                    let hidden = self.encode(&audio[half.clone()])?;
                    self.window(audio, voice, &half, &hidden, language, lines)?;
                }
                return Ok(());
            }
            chosen.truncate(valid);
        }
        let offset = window.start as f64 / RATE as f64;
        let length = window.len() as f64 / RATE as f64;
        let found = Rules::new(self.model).lines(&chosen, &self.vocabulary, length);
        lines.extend(found.into_iter().map(|(start, end, text)| Line {
            start: offset + start,
            end: offset + end,
            text,
        }));
        Ok(())
    }

    fn decode(&mut self, hidden: &DynValue, language: Language) -> Result<Vec<usize>> {
        let rules = Rules::new(self.model);
        let prompt = [
            tokens::START,
            tokens::language(language),
            tokens::transcribe(self.model),
        ];
        let mut chosen = Vec::new();
        let (mut scores, mut memory) = self.step(&prompt, hidden, None)?;
        while chosen.len() < MOST_TOKENS
            && let Some(token) = rules.next(&scores, &chosen)
        {
            chosen.push(token);
            if tokens::before_loop(&chosen).is_some() {
                break;
            }
            (scores, memory) = self.step(&[token as i64], hidden, Some(memory))?;
        }
        Ok(chosen)
    }

    /// Pontua o que pode vir depois de `ids`.
    fn step(
        &mut self,
        ids: &[i64],
        hidden: &DynValue,
        memory: Option<Memory>,
    ) -> Result<(Vec<f32>, Memory)> {
        let first = memory.is_none();
        let mut memory = match memory {
            Some(memory) => memory,
            None => self.blank()?,
        };
        let mut inputs: Vec<(Cow<str>, SessionInputValue)> = vec![
            (
                "input_ids".into(),
                TensorRef::from_array_view(([1, ids.len()], ids))?.into(),
            ),
            ("encoder_hidden_states".into(), hidden.into()),
            (
                "use_cache_branch".into(),
                Tensor::from_array(([1], vec![!first]))?.into(),
            ),
        ];
        for (name, value) in &memory {
            inputs.push((format!("past_key_values.{name}").into(), value.into()));
        }
        let mut results = self.decoder.run(inputs)?;
        let (shape, values) = results["logits"].try_extract_tensor::<f32>()?;
        let scores = values[values.len() - shape[2] as usize..].to_vec();
        for (name, value) in &mut memory {
            // A parte que vem do áudio só é calculada na primeira vez.
            if first || name.contains("decoder") {
                *value = results
                    .remove(format!("present.{name}"))
                    .context("resposta inesperada do modelo de letra")?;
            }
        }
        Ok((scores, memory))
    }

    fn blank(&self) -> Result<Memory> {
        let Shape {
            layers,
            heads,
            head_size,
            ..
        } = self.shape;
        let mut memory = Memory::new();
        for layer in 0..layers {
            for part in [
                "decoder.key",
                "decoder.value",
                "encoder.key",
                "encoder.value",
            ] {
                let empty = Tensor::<f32>::new(
                    &ort::memory::Allocator::default(),
                    [1, heads, 0, head_size],
                )?;
                memory.push((format!("{layer}.{part}"), empty.into_dyn()));
            }
        }
        Ok(memory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invented_lines_are_dropped() {
        assert!(is_lyric("Música é vida"));
        assert!(!is_lyric("Música."));
        assert!(!is_lyric("Legendas pela comunidade Amara.org"));
        assert!(!is_lyric(" ... "));
    }
}
