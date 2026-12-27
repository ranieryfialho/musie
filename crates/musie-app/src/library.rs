use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result, ensure};
use musie_domain::{Mix, Model, SAMPLE_RATE, SeparationRequest, Stem, StemFormat, WorkerEvent};
use musie_store::{Song, Store};

use crate::separation::{Outcome, separate};

/// Faixas refeitas, à espera de substituir as atuais.
const NEW: &str = "nova";
/// Faixas substituídas, à espera de serem apagadas.
const OLD: &str = "antiga";

/// Arquivos externos de que a separação precisa.
#[derive(Clone, Debug)]
pub struct Tools {
    pub worker: PathBuf,
    pub runtime: PathBuf,
}

/// De onde veio um arquivo baixado de um link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    /// Identificador estável, como `youtube:ID`.
    pub source: String,
    pub title: String,
    pub artist: Option<String>,
}

pub enum Imported {
    Added(Song),
    AlreadyThere(Song),
    Cancelled,
}

pub struct Library {
    root: PathBuf,
    store: Mutex<Store>,
    installing: Mutex<()>,
}

impl Library {
    pub fn open(root: &Path) -> Result<Self> {
        fs::create_dir_all(root.join("songs"))
            .with_context(|| format!("não foi possível criar {}", root.display()))?;
        recover(&root.join("songs"))?;
        let store = Mutex::new(Store::open(&root.join("library.db"))?);
        Ok(Self {
            root: root.to_owned(),
            store,
            installing: Mutex::new(()),
        })
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn model_path(&self, model: Model) -> PathBuf {
        self.root
            .join("models")
            .join(format!("{}.onnx", model.name()))
    }

    /// Baixa e instala o modelo, se ainda não estiver instalado. Pedidos simultâneos
    /// esperam o primeiro terminar. Um erro devolvido por `progress` interrompe.
    pub fn install_model(
        &self,
        model: Model,
        progress: impl FnMut(f64) -> Result<()>,
    ) -> Result<()> {
        let _installing = self
            .installing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if self.model_path(model).is_file() {
            return Ok(());
        }
        musie_model::install(model, &self.model_path(model), progress)
    }

    pub fn songs(&self) -> Result<Vec<Song>> {
        self.store().songs()
    }

    pub fn song(&self, id: &str) -> Result<Song> {
        self.store()
            .song(id)?
            .context("música não encontrada na biblioteca")
    }

    pub fn song_from(&self, source: &str) -> Result<Option<Song>> {
        self.store().song_from(source)
    }

    /// De onde a música veio: `youtube:ID` ou `file:/caminho`.
    pub fn source(&self, id: &str) -> Result<Option<String>> {
        self.store().source(id)
    }

    /// Pasta dos componentes usados na importação por links.
    pub fn link_tools_dir(&self) -> PathBuf {
        self.root.join("tools")
    }

    pub fn mix(&self, id: &str) -> Result<Mix> {
        self.store().mix(id)
    }

    pub fn save_mix(&self, id: &str, mix: &Mix) -> Result<()> {
        self.store().save_mix(id, mix)
    }

    pub fn stems(&self, id: &str) -> Vec<(Stem, PathBuf)> {
        let dir = self.song_dir(id);
        Stem::ALL
            .map(|stem| (stem, dir.join(format!("{}.wav", stem.file_stem()))))
            .to_vec()
    }

    /// Formas de onda concatenadas na ordem de `Stem::ALL`, todas do mesmo tamanho.
    pub fn peaks(&self, id: &str) -> Result<Vec<u8>> {
        let mut all = Vec::new();
        for (_, path) in self.stems(&self.song(id)?.id) {
            all.extend(fs::read(path.with_extension("peaks"))?);
        }
        Ok(all)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        // O id vem do banco, então a pasta apagada é sempre a de uma música.
        let song = self.song(id)?;
        self.store().remove(&song.id)?;
        match fs::remove_dir_all(self.song_dir(&song.id)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    /// Separa e guarda uma música. O mesmo arquivo só é processado de novo se `model`
    /// for melhor que o usado antes; nesse caso, as faixas são trocadas e os ajustes ficam.
    pub fn import(
        &self,
        input: &Path,
        origin: Option<&Origin>,
        model: Model,
        tools: &Tools,
        cancelled: &AtomicBool,
        on_event: impl FnMut(&WorkerEvent),
    ) -> Result<Imported> {
        let model_path = self.model_path(model);
        ensure!(
            model_path.is_file(),
            "o modelo de separação ainda não foi instalado"
        );
        let mut hasher = blake3::Hasher::new();
        let file = fs::File::open(input)
            .with_context(|| format!("não foi possível abrir {}", input.display()))?;
        hasher.update_reader(file)?;
        // O prefixo vem da primeira versão, que só tinha esse modelo.
        let id = format!("htdemucs-{}", &hasher.finalize().to_hex()[..32]);
        let mut existing = self.store().song(&id)?;
        if let (None, Some(origin)) = (&existing, origin) {
            existing = self.song_from(&origin.source)?;
        }
        if let Some(song) = existing.take_if(|song| quality(song) >= Some(model)) {
            return Ok(Imported::AlreadyThere(song));
        }

        let output_dir = match &existing {
            Some(song) => self.song_dir(&song.id).with_extension(NEW),
            None => self.song_dir(&id),
        };
        let request = SeparationRequest {
            input: input.to_owned(),
            output_dir,
            model,
            model_path,
            runtime: tools.runtime.clone(),
            threads: 0,
            format: StemFormat::Library,
        };
        let result = separate(&tools.worker, &request, cancelled, on_event);
        let frames = match result {
            Ok(Outcome::Finished { frames, .. }) => frames,
            other => {
                // Só remove se vazia: nada incompleto chega à pasta final.
                let _ = fs::remove_dir(&request.output_dir);
                return other.map(|_| Imported::Cancelled);
            }
        };
        if let Some(mut song) = existing {
            let (current, old) = (
                self.song_dir(&song.id),
                self.song_dir(&song.id).with_extension(OLD),
            );
            fs::rename(&current, &old)?;
            fs::rename(&request.output_dir, &current)?;
            let _ = fs::remove_dir_all(&old);
            self.store().set_model(&song.id, model.name())?;
            song.model = model.name().into();
            return Ok(Imported::Added(song));
        }

        let (title, artist) = match origin {
            Some(origin) => (origin.title.clone(), origin.artist.clone()),
            None => {
                let name = input.file_stem().unwrap_or_default().to_string_lossy();
                let tags = musie_audio::tags(input);
                (tags.title.unwrap_or_else(|| name.into_owned()), tags.artist)
            }
        };
        let source = match origin {
            Some(origin) => Some(origin.source.clone()),
            None => std::path::absolute(input)?
                .to_str()
                .map(|path| format!("file:{path}")),
        };
        let song = Song {
            id,
            title,
            artist,
            duration: frames as f64 / f64::from(SAMPLE_RATE),
            model: model.name().into(),
        };
        self.store().add(&song, source.as_deref())?;
        Ok(Imported::Added(song))
    }

    fn song_dir(&self, id: &str) -> PathBuf {
        self.root.join("songs").join(id)
    }
}

/// Modelo usado nas faixas de uma música.
fn quality(song: &Song) -> Option<Model> {
    Model::from_name(&song.model)
}

/// Desfaz uma troca de faixas interrompida no meio.
fn recover(songs: &Path) -> Result<()> {
    for entry in fs::read_dir(songs)? {
        let path = entry?.path();
        let current = path.with_extension("");
        match path.extension().and_then(|extension| extension.to_str()) {
            Some(OLD) if !current.exists() => fs::rename(&path, &current)?,
            Some(OLD | NEW) => fs::remove_dir_all(&path)?,
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_interrupted_swap_is_undone() {
        let root = std::env::temp_dir().join(format!("musie-recover-{}", std::process::id()));
        for dir in ["a.antiga", "a.nova", "b", "b.antiga", "c"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        fs::write(root.join("a.antiga/voz.wav"), "x").unwrap();
        recover(&root).unwrap();
        let mut left: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        left.sort();
        let kept = root.join("a/voz.wav").is_file();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(left, ["a", "b", "c"]);
        assert!(kept);
    }
}
