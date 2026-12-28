use std::env::consts::EXE_SUFFIX;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail, ensure};

use crate::link::valid_video_id;
use crate::process::{self, Finished};
use musie_net as web;

const YT_DLP: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
const DENO: &str = "https://github.com/denoland/deno/releases/latest/download";
/// Tamanho aproximado do que é baixado: as duas páginas publicam sempre a última versão.
pub const TOOLS_BYTES: u64 = 84_500_000;
/// Limite de músicas por playlist: são horas de separação e muitos GB.
pub const MAX_TRACKS: usize = 200;
const UPDATE_EVERY: Duration = Duration::from_hours(24 * 3);

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const ASSETS: Option<(&str, &str)> = Some(("yt-dlp_linux", "deno-x86_64-unknown-linux-gnu.zip"));
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const ASSETS: Option<(&str, &str)> =
    Some(("yt-dlp_linux_aarch64", "deno-aarch64-unknown-linux-gnu.zip"));
#[cfg(all(windows, target_arch = "x86_64"))]
const ASSETS: Option<(&str, &str)> = Some(("yt-dlp.exe", "deno-x86_64-pc-windows-msvc.zip"));
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const ASSETS: Option<(&str, &str)> = Some(("yt-dlp_macos", "deno-aarch64-apple-darwin.zip"));
#[cfg(not(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    all(target_os = "macos", target_arch = "aarch64"),
    all(windows, target_arch = "x86_64")
)))]
const ASSETS: Option<(&str, &str)> = None;

pub enum Downloaded {
    File(PathBuf),
    Cancelled,
}

/// yt-dlp e Deno (que o yt-dlp usa para ler as páginas do YouTube), guardados na
/// pasta de dados e atualizados à parte do aplicativo.
pub struct Toolbox {
    dir: PathBuf,
    /// Só uma instalação ou atualização mexe nos programas por vez.
    changing: Mutex<()>,
    /// Ocupado enquanto os programas rodam, para não serem apagados.
    using: RwLock<()>,
}

