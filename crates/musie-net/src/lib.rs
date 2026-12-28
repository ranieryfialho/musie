//! Downloads com verificação, usados pelo modelo e pelos links.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
pub use ureq::Error;
use ureq::http::Response;
use ureq::{Agent, Body};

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

/// Espera antes de cada nova tentativa.
const RETRY_AFTER: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
];

/// Insiste se o servidor estiver sobrecarregado. Os outros erros voltam na hora.
fn request(url: &str, waits: &[Duration]) -> Result<Response<Body>> {
    let mut waits = waits.iter();
    loop {
        match agent().get(url).call() {
            Ok(response) => return Ok(response),
            Err(Error::StatusCode(429 | 500..=599)) if let Some(wait) = waits.next() => {
                std::thread::sleep(*wait);
            }
            Err(error @ Error::StatusCode(_)) => {
                return Err(error)
                    .context("o servidor recusou o download, tente de novo mais tarde");
            }
            Err(error) => {
                return Err(error).context("sem resposta do servidor, confira a internet");
            }
        }
    }
}

/// Baixa conferindo o SHA-256. `progress` recebe os bytes de cada bloco e
/// interrompe o download se devolver erro.
pub fn download(
    url: &str,
    sha256: &str,
    target: &Path,
    progress: &mut dyn FnMut(u64) -> Result<()>,
) -> Result<()> {
    let mut response = request(url, &RETRY_AFTER)?;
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
    use std::net::TcpListener;

    /// Responde cada pedido com o próximo código e devolve o endereço.
    fn server(codes: &'static [u16]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for code in codes {
                let (mut client, _) = listener.accept().unwrap();
                let _ = client.read(&mut [0; 4096]);
                let head = "Content-Length: 2\r\nConnection: close\r\n\r\nok";
                write!(client, "HTTP/1.1 {code} X\r\n{head}").unwrap();
            }
        });
        address
    }

    #[test]
    fn insists_only_while_the_server_is_busy() {
        let waits = [Duration::ZERO; 2];
        assert!(request(&server(&[503, 429, 200]), &waits).is_ok());
        assert!(request(&server(&[503, 503, 503, 200]), &waits).is_err());
        assert!(request(&server(&[404, 200]), &waits).is_err());
    }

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
