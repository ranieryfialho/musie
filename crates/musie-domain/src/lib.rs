mod analysis;
mod effects;
mod lyrics;
mod mix;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub use analysis::{Analysis, Beat, Chord, Click, ClickRate, Key, Quality, clicks};
pub use effects::{Amount, ECHO_RANGE, EQUALIZER_RANGE, Echo, Effects, Equalizer};
pub use lyrics::{Language, Line, Lyrics, Transcriber};
pub use mix::{LoopRegion, MAX_GAIN, Metronome, Mix, SEMITONE_RANGE, SPEED_RANGE, Track};

pub const SAMPLE_RATE: u32 = 44_100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stem {
    Vocals,
    Drums,
    Bass,
    Guitar,
    Piano,
    Other,
}

impl Stem {
    /// Faixas de toda música, na ordem em que aparecem.
    pub const BASIC: [Self; 4] = [Self::Vocals, Self::Drums, Self::Bass, Self::Other];
    /// Faixas de uma música com guitarra e teclado à parte.
    pub const ALL: [Self; 6] = [
        Self::Vocals,
        Self::Drums,
        Self::Bass,
        Self::Guitar,
        Self::Piano,
        Self::Other,
    ];

    pub const fn file_stem(self) -> &'static str {
        match self {
            Self::Vocals => "voz",
            Self::Drums => "bateria",
            Self::Bass => "baixo",
            Self::Guitar => "guitarra",
            Self::Piano => "teclado",
            Self::Other => "outros",
        }
    }
}

/// Modelo de separação, do mais rápido ao de maior qualidade.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Model {
    #[serde(rename = "htdemucs")]
    Htdemucs,
    #[serde(rename = "scnet-xl")]
    ScnetXl,
    /// Tira a guitarra e o teclado da faixa `Stem::Other`, depois de um dos outros.
    #[serde(rename = "htdemucs-6s")]
    Instruments,
}

impl Model {
    /// Os que separam a música inteira.
    pub const ALL: [Self; 2] = [Self::Htdemucs, Self::ScnetXl];

    /// Nome usado em arquivos e na biblioteca.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Htdemucs => "htdemucs",
            Self::ScnetXl => "scnet-xl",
            Self::Instruments => "htdemucs-6s",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|model| model.name() == name)
    }
}

/// Como o worker grava as faixas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StemFormat {
    /// WAV de 32 bits, para o usuário.
    Export,
    /// WAV compacto e formas de onda, para a biblioteca do aplicativo.
    Library,
}

/// Pedido enviado ao worker, em uma linha JSON pelo stdin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkerRequest {
    Separate(SeparationRequest),
    Analyze(AnalysisRequest),
    Transcribe(TranscriptionRequest),
}

/// Reconhecimento da letra na faixa de voz.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptionRequest {
    pub vocals: PathBuf,
    pub model: Transcriber,
    pub model_dir: PathBuf,
    /// Ausente para reconhecer o idioma.
    pub language: Option<Language>,
    pub runtime: PathBuf,
    pub threads: usize,
}

/// Análise de batidas e acordes da soma das faixas.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalysisRequest {
    pub stems: Vec<PathBuf>,
    pub beats_model: PathBuf,
    pub chords_model: PathBuf,
    pub runtime: PathBuf,
    pub threads: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeparationRequest {
    pub input: PathBuf,
    pub output_dir: PathBuf,
    pub model: Model,
    pub model_path: PathBuf,
    pub runtime: PathBuf,
    pub threads: usize,
    /// Componente da placa de vídeo. Ausente para usar só o processador.
    pub graphics: Option<PathBuf>,
    pub format: StemFormat,
}

/// Onde a separação está sendo feita.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Processor,
    /// Comparando a placa de vídeo com o processador.
    Testing,
    Graphics,
    /// No processador, porque a placa não serviu.
    Refused(Refusal),
}

/// Por que a placa de vídeo não foi usada.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    Memory,
    Slower,
    Wrong,
    Failed,
}

impl Place {
    /// Etapa mostrada ao usuário.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Processor => "Separando as faixas",
            Self::Testing => "Testando a placa de vídeo",
            Self::Graphics => "Separando na placa de vídeo",
            Self::Refused(Refusal::Memory) => {
                "Separando no processador: faltou memória na placa de vídeo"
            }
            Self::Refused(Refusal::Slower) => {
                "Separando no processador, que foi mais rápido que a placa de vídeo"
            }
            Self::Refused(Refusal::Wrong) => {
                "Separando no processador: a placa de vídeo ainda não é compatível"
            }
            Self::Refused(Refusal::Failed) => "Separando no processador: a placa de vídeo falhou",
        }
    }
}

/// Eventos emitidos pelo worker, um JSON por linha no stdout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkerEvent {
    Decoding,
    LoadingModel,
    Separating {
        completed: usize,
        total: usize,
        place: Place,
    },
    Writing,
    Finished {
        stems: Vec<StemFile>,
        frames: u64,
    },
    Analyzed {
        analysis: Analysis,
    },
    Transcribing {
        completed: usize,
        total: usize,
    },
    Transcribed {
        lyrics: Lyrics,
    },
    Failed {
        message: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StemFile {
    pub stem: Stem,
    pub path: PathBuf,
}