impl Toolbox {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            changing: Mutex::new(()),
            using: RwLock::new(()),
        }
    }

    fn changing(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn using(&self) -> RwLockReadGuard<'_, ()> {
        self.using.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn yt_dlp(&self) -> PathBuf {
        self.dir.join(format!("yt-dlp{EXE_SUFFIX}"))
    }

    fn deno(&self) -> PathBuf {
        self.dir.join(format!("deno{EXE_SUFFIX}"))
    }

    /// A data deste arquivo registra a última verificação de atualização.
    fn checked(&self) -> PathBuf {
        self.dir.join("verificado")
    }

    pub fn ready(&self) -> bool {
        self.yt_dlp().is_file() && self.deno().is_file()
    }

    /// Se os programas existem para este sistema.
    pub const fn available() -> bool {
        ASSETS.is_some()
    }

    /// Espaço ocupado; `None` se não estiverem instalados.
    pub fn disk_usage(&self) -> Option<u64> {
        if !self.ready() {
            return None;
        }
        let files = fs::read_dir(&self.dir).ok()?.flatten();
        Some(
            files
                .filter_map(|file| file.metadata().ok())
                .map(|file| file.len())
                .sum(),
        )
    }

    /// Apaga os programas e o que sobrou de um download interrompido. Falha se
    /// estiverem em uso.
    pub fn remove(&self) -> Result<()> {
        let (Ok(_changing), Ok(_using)) = (self.changing.try_lock(), self.using.try_write()) else {
            bail!("os links estão em uso agora. Espere a tarefa terminar e tente de novo");
        };
        match fs::remove_dir_all(&self.dir) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(error).context("não foi possível excluir")
            }
            _ => Ok(()),
        }
    }

    /// Baixa o que faltar das páginas oficiais. `progress` vai de 0 a 1 e interrompe
    /// se devolver erro.
    pub fn install(&self, mut progress: impl FnMut(f64) -> Result<()>) -> Result<()> {
        let (yt_dlp, deno) =
            ASSETS.context("importar por link ainda não funciona neste sistema")?;
        let _changing = self.changing();
        fs::create_dir_all(&self.dir)?;
        let mut done = 0u64;
        let mut advance = |count: u64| {
            done += count;
            progress((done as f64 / TOOLS_BYTES as f64).min(1.0))
        };
        if !self.yt_dlp().is_file() {
            let sums =
                web::text(&format!("{YT_DLP}/SHA2-256SUMS")).context("sem acesso ao yt-dlp")?;
            let hash =
                web::checksum(&sums, yt_dlp).context("lista de verificação do yt-dlp inválida")?;
            let partial = self.dir.join("yt-dlp.parcial");
            web::download(&format!("{YT_DLP}/{yt_dlp}"), &hash, &partial, &mut advance)?;
            publish(&partial, &self.yt_dlp())?;
            fs::write(self.checked(), "")?;
        }
        if !self.deno().is_file() {
            let sums =
                web::text(&format!("{DENO}/{deno}.sha256sum")).context("sem acesso ao Deno")?;
            let hash = web::any_checksum(&sums).context("lista de verificação do Deno inválida")?;
            let archive = self.dir.join("deno.zip");
            web::download(&format!("{DENO}/{deno}"), &hash, &archive, &mut advance)?;
            let partial = self.dir.join("deno.parcial");
            let mut zip = zip::ZipArchive::new(fs::File::open(&archive)?)?;
            std::io::copy(
                &mut zip.by_name(&format!("deno{EXE_SUFFIX}"))?,
                &mut fs::File::create(&partial)?,
            )?;
            publish(&partial, &self.deno())?;
            fs::remove_file(&archive)?;
        }
        progress(1.0)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(self.yt_dlp());
        // As bibliotecas embutidas no AppImage não servem para outros programas.
        for name in ["LD_LIBRARY_PATH", "LD_PRELOAD", "PYTHONHOME", "PYTHONPATH"] {
            command.env_remove(name);
        }
        command.args([
            "--ignore-config",
            "--no-playlist",
            "--no-cache-dir",
            "--color",
            "never",
        ]);
        command
            .arg("--js-runtimes")
            .arg(format!("deno:{}", self.deno().display()));
        command
    }

    fn update(&self, cancelled: &AtomicBool) {
        let _changing = self.changing();
        // Sem rede ou sem versão nova, segue com a atual.
        let _ = process::run(self.command().arg("--update"), cancelled, |_| {});
        let _ = fs::write(self.checked(), "");
    }

    fn update_if_old(&self, cancelled: &AtomicBool) {
        let checked = fs::metadata(self.checked()).and_then(|data| data.modified());
        let recent = checked.is_ok_and(|at| {
            SystemTime::now().duration_since(at).unwrap_or_default() < UPDATE_EVERY
        });
        if !recent {
            self.update(cancelled);
        }
    }

    /// Resultado da busca do YouTube, em JSON.
    pub(crate) fn search(&self, query: &str, count: usize) -> Result<String> {
        self.list(&format!("ytsearch{count}:{query}"))
    }

    /// Até `MAX_TRACKS` vídeos de uma playlist, em JSON.
    pub(crate) fn playlist(&self, id: &str) -> Result<String> {
        self.list(&format!("https://www.youtube.com/playlist?list={id}"))
    }

    fn list(&self, target: &str) -> Result<String> {
        let _using = self.using();
        ensure!(
            self.ready(),
            "os componentes para links ainda não foram instalados"
        );
        let never = AtomicBool::new(false);
        self.update_if_old(&never);
        let mut output = String::new();
        let mut command = self.command();
        command
            .args(["--flat-playlist", "--dump-single-json"])
            .arg("--playlist-items")
            .arg(format!("1:{MAX_TRACKS}"))
            .args(["--", target]);
        let finished = process::run(&mut command, &never, |line| output.push_str(&line))?;
        match finished {
            Some(Finished { success: true, .. }) => Ok(output),
            Some(Finished { stderr, .. }) => bail!(explain(&stderr)),
            None => bail!("busca cancelada"),
        }
    }

    /// Baixa só o áudio. Se falhar, atualiza o yt-dlp e tenta mais uma vez.
    pub fn download(
        &self,
        video: &str,
        dir: &Path,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(f64),
    ) -> Result<Downloaded> {
        let _using = self.using();
        ensure!(
            self.ready(),
            "os componentes para links ainda não foram instalados"
        );
        ensure!(valid_video_id(video), "vídeo inválido");
        self.update_if_old(cancelled);
        let mut updated = false;
        loop {
            let target = dir.join("audio.m4a");
            let mut command = self.command();
            command
                .args(["--format", "bestaudio[ext=m4a][audio_channels<=2]/bestaudio[ext=m4a]"])
                .args(["--match-filters", "!is_live", "--fixup", "never", "--force-overwrites"])
                .args(["--newline", "--progress", "--quiet", "--progress-template"])
                .arg("download:%(progress.downloaded_bytes)s %(progress.total_bytes,progress.total_bytes_estimate)s")
                .arg("--output")
                .arg(&target)
                .arg("--")
                .arg(format!("https://www.youtube.com/watch?v={video}"));
            let finished = process::run(&mut command, cancelled, |line| {
                if let Some(value) = parse_progress(&line) {
                    progress(value);
                }
            })?;
            match finished {
                None => return Ok(Downloaded::Cancelled),
                Some(Finished { success: true, .. }) => {
                    ensure!(target.is_file(), "esse vídeo é uma transmissão ao vivo");
                    return Ok(Downloaded::File(target));
                }
                Some(Finished { stderr, .. }) => {
                    let reason = explain(&stderr);
                    if updated || is_final(&stderr) {
                        bail!(reason);
                    }
                    self.update(cancelled);
                    updated = true;
                }
            }
        }
    }
}

