#![allow(dead_code)]

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::path::PathBuf;
use std::sync::Mutex;

use chrono::Local;

const MAX_LOG_SIZE: u64 = 10 * 1024 * 1024; // 10MB

struct LoginTiming {
    id: u64,
    started: std::time::Instant,
    last: std::time::Instant,
    stage: &'static str,
}

pub struct LoginAttempt<'a>(&'a FileLogger, bool);

impl LoginAttempt<'_> {
    pub fn finish(mut self, result: &'static str) {
        self.0.login_flow("END", Some(result));
        self.1 = true;
    }
}

impl Drop for LoginAttempt<'_> {
    fn drop(&mut self) {
        if !self.1 {
            self.0.login_flow("END", Some("aborted"));
        }
    }
}

pub struct FileLogger {
    timing: Mutex<Option<LoginTiming>>,
    log_path: PathBuf,
    lock: Mutex<()>,
    generation: AtomicU64,
}

impl FileLogger {
    #[cfg(test)]
    pub(crate) fn for_test(log_path: PathBuf) -> Self {
        Self { timing: Mutex::new(None), log_path, lock: Mutex::new(()), generation: AtomicU64::new(1) }
    }
    pub fn new() -> Self {
        let base_dir = super::repair_paths::root()
            .unwrap_or_else(|_| std::env::temp_dir().join("RustLM/Repair Tools"))
            .join("logs");

        fs::create_dir_all(&base_dir).ok();

        Self {
            timing: Mutex::new(None),
            log_path: base_dir.join("debug.log"),
            lock: Mutex::new(()),
            generation: AtomicU64::new(1),
        }
    }

    pub fn log_path(&self) -> &PathBuf {
        &self.log_path
    }

    pub fn info(&self, message: &str) {
        self.write_log("INFO", message);
    }

    pub fn error(&self, message: &str) {
        self.write_log("ERROR", message);
    }

    pub fn warning(&self, message: &str) {
        self.write_log("WARN", message);
    }

    pub fn debug(&self, message: &str) {
        self.write_log("DEBUG", message);
    }

    pub fn http_request(&self, method: &str, _url: &str, status_code: u16, _response: Option<&str>) {
        let verb = match method {
            "GET" | "POST" | "PUT" | "PATCH" | "DELETE" => method,
            _ => "OTHER",
        };
        self.write_log("HTTP", &format!("{verb} status={status_code}"));
    }

    pub fn process_event(&self, process_name: &str, action: &str, details: Option<&str>) {
        let msg = match details {
            Some(d) => format!("⚙️ [{}] {} — {}", process_name, action, d),
            None => format!("⚙️ [{}] {}", process_name, action),
        };
        self.write_log("PROC", &msg);
    }

    pub fn ui_event(&self, component: &str, action: &str, result: Option<&str>) {
        let msg = match result {
            Some(r) => format!("🖱️ [{}] {} → {}", component, action, r),
            None => format!("🖱️ [{}] {}", component, action),
        };
        self.write_log("UI", &msg);
    }

