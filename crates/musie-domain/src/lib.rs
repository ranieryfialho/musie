use std::path::PathBuf;

use serde::{Deserialize, Serialize};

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
    pub const fn file_stem(self) -> &'static str {
        match self {
            Self::Vocals => "voz",
            Self::Drums => "bateria",
            Self::Bass => "baixo",
            Self::Other => "outros",
        }
    }
}

/// Pedido enviado ao worker, em uma linha JSON pelo stdin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeparationRequest {
    pub input: PathBuf,
    pub output_dir: PathBuf,
    pub model: PathBuf,
    pub runtime: PathBuf,
    pub threads: usize,
}

/// Eventos emitidos pelo worker, um JSON por linha no stdout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkerEvent {
    Decoding,
    LoadingModel,
    Separating { completed: usize, total: usize },
    Writing,
    Finished { stems: Vec<StemFile> },
    Failed { message: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StemFile {
    pub stem: Stem,
    pub path: PathBuf,
}