fn publish(partial: &Path, target: &Path) -> Result<()> {
    #[cfg(unix)]
    fs::set_permissions(partial, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    Ok(fs::rename(partial, target)?)
}

fn parse_progress(line: &str) -> Option<f64> {
    let (done, total) = line.trim().split_once(' ')?;
    let (done, total): (f64, f64) = (done.parse().ok()?, total.parse().ok()?);
    (total > 0.0).then(|| (done / total).clamp(0.0, 1.0))
}

/// Falhas do próprio vídeo, que uma atualização não resolve.
const FINAL: [(&str, &str); 6] = [
    (
        "playlist does not exist",
        "essa playlist não existe ou é privada",
    ),
    ("Private video", "esse vídeo é privado"),
    (
        "confirm your age",
        "o YouTube exige login para confirmar a idade nesse vídeo",
    ),
    ("members-only", "esse vídeo é só para membros do canal"),
    ("Video unavailable", "esse vídeo não está disponível"),
    (
        "not available in your country",
        "esse vídeo não está disponível no seu país",
    ),
];

fn is_final(stderr: &str) -> bool {
    FINAL.iter().any(|(pattern, _)| stderr.contains(pattern))
}

fn explain(stderr: &str) -> String {
    if let Some((_, message)) = FINAL.iter().find(|(pattern, _)| stderr.contains(pattern)) {
        return (*message).to_owned();
    }
    if stderr.contains("not a bot") {
        return "o YouTube bloqueou o acesso desta rede por enquanto; tente mais tarde".to_owned();
    }
    let error = stderr.lines().rev().find(|line| line.starts_with("ERROR:"));
    let detail = error
        .unwrap_or("motivo desconhecido")
        .trim_start_matches("ERROR:")
        .trim();
    format!("o YouTube não entregou o áudio: {detail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_the_programs_only_when_idle() {
        let dir = std::env::temp_dir().join(format!("musie-tools-{}", std::process::id()));
        let tools = Toolbox::new(dir.clone());
        tools.remove().unwrap();
        fs::create_dir_all(&dir).unwrap();
        fs::write(tools.yt_dlp(), "123").unwrap();
        assert_eq!(tools.disk_usage(), None);
        fs::write(tools.deno(), "45").unwrap();
        assert_eq!(tools.disk_usage(), Some(5));

        let using = tools.using();
        assert!(tools.remove().is_err());
        assert!(tools.ready());
        drop(using);
        tools.remove().unwrap();
        assert!(!dir.exists());
    }

    #[test]
    fn progress_ignores_unknown_values() {
        assert_eq!(parse_progress("50 200"), Some(0.25));
        assert_eq!(parse_progress("50 NA"), None);
        assert_eq!(parse_progress("[download] algo"), None);
    }

    #[test]
    fn errors_are_explained() {
        let private = "ERROR: [youtube] abc: Private video. Sign in";
        assert!(is_final(private));
        assert_eq!(explain(private), "esse vídeo é privado");
        let other = "WARNING: x\nERROR: [youtube] abc: Requested format is not available\n";
        assert!(!is_final(other));
        assert!(explain(other).ends_with("Requested format is not available"));
    }
}
