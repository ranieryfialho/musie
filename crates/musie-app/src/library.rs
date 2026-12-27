use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result, ensure};
use musie_domain::{Mix, SAMPLE_RATE, SeparationRequest, Stem, StemFormat, WorkerEvent};
use musie_store::{Song, Store};

use crate::separation::{Outcome, separate};

const MODEL_NAME: &str = "htdemucs";

/// Arquivos externos de que a separação precisa.
#[derive(Clone, Debug)]
pub struct Tools {
    pub worker: PathBuf,
    pub runtime: PathBuf,
}

pub enum Imported {
    Added(Song),
    AlreadyThere(Song),
    Cancelled,
}

pub struct Library {
    root: PathBuf,
    store: Mutex<Store>,
}

impl Library {
    pub fn open(root: &Path) -> Result<Self> {
        fs::create_dir_all(root.join("songs"))
            .with_context(|| format!("não foi possível criar {}", root.display()))?;
        let store = Mutex::new(Store::open(&root.join("library.db"))?);
        Ok(Self {
            root: root.to_owned(),
            store,
        })
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn model_path(&self) -> PathBuf {
        self.root.join("models").join(format!("{MODEL_NAME}.onnx"))
    }

    /// Copia um modelo escolhido pelo usuário para a pasta do aplicativo.
    pub fn install_model(&self, source: &Path) -> Result<()> {
        ensure!(
            source.extension().is_some_and(|ext| ext == "onnx"),
            "escolha um arquivo .onnx"
        );
        let target = self.model_path();
        fs::create_dir_all(target.parent().context("pasta de modelos inválida")?)?;
        let partial = target.with_extension("parcial");
        fs::copy(source, &partial).context("não foi possível copiar o modelo")?;
        fs::rename(&partial, &target)?;
        Ok(())
    }

    pub fn songs(&self) -> Result<Vec<Song>> {
        self.store().songs()
    }

    pub fn song(&self, id: &str) -> Result<Song> {
        self.store()
            .song(id)?
            .context("música não encontrada na biblioteca")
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

    /// Separa e guarda uma música. O mesmo arquivo nunca é processado duas vezes.
    pub fn import(
        &self,
        input: &Path,
        tools: &Tools,
        cancelled: &AtomicBool,
        on_event: impl FnMut(&WorkerEvent),
    ) -> Result<Imported> {
        let model = self.model_path();
        ensure!(
            model.is_file(),
            "o modelo de separação ainda não foi instalado"
        );
        let mut hasher = blake3::Hasher::new();
        let file = fs::File::open(input)
            .with_context(|| format!("não foi possível abrir {}", input.display()))?;
        hasher.update_reader(file)?;
        let id = format!("{MODEL_NAME}-{}", &hasher.finalize().to_hex()[..32]);
        if let Some(song) = self.store().song(&id)? {
            return Ok(Imported::AlreadyThere(song));
        }

        let request = SeparationRequest {
            input: input.to_owned(),
            output_dir: self.song_dir(&id),
            model,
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
        let name = input
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let tags = musie_audio::tags(input);
        let song = Song {
            id,
            title: tags.title.unwrap_or(name),
            artist: tags.artist,
            duration: frames as f64 / f64::from(SAMPLE_RATE),
            model: MODEL_NAME.into(),
        };
        self.store().add(&song)?;
        Ok(Imported::Added(song))
    }

    fn song_dir(&self, id: &str) -> PathBuf {
        self.root.join("songs").join(id)
    }
}
