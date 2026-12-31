//! Advisory check only. Never execute the script or send credentials.
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const TAIL: u64 = 256 * 1024;

async fn inspect(mut response: reqwest::Response) -> Result<&'static str, reqwest::Error> {
    let javascript = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().contains("javascript"));
    if response.status() != reqwest::StatusCode::OK || !javascript {
        return Ok("unexpected_response");
    }
    let mut bytes = 0;
    while let Some(chunk) = response.chunk().await? {
        bytes += chunk.len();
        if bytes > 4 * 1024 * 1024 {
            return Ok("oversize");
        }
    }
    Ok(if bytes > 0 { "complete" } else { "empty" })
}

pub async fn probe() -> &'static str {
    // Separate from the authenticated loopback client. Keep normal TLS validation.
    let request = async {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let response = client
            .get("https://js.hcaptcha.com/1/api.js")
            .send()
            .await?;
        inspect(response).await
    };
    match tokio::time::timeout(Duration::from_secs(4), request).await {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(_)) => "unavailable",
        Err(_) => "timeout",
    }
}

fn logs(dir: &Path) -> Vec<(PathBuf, u64)> {
    let mut files: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            if !entry.file_name().to_str()?.ends_with("_Riot Client.log")
                || !entry.file_type().ok()?.is_file()
            {
                return None;
            }
            // Windows directory entries can retain the pre-append size until Riot
            // closes its writer. Query the open file for the live EOF instead.
            let meta = fs::File::open(entry.path()).ok()?.metadata().ok()?;
            Some((meta.modified().ok()?, entry.path(), meta.len()))
        })
        .collect();
    files.sort_unstable_by_key(|item| std::cmp::Reverse(item.0));
    files
        .into_iter()
        .take(4)
        .map(|(_, path, size)| (path, size))
        .collect()
}

pub struct RiotLog {
    directory: PathBuf,
    offsets: std::collections::HashMap<PathBuf, u64>,
    started: SystemTime,
}

impl RiotLog {
    pub fn begin() -> Option<Self> {
        Some(Self::at(
            dirs::data_local_dir()?.join("Riot Games/Riot Client/Logs/Riot Client Logs"),
        ))
    }

    fn at(dir: PathBuf) -> Self {
        Self {
            started: SystemTime::now(),
            offsets: logs(&dir).into_iter().collect(),
            directory: dir,
        }
    }

    pub fn captcha_error(&self) -> Option<&'static str> {
        for (path, _) in logs(&self.directory) {
            let Ok(mut file) = fs::File::open(&path) else {
                continue;
            };
            let Ok(meta) = file.metadata() else { continue };
            let size = meta.len();
            let start = match self.offsets.get(&path) {
                Some(offset) if *offset <= size => *offset,
                _ if meta.created().is_ok_and(|t| t >= self.started) => 0,
                _ => continue,
            };
            if size == start {
                continue;
            }
            let pos = start.max(size.saturating_sub(TAIL));
            let mut buf = Vec::new();
            if file.seek(SeekFrom::Start(pos)).is_err()
                || file.take(size - pos).read_to_end(&mut buf).is_err()
            {
                continue;
            }
            // Never copy raw lines, URLs, or arbitrary error text to RustLM logs.
            for line in String::from_utf8_lossy(&buf).lines().rev() {
                if line.contains("riotclient__CaptchaEvent__")
                    && line.contains("\"type\":\"hcaptcha\"")
                    && line.contains("\"action\":\"failed\"")
                {
                    if line.contains("\"errorCode\":\"script-error\"") {
                        return Some("script-error");
                    }
                    if line.contains("\"errorCode\":\"challenge-error\"") {
                        return Some("challenge-error");
                    }
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn only_new_riot_captcha_failures_are_reported() {
        let dir = std::env::temp_dir().join(format!("rustlm-health-{}", rand::random::<u64>()));
        fs::create_dir(&dir).unwrap();
        let log = dir.join("test_Riot Client.log");
        let event = r#"riotclient__CaptchaEvent__v6 with: {"action":"failed","errorCode":"script-error","type":"hcaptcha"}"#;
        fs::write(&log, format!("{event}\n")).unwrap();
        let scan = RiotLog::at(dir.clone());
        assert_eq!(scan.captcha_error(), None);
        let mut file = fs::OpenOptions::new().append(true).open(&log).unwrap();
        writeln!(file, "{}", event.replace("failed", "success")).unwrap();
        assert_eq!(scan.captcha_error(), None);
        writeln!(file, "{event}").unwrap();
        assert_eq!(scan.captcha_error(), Some("script-error"));
        writeln!(file, "{}", event.replace("script-error", "challenge-error")).unwrap();
        assert_eq!(scan.captcha_error(), Some("challenge-error"));
        drop(file);
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn probe_consumes_body_and_rejects_truncation_or_html() {
        for (mime, length, expected) in [
            ("text/javascript", 3, Some("complete")),
            ("application/javascript", 12, None),
            ("text/html", 3, Some("unexpected_response")),
            ("text/javascript", 0, Some("empty")),
        ] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let server = std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                let mut buf = [0; 4096];
                let _ = socket.read(&mut buf).unwrap();
                write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n").unwrap();
                if length > 0 {
                    socket.write_all(b"abc").unwrap();
                }
            });
            let client = reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(3))
                .build()
                .unwrap();
            let response = client.get(format!("http://{addr}")).send().await.unwrap();
            assert_eq!(inspect(response).await.ok(), expected);
            server.join().unwrap();
        }
    }
}
