mod mix;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub use mix::{LoopRegion, MAX_GAIN, Mix, SEMITONE_RANGE, SPEED_RANGE, Track};

pub const SAMPLE_RATE: u32 = 44_100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stem {
    Vocals,
    Drums,
    Bass,
    Other,
}

impl Stem {
    pub const ALL: [Self; 4] = [Self::Vocals, Self::Drums, Self::Bass, Self::Other];

    pub const fn file_stem(self) -> &'static str {
        match self {
            Self::Vocals => "voz",
            Self::Drums => "bateria",
            Self::Bass => "baixo",
            Self::Other => "outros",
        }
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
pub struct SeparationRequest {
    pub input: PathBuf,
    pub output_dir: PathBuf,
    pub model: PathBuf,
    pub runtime: PathBuf,
    pub threads: usize,
    pub format: StemFormat,
}

/// Eventos emitidos pelo worker, um JSON por linha no stdout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkerEvent {
    Decoding,
    LoadingModel,
    Separating { completed: usize, total: usize },
    Writing,
    Finished { stems: Vec<StemFile>, frames: u64 },
    Failed { message: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StemFile {
    pub stem: Stem,
    pub path: PathBuf,
}
