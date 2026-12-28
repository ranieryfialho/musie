use serde::{Deserialize, Serialize};

/// Letra de uma música, uma linha por frase cantada.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lyrics {
    pub language: Language,
    pub model: Transcriber,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// Em segundos.
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// Modelo de letra, do mais rápido ao de maior qualidade.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Transcriber {
    #[serde(rename = "whisper-small")]
    Small,
    #[serde(rename = "whisper-turbo")]
    Turbo,
}

/// Idiomas oferecidos. O reconhecimento automático também só escolhe entre eles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Pt,
    En,
    Es,
    Fr,
    It,
    De,
    Ja,
    Ko,
}

impl Language {
    pub const ALL: [Self; 8] = [
        Self::Pt,
        Self::En,
        Self::Es,
        Self::Fr,
        Self::It,
        Self::De,
        Self::Ja,
        Self::Ko,
    ];
}
