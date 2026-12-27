use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

pub struct Finished {
    pub success: bool,
    pub stderr: String,
}

/// Executa e entrega cada linha do stdout. Devolve `None` se foi cancelado.
pub fn run(
    command: &mut Command,
    cancelled: &AtomicBool,
    mut on_line: impl FnMut(String),
) -> Result<Option<Finished>> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // O yt-dlp cria outros processos; o grupo permite encerrar todos juntos.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    let mut group = Group(
        command
            .spawn()
            .context("não foi possível iniciar o yt-dlp")?,
    );
    let stdout = group.0.stdout.take().context("processo sem stdout")?;
    let mut stderr = group.0.stderr.take().context("processo sem stderr")?;

    let errors = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stderr.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let (sender, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
            if sender
                .send(String::from_utf8_lossy(&line).into_owned())
                .is_err()
            {
                return;
            }
        }
    });

    loop {
        if cancelled.load(Ordering::Relaxed) {
            return Ok(None);
        }
        match lines.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => on_line(line),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let success = group.0.wait()?.success();
    Ok(Some(Finished {
        success,
        stderr: errors.join().unwrap_or_default(),
    }))
}

struct Group(Child);

impl Drop for Group {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(Some(_))) {
            return;
        }
        // Primeiro com educação, para que ele apague os próprios temporários.
        #[cfg(unix)]
        {
            let group = -(self.0.id() as i32);
            unsafe { libc::kill(group, libc::SIGTERM) };
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline {
                if matches!(self.0.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            unsafe { libc::kill(group, libc::SIGKILL) };
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn collects_output_and_status() {
        let mut lines = Vec::new();
        let mut command = Command::new("sh");
        command.args(["-c", "echo um; echo dois; echo erro >&2; exit 3"]);
        let done = run(&mut command, &AtomicBool::new(false), |line| {
            lines.push(line)
        })
        .unwrap()
        .unwrap();
        assert_eq!(lines, ["um", "dois"]);
        assert!(!done.success);
        assert_eq!(done.stderr.trim(), "erro");
    }

    #[test]
    fn cancelling_also_ends_the_children() {
        let cancelled = AtomicBool::new(false);
        let mut child = 0;
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 60 & echo $!; wait"]);
        let result = run(&mut command, &cancelled, |line| {
            child = line.parse().unwrap();
            cancelled.store(true, Ordering::Relaxed);
        });
        assert!(result.unwrap().is_none());
        std::thread::sleep(Duration::from_millis(100));
        let state = std::fs::read_to_string(format!("/proc/{child}/stat")).unwrap_or_default();
        assert!(
            state.is_empty() || state.contains(") Z"),
            "ainda ativo: {state}"
        );
    }
}