    // Login and recovery are serialized by the shared client action guard.
    pub fn begin_attempt(&self, game: &str) -> LoginAttempt<'_> {
        let now = std::time::Instant::now();
        static LAST_ID: AtomicU64 = AtomicU64::new(0);
        let id = (Local::now().timestamp_millis() as u64)
            .max(LAST_ID.load(Ordering::Relaxed) + 1);
        LAST_ID.fetch_max(id, Ordering::Relaxed);
        *self.timing.lock().unwrap() = Some(LoginTiming {
            id,
            started: now,
            last: now,
            stage: "START",
        });
        self.login_flow("START", Some(game));
        LoginAttempt(self, false)
    }

    pub fn login_flow(&self, step: &'static str, details: Option<&str>) {
        let mut timing = self.timing.lock().unwrap();
        let mut msg = format!("🔐 {step}");
        if let Some(t) = timing.as_mut() {
            let now = std::time::Instant::now();
            let elapsed = now.duration_since(t.started).as_millis();
            msg.push_str(&format!(" attempt={} elapsed_ms={elapsed}", t.id));
            if cfg!(debug_assertions) {
                let delta = now.duration_since(t.last).as_millis();
                msg.push_str(&format!(" previous={} delta_ms={delta}", t.stage));
            }
            t.last = now;
            t.stage = step;
        }
        if let Some(d) = details {
            msg.push_str(" — ");
            msg.push_str(&d.replace(['\n', '\r'], " "));
        }
        self.write_log("LOGIN", &msg);
        if step == "END" {
            *timing = None;
        }
    }

    pub fn get_log_lines(&self) -> Vec<String> {
        match fs::read_to_string(&self.log_path) {
            Ok(content) => content.lines().map(visible_line).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn clear(&self) -> Result<(), std::io::Error> {
        let _guard = self.lock.lock().unwrap();
        fs::write(&self.log_path, "")?;
        self.generation.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    pub fn chunk(&self, offset: u64, generation: u64) -> Result<LogChunk, String> {
        let _guard = self.lock.lock().unwrap();
        let current = self.generation.load(Ordering::Relaxed);
        let file = match fs::File::open(&self.log_path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(LogChunk {lines: vec![], offset: 0, generation: current, reset: true}),
            Err(error) => return Err(error.to_string()),
        };
        read_chunk(file, offset, generation, current).map_err(|e| e.to_string())
    }

    fn write_log(&self, level: &str, message: &str) {
        let _guard = self.lock.lock().unwrap();

        // Rotate if too large
        if let Ok(metadata) = fs::metadata(&self.log_path) {
            if metadata.len() > MAX_LOG_SIZE {
                if fs::write(&self.log_path, "").is_ok() { self.generation.fetch_add(1, Ordering::Relaxed); }
            }
        }

        let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let line = format!("[{}] [{}] {}\n", timestamp, level, message);

        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log_path)
        {
            file.write_all(line.as_bytes()).ok();
        }
    }
}

#[derive(serde::Serialize)]
pub struct LogChunk { pub lines: Vec<String>, pub offset: u64, pub generation: u64, pub reset: bool }

fn visible_line(line: &str) -> String {
    if line.contains("[LOGIN]") && line.contains("START") {
        if let Some((prefix, _)) = line.split_once("user=") {
            return format!("{prefix}user=[redacted]");
        }
    }
    line.to_owned()
}

fn read_chunk(file: fs::File, offset: u64, generation: u64, current: u64) -> std::io::Result<LogChunk> {
    let length = file.metadata()?.len();
    let reset = generation != current || offset > length;
    // Only the recent tail is needed by the viewer; the complete file stays exportable.
    let start = if reset { length.saturating_sub(256 * 1024) } else { offset };
    let mut reader = BufReader::new(file);
    reader.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    if reset && start > 0 { reader.read_until(b'\n', &mut bytes)?; bytes.clear(); }
    let mut lines = Vec::new();
    while reader.stream_position()?.saturating_sub(start) < 256 * 1024 {
        bytes.clear();
        if reader.read_until(b'\n', &mut bytes)? == 0 { break; }
        lines.push(visible_line(String::from_utf8_lossy(&bytes).trim_end_matches(['\r','\n'])));
    }
    if lines.len() > 2000 { lines.drain(..lines.len()-2000); }
    Ok(LogChunk { lines, offset: reader.stream_position()?, generation: current, reset })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_accounts_are_hidden_without_changing_file_offsets() {
        let path = std::env::temp_dir().join(format!("legacy-{}.log", rand::random::<u64>()));
        let raw = "[LOGIN] START user=private-test\n";
        fs::write(&path, raw).unwrap();
        let log = FileLogger::for_test(path.clone());
        let chunk = log.chunk(0, 0).unwrap();
        assert_eq!(chunk.offset, raw.len() as u64);
        assert_eq!(chunk.lines, log.get_log_lines());
        assert_eq!(chunk.lines[0], "[LOGIN] START user=[redacted]");
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn http_logging_omits_urls_and_bodies() {
        let dir = std::env::temp_dir().join(format!("rustlm-log-unicode-{}", rand::random::<u64>()));
        fs::create_dir_all(&dir).unwrap();
        let logger = FileLogger::for_test(dir.join("debug.log"));
        logger.http_request("GET", "/synthetic?private", 500, Some("sensitive body"));
        let lines = logger.get_log_lines();
        assert!(lines[0].ends_with("GET status=500"));
        assert!(!lines[0].contains("private") && !lines[0].contains("sensitive"));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn each_attempt_has_one_terminal_event_even_if_dropped() {
        let path = std::env::temp_dir().join(format!("rustlm-attempt-{}.log", rand::random::<u64>()));
        let log = FileLogger::for_test(path.clone());
        let attempt = log.begin_attempt("League");
        log.login_flow("AUTH_PENDING", None);
        attempt.finish("ok");
        drop(log.begin_attempt("League"));
        let lines = log.get_log_lines();
        assert_eq!(lines.len(), 5);
        assert!(lines[2].contains("END attempt=") && lines[2].ends_with("ok"));
        assert!(lines[4].contains("END attempt=") && lines[4].ends_with("aborted"));
        assert!(lines.iter().all(|l| l.contains("elapsed_ms=")));
        if cfg!(debug_assertions) {
            assert!(lines[2].contains("previous=AUTH_PENDING delta_ms="));
        }
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn chunks_read_only_new_lines_and_reset_after_clear() {
        let dir = std::env::temp_dir().join(format!("rustlm-log-test-{}", rand::random::<u64>()));
        fs::create_dir_all(&dir).unwrap();
        let logger = FileLogger::for_test(dir.join("debug.log"));
        logger.info("Первая строка");
        let first = logger.chunk(0,0).unwrap();
        assert!(first.reset); assert_eq!(first.lines.len(),1);
        assert!(logger.chunk(first.offset, first.generation).unwrap().lines.is_empty());
        logger.warning("Вторая строка");
        let next = logger.chunk(first.offset, first.generation).unwrap();
        assert_eq!(next.lines.len(),1); assert!(next.lines[0].ends_with("Вторая строка")); assert!(!next.reset);
        logger.clear().unwrap(); logger.error("После очистки");
        let reset = logger.chunk(next.offset,next.generation).unwrap();
        assert!(reset.reset); assert_eq!(reset.lines.len(),1); assert!(reset.lines[0].ends_with("После очистки"));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn large_logs_return_a_bounded_tail() {
        let dir = std::env::temp_dir().join(format!("rustlm-log-test-{}", rand::random::<u64>())); fs::create_dir_all(&dir).unwrap();
        let path = dir.join("debug.log"); fs::write(&path,"[INFO] строка\n".repeat(50000)).unwrap();
        let result = read_chunk(fs::File::open(&path).unwrap(),0,0,1).unwrap();
        assert!(result.reset); assert_eq!(result.lines.len(),2000);
        assert!(result.lines.iter().all(|line| line == "[INFO] строка"));
        fs::remove_dir_all(dir).unwrap();
    }
}
