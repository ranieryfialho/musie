//! Downloads com verificação, usados pelo modelo e pelos links.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use ureq::Agent;
pub use ureq::Error;

fn agent() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .user_agent("Mozilla/5.0")
            .build()
            .into()
    })
}

pub fn text(url: &str) -> Result<String> {
    Ok(agent().get(url).call()?.body_mut().read_to_string()?)
}

/// Baixa conferindo o SHA-256. `progress` recebe os bytes de cada bloco e
/// interrompe o download se devolver erro.
pub fn download(
    url: &str,
    sha256: &str,
    target: &Path,
    progress: &mut dyn FnMut(u64) -> Result<()>,
) -> Result<()> {
    let mut response = agent()
        .get(url)
        .call()
        .context("sem resposta do servidor, confira a internet")?;
    let mut reader = response.body_mut().with_config().limit(u64::MAX).reader();
    let mut file = File::create(target)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let count = reader
            .read(&mut buffer)
            .context("a conexão caiu durante o download")?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
        file.write_all(&buffer[..count])?;
        progress(count as u64)?;
    }
    file.sync_all()?;
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    ensure!(
        actual.eq_ignore_ascii_case(sha256),
        "o arquivo baixado está corrompido"
    );
    Ok(())
}

/// Procura o resumo de `name` em uma lista no formato do `sha256sum`.
pub fn checksum(list: &str, name: &str) -> Option<String> {
    list.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        (hash.len() == 64 && parts.next()?.trim_start_matches('*') == name).then(|| hash.to_owned())
    })
}

/// Resumo de uma lista com um arquivo só, em qualquer formato: o do Deno para
/// Windows vem do PowerShell.
pub fn any_checksum(list: &str) -> Option<String> {
    list.split_whitespace()
        .find(|word| word.len() == 64 && word.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_single_checksum_in_any_format() {
        let hash = "AB".repeat(32);
        let powershell =
            format!("\r\nAlgorithm : SHA256\r\nHash      : {hash}\r\nPath : C:\\a.zip\r\n");
        assert_eq!(any_checksum(&powershell), Some(hash.clone()));
        assert_eq!(any_checksum(&format!("{hash}  a.zip\n")), Some(hash));
        assert_eq!(any_checksum("Not Found"), None);
    }

    #[test]
    fn finds_the_exact_name() {
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let list = format!("{a}  yt-dlp_linux.zip\n{b} *yt-dlp_linux\n");
        assert_eq!(checksum(&list, "yt-dlp_linux"), Some(b));
        assert_eq!(checksum(&list, "yt-dlp"), None);
    }
}
