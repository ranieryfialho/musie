use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError, TryLockError};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use musie_domain::{
    Analysis, AnalysisRequest, Language, Line, Lyrics, Mix, Model, SAMPLE_RATE, SeparationRequest,
    Stem, StemFormat, Transcriber, TranscriptionRequest, WorkerEvent,
};
use musie_model::Package;
use musie_store::{Item, Playlist, Song, Store};
use serde::{Deserialize, Serialize};

use crate::separation::{Outcome, analyze, separate, transcribe};

/// Faixas refeitas, à espera de substituir as atuais.
const NEW: &str = "nova";
/// Faixas substituídas, à espera de serem apagadas.
const OLD: &str = "antiga";

/// Modelos excluídos, à espera de serem apagados.
const DISCARDED: &str = "excluido";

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

/// Como separar uma música.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub model: Model,
    /// Põe a guitarra e o teclado em faixas próprias.
    pub split: bool,
}

pub enum Imported {
    Added(Song),
    AlreadyThere(Song),
    Cancelled,
}

type Replacing = Box<dyn Fn(&str) + Send + Sync>;

pub struct Library {
    root: PathBuf,
    store: Mutex<Store>,
    installing: Mutex<()>,
    analyzing: Mutex<()>,
    graphics: OnceLock<Option<String>>,
    /// Chamada antes de trocar as faixas de uma música.
    replacing: OnceLock<Replacing>,
    /// Uma separação ou transcrição por vez: cada uma usa toda a CPU e alguns GB.
    working: Mutex<()>,
}

impl Library {
    pub fn open(root: &Path) -> Result<Self> {
        fs::create_dir_all(root.join("songs"))
            .with_context(|| format!("não foi possível criar {}", root.display()))?;
        recover(&root.join("songs"))?;
        clear_discarded(&root.join("models"));
        let store = Mutex::new(Store::open(&root.join("library.db"))?);
        Ok(Self {
            root: root.to_owned(),
            store,
            installing: Mutex::new(()),
            analyzing: Mutex::new(()),
            graphics: OnceLock::new(),
            replacing: OnceLock::new(),
            working: Mutex::new(()),
        })
    }

    /// Registra quem precisa soltar os arquivos de uma música antes da troca das faixas.
    pub fn before_replacing(&self, action: impl Fn(&str) + Send + Sync + 'static) {
        let _ = self.replacing.set(Box::new(action));
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn model_path(&self, package: Package) -> PathBuf {
        self.root.join("models").join(package.file_name())
    }

    /// Nome da placa de vídeo deste computador.
    pub fn graphics_card(&self) -> Option<&str> {
        self.graphics
            .get_or_init(|| Package::GRAPHICS.and_then(|_| crate::graphics::detect()))
            .as_deref()
    }

    /// O que é preciso baixar neste computador para usar o aplicativo.
    pub fn essential(&self) -> Vec<Package> {
        let graphics = Package::GRAPHICS.filter(|_| self.graphics_card().is_some());
        Package::ESSENTIAL.into_iter().chain(graphics).collect()
    }

    /// Componente da placa de vídeo, se houver placa e ele já tiver sido baixado.
    pub fn graphics_library(&self) -> Option<PathBuf> {
        let package = Package::GRAPHICS.filter(|package| self.installed(*package))?;
        self.graphics_card()?;
        Some(self.model_path(package).join(musie_model::GRAPHICS_LIBRARY))
    }

    pub fn installed(&self, package: Package) -> bool {
        self.model_path(package).exists()
    }

    /// Espaço ocupado por um modelo; `None` se não estiver instalado.
    pub fn disk_usage(&self, package: Package) -> Option<u64> {
        disk_usage(&self.model_path(package)).ok()
    }

    /// Apaga um modelo. Falha se algum estiver sendo baixado ou usado.
    pub fn remove_model(&self, package: Package) -> Result<()> {
        let idle = |lock| match lock {
            Err(TryLockError::WouldBlock) => None,
            Err(TryLockError::Poisoned(error)) => Some(error.into_inner()),
            Ok(guard) => Some(guard),
        };
        let _guards = [&self.installing, &self.working, &self.analyzing]
            .into_iter()
            .map(|lock| idle(lock.try_lock()))
            .collect::<Option<Vec<_>>>()
            .context("os modelos estão em uso agora. Espere a tarefa terminar e tente de novo")?;
        let path = self.model_path(package);
        // O que sobrou de um download interrompido também ocupa espaço.
        let _ = erase(&path.with_extension("parcial"));
        if !path.exists() {
            return Ok(());
        }
        // Mudar o nome antes evita que uma pasta apagada pela metade pareça instalada.
        let discarded = path.with_extension(DISCARDED);
        erase(&discarded)?;
        insist(|| fs::rename(&path, &discarded)).context("não foi possível excluir o modelo")?;
        // Se falhar, apaga na próxima abertura.
        let _ = insist(|| erase(&discarded));
        Ok(())
    }

    /// Baixa e instala os modelos que faltarem, um por vez. Os que terminarem ficam,
    /// mesmo se um seguinte falhar. Pedidos simultâneos esperam o primeiro terminar.
    /// Um erro devolvido por `progress` interrompe.
    pub fn install(
        &self,
        packages: &[Package],
        mut progress: impl FnMut(f64) -> Result<()>,
    ) -> Result<()> {
        let _installing = self
            .installing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let missing: Vec<_> = packages
            .iter()
            .filter(|package| !self.installed(**package))
            .collect();
        let total: u64 = missing.iter().map(|package| package.bytes()).sum();
        let mut done = 0;
        for package in missing {
            musie_model::install(*package, &self.model_path(*package), |share| {
                progress((done as f64 + share * package.bytes() as f64) / total as f64)
            })?;
            done += package.bytes();
        }
        Ok(())
    }

    pub fn songs(&self) -> Result<Vec<Song>> {
        let songs = self.store().songs()?;
        Ok(songs.into_iter().map(|song| self.described(song)).collect())
    }

    pub fn song(&self, id: &str) -> Result<Song> {
        self.store()
            .song(id)?
            .map(|song| self.described(song))
            .context("música não encontrada na biblioteca")
    }

    pub fn song_from(&self, source: &str) -> Result<Option<Song>> {
        let song = self.store().song_from(source)?;
        Ok(song.map(|song| self.described(song)))
    }

    pub fn playlists(&self) -> Result<Vec<Playlist>> {
        self.store().playlists()
    }

    pub fn add_playlist(&self, name: &str, items: &[Item]) -> Result<i64> {
        ensure!(!items.is_empty(), "escolha pelo menos uma música");
        self.store().add_playlist(playlist_name(name)?, items)
    }

    pub fn rename_playlist(&self, id: i64, name: &str) -> Result<()> {
        self.store().rename_playlist(id, playlist_name(name)?)
    }

    /// Com `songs`, apaga também as músicas que não estão em outra playlist.
    pub fn remove_playlist(&self, id: i64, songs: bool) -> Result<()> {
        if songs {
            let exclusive = self.store().exclusive_songs(id)?;
            for song in exclusive {
                self.remove(&song)?;
            }
        }
        self.store().remove_playlist(id)
    }

    /// Itens que ainda não viraram músicas da biblioteca.
    pub fn pending_items(&self, playlist: i64) -> Result<Vec<Item>> {
        let mut items = self.store().items(playlist)?;
        items.retain(|item| item.song.is_none());
        Ok(items)
    }

    pub fn set_item_song(&self, item: i64, song: &str) -> Result<()> {
        self.store().set_item_song(item, song)
    }

    pub fn remove_item(&self, item: i64) -> Result<()> {
        self.store().remove_item(item)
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
        let mix = self.store().mix(id)?;
        Ok(mix.with_stems(self.stems(id).into_iter().map(|(stem, _)| stem)))
    }

    pub fn save_mix(&self, id: &str, mix: &Mix) -> Result<()> {
        self.store().save_mix(id, mix)
    }

    /// Batidas e acordes; `None` se a música ainda não foi analisada.
    pub fn analysis(&self, id: &str) -> Result<Option<Analysis>> {
        self.store().analysis(id)
    }

    /// Reconhece batidas e acordes, uma única vez por música. Pedidos simultâneos
    /// esperam. Devolve `None` se for cancelado.
    pub fn analyze(
        &self,
        id: &str,
        tools: &Tools,
        cancelled: &AtomicBool,
    ) -> Result<Option<Analysis>> {
        let _analyzing = self
            .analyzing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(analysis) = self.analysis(id)? {
            return Ok(Some(analysis));
        }
        let stems = self.stems(&self.song(id)?.id);
        ensure!(
            self.installed(Package::Beats) && self.installed(Package::Chords),
            "os modelos de batidas e acordes ainda não foram instalados"
        );
        let request = AnalysisRequest {
            stems: stems.into_iter().map(|(_, path)| path).collect(),
            beats_model: self.model_path(Package::Beats),
            chords_model: self.model_path(Package::Chords),
            runtime: tools.runtime.clone(),
            threads: 0,
        };
        let analysis = analyze(&tools.worker, request, cancelled)?;
        if let Some(analysis) = &analysis {
            self.store().save_analysis(id, analysis)?;
        }
        Ok(analysis)
    }

    /// `None` se a letra ainda não foi reconhecida.
    pub fn lyrics(&self, id: &str) -> Result<Option<Lyrics>> {
        self.store().lyrics(id)
    }

    /// Guarda a letra corrigida pelo usuário. Linhas sem texto saem.
    pub fn save_lyrics(&self, id: &str, mut lyrics: Lyrics) -> Result<Lyrics> {
        for Line { text, .. } in &mut lyrics.lines {
            *text = text.trim().to_owned();
        }
        lyrics.lines.retain(|line| !line.text.is_empty());
        self.store().save_lyrics(id, &lyrics)?;
        Ok(lyrics)
    }

    /// Reconhece a letra e substitui a que houver. Devolve `None` se for cancelado.
    pub fn transcribe(
        &self,
        id: &str,
        model: Transcriber,
        language: Option<Language>,
        tools: &Tools,
        cancelled: &AtomicBool,
        progress: impl FnMut(f64),
    ) -> Result<Option<Lyrics>> {
        let package = Package::Lyrics(model);
        ensure!(
            self.installed(package),
            "o modelo de letra ainda não foi instalado"
        );
        let vocals = self.stem_path(&self.song(id)?.id, Stem::Vocals);
        let request = TranscriptionRequest {
            vocals,
            model,
            model_dir: self.model_path(package),
            language,
            runtime: tools.runtime.clone(),
            threads: 0,
        };
        let Some(_working) = self.wait_turn(cancelled) else {
            return Ok(None);
        };
        let lyrics = transcribe(&tools.worker, request, cancelled, progress)?;
        if let Some(lyrics) = &lyrics {
            self.store().save_lyrics(id, lyrics)?;
        }
        Ok(lyrics)
    }

    /// Espera a tarefa pesada em andamento terminar. `None` se for cancelado.
    fn wait_turn(&self, cancelled: &AtomicBool) -> Option<MutexGuard<'_, ()>> {
        loop {
            if cancelled.load(Ordering::Relaxed) {
                return None;
            }
            match self.working.try_lock() {
                Ok(guard) => return Some(guard),
                Err(TryLockError::Poisoned(error)) => return Some(error.into_inner()),
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    fn stem_path(&self, id: &str, stem: Stem) -> PathBuf {
        track(&self.song_dir(id), stem)
    }

    pub fn stems(&self, id: &str) -> Vec<(Stem, PathBuf)> {
        let stems: &[Stem] = if self.stem_path(id, Stem::Guitar).is_file() {
            &Stem::ALL
        } else {
            &Stem::BASIC
        };
        stems
            .iter()
            .map(|stem| (*stem, self.stem_path(id, *stem)))
            .collect()
    }

    /// Formas de onda concatenadas na ordem de `stems`, todas do mesmo tamanho.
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
        match insist(|| fs::remove_dir_all(self.song_dir(&song.id))) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    /// Separa e guarda uma música. O mesmo arquivo só é processado de novo se faltar algo
    /// do que `plan` pede; nesse caso, as faixas são trocadas e os ajustes ficam.
    pub fn import(
        &self,
        input: &Path,
        origin: Option<&Origin>,
        plan: Plan,
        tools: &Tools,
        cancelled: &AtomicBool,
        mut on_event: impl FnMut(Model, &WorkerEvent),
    ) -> Result<Imported> {
        let Plan { model, mut split } = plan;
        let mut hasher = blake3::Hasher::new();
        let file = fs::File::open(input)
            .with_context(|| format!("não foi possível abrir {}", input.display()))?;
        hasher.update_reader(file)?;
        // O prefixo vem da primeira versão, que só tinha esse modelo.
        let id = format!("htdemucs-{}", &hasher.finalize().to_hex()[..32]);
        let mut existing = self.store().song(&id)?.map(|song| self.described(song));
        if let (None, Some(origin)) = (&existing, origin) {
            existing = self.song_from(&origin.source)?;
        }
        if let Some(song) = &existing {
            if quality(song) >= Some(model) {
                return self.complete(song, split, tools, cancelled, on_event);
            }
            split |= song.split;
        }
        self.require(model)?;
        if split {
            self.require(Model::Instruments)?;
        }

        let id = existing.as_ref().map_or(id, |song| song.id.clone());
        let Some(_working) = self.wait_turn(cancelled) else {
            return Ok(Imported::Cancelled);
        };
        let new = NewTracks::create(self.song_dir(&id).with_extension(NEW))?;
        let mut run = |input: &Path, model| {
            let request = self.request(input, &new.0, model, tools);
            separate(&tools.worker, &request, cancelled, |event| {
                on_event(model, event);
            })
        };
        let Outcome::Finished { frames, .. } = run(input, model)? else {
            return Ok(Imported::Cancelled);
        };
        if split && let Outcome::Cancelled = run(&track(&new.0, Stem::Other), Model::Instruments)? {
            return Ok(Imported::Cancelled);
        }
        self.swap(&id, &new)?;
        if let Some(mut song) = existing {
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
            split,
        };
        self.store().add(&song, source.as_deref())?;
        Ok(Imported::Added(song))
    }

    /// Põe a guitarra e o teclado em faixas próprias, se `split` pedir e ainda não estiverem.
    /// Usa a faixa "outros", então dispensa o áudio original.
    pub fn complete(
        &self,
        song: &Song,
        split: bool,
        tools: &Tools,
        cancelled: &AtomicBool,
        mut on_event: impl FnMut(Model, &WorkerEvent),
    ) -> Result<Imported> {
        if !split || song.split {
            return Ok(Imported::AlreadyThere(song.clone()));
        }
        let model = Model::Instruments;
        self.require(model)?;
        let Some(_working) = self.wait_turn(cancelled) else {
            return Ok(Imported::Cancelled);
        };
        let current = self.song_dir(&song.id);
        let new = NewTracks::create(current.with_extension(NEW))?;
        for stem in [Stem::Vocals, Stem::Drums, Stem::Bass] {
            let from = track(&current, stem);
            for extension in ["wav", "peaks"] {
                let from = from.with_extension(extension);
                let to = track(&new.0, stem).with_extension(extension);
                fs::hard_link(&from, &to)
                    .or_else(|_| fs::copy(&from, &to).map(|_| ()))
                    .context("não foi possível copiar as faixas")?;
            }
        }
        let request = self.request(&track(&current, Stem::Other), &new.0, model, tools);
        let outcome = separate(&tools.worker, &request, cancelled, |event| {
            on_event(model, event);
        })?;
        if let Outcome::Cancelled = outcome {
            return Ok(Imported::Cancelled);
        }
        self.swap(&song.id, &new)?;
        Ok(Imported::Added(Song {
            split: true,
            ..song.clone()
        }))
    }

    fn require(&self, model: Model) -> Result<()> {
        ensure!(
            self.installed(Package::Separation(model)),
            match model {
                Model::Instruments => "o modelo de guitarra e teclado ainda não foi instalado",
                _ => "o modelo de separação ainda não foi instalado",
            }
        );
        Ok(())
    }

    fn request(
        &self,
        input: &Path,
        output_dir: &Path,
        model: Model,
        tools: &Tools,
    ) -> SeparationRequest {
        SeparationRequest {
            input: input.to_owned(),
            output_dir: output_dir.to_owned(),
            model,
            model_path: self.model_path(Package::Separation(model)),
            runtime: tools.runtime.clone(),
            threads: 0,
            graphics: self.graphics_library(),
            format: StemFormat::Library,
        }
    }

    /// Troca as faixas de uma música pelas novas.
    fn swap(&self, id: &str, new: &NewTracks) -> Result<()> {
        let current = self.song_dir(id);
        let old = current.with_extension(OLD);
        if current.exists() {
            if let Some(action) = self.replacing.get() {
                action(id);
            }
            insist(|| fs::rename(&current, &old))?;
        }
        insist(|| fs::rename(&new.0, &current))?;
        let _ = fs::remove_dir_all(&old);
        Ok(())
    }

    /// Completa o que o banco não sabe.
    fn described(&self, song: Song) -> Song {
        Song {
            split: self.stem_path(&song.id, Stem::Guitar).is_file(),
            ..song
        }
    }

    fn song_dir(&self, id: &str) -> PathBuf {
        self.root.join("songs").join(id)
    }
}

/// Pasta de faixas ainda incompletas, apagada se a separação não terminar.
struct NewTracks(PathBuf);

impl NewTracks {
    fn create(path: PathBuf) -> Result<Self> {
        erase(&path)?;
        fs::create_dir(&path)
            .with_context(|| format!("não foi possível criar {}", path.display()))?;
        Ok(Self(path))
    }
}

impl Drop for NewTracks {
    fn drop(&mut self) {
        // Depois da troca, a pasta já tem outro nome.
        let _ = erase(&self.0);
    }
}

fn track(dir: &Path, stem: Stem) -> PathBuf {
    dir.join(format!("{}.wav", stem.file_stem()))
}

fn playlist_name(name: &str) -> Result<&str> {
    let name = name.trim();
    ensure!(!name.is_empty(), "dê um nome à playlist");
    Ok(name)
}

fn disk_usage(path: &Path) -> io::Result<u64> {
    let metadata = fs::metadata(path)?;
    if !metadata.is_dir() {
        return Ok(metadata.len());
    }
    fs::read_dir(path)?
        .map(|entry| disk_usage(&entry?.path()))
        .sum()
}

/// Apaga um arquivo ou uma pasta, se existir.
fn erase(path: &Path) -> io::Result<()> {
    let result = if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    match result {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Termina de apagar os modelos excluídos que ainda estavam abertos.
fn clear_discarded(models: &Path) {
    // Modelo de acordes usado até a versão 0.3.0.
    let _ = fs::remove_file(models.join("chords.onnx"));
    let Ok(entries) = fs::read_dir(models) else {
        return;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.extension().is_some_and(|name| name == DISCARDED) {
            let _ = erase(&path);
        }
    }
}

/// Repete por alguns segundos se o arquivo estiver em uso, o que no Windows impede
/// mudar o nome ou apagar.
fn insist<T>(action: impl Fn() -> io::Result<T>) -> io::Result<T> {
    for _ in 0..30 {
        match action() {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                std::thread::sleep(Duration::from_millis(100));
            }
            result => return result,
        }
    }
    action()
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
    fn a_removed_model_frees_its_space() {
        let root = std::env::temp_dir().join(format!("musie-models-{}", std::process::id()));
        let library = Library::open(&root).unwrap();
        let (file, folder) = (Package::Beats, Package::Lyrics(Transcriber::Small));
        fs::create_dir_all(library.model_path(folder)).unwrap();
        fs::write(library.model_path(folder).join("a"), "123").unwrap();
        fs::write(library.model_path(folder).join("b"), "45").unwrap();
        fs::write(library.model_path(file), "1234").unwrap();
        fs::write(root.join("models/chords.excluido"), "resto").unwrap();
        assert_eq!(library.disk_usage(folder), Some(5));
        assert_eq!(library.disk_usage(file), Some(4));

        let working = library.working.lock().unwrap();
        assert!(library.remove_model(file).is_err());
        assert!(library.installed(file));
        drop(working);

        library.remove_model(file).unwrap();
        library.remove_model(folder).unwrap();
        library.remove_model(folder).unwrap();
        assert_eq!(library.disk_usage(file), None);
        assert!(!library.installed(folder));
        drop(library);
        drop(Library::open(&root).unwrap());
        let left = fs::read_dir(root.join("models")).unwrap().count();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(left, 0);
    }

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
