use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Status {
    Queued,
    Connecting,
    Downloading,
    Paused,
    Completed,
    Error,
    Canceled,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Queued => "Queued",
            Status::Connecting => "Connecting",
            Status::Downloading => "Downloading",
            Status::Paused => "Paused",
            Status::Completed => "Completed",
            Status::Error => "Error",
            Status::Canceled => "Canceled",
        }
    }
    pub fn active(self) -> bool {
        matches!(self, Status::Connecting | Status::Downloading)
    }
    pub fn finished(self) -> bool {
        matches!(self, Status::Completed | Status::Canceled)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Seg {
    pub start: u64,
    pub end: u64,
    pub done: u64,
}

impl Seg {
    pub fn len(&self) -> u64 {
        if self.end >= self.start {
            self.end - self.start + 1
        } else {
            0
        }
    }
    pub fn remaining(&self) -> u64 {
        self.len().saturating_sub(self.done)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Meta {
    pub referer: String,
    pub cookie: String,
    pub user_agent: String,
    pub checksum: String,
    pub content_type: String,
    pub etag: String,
    pub last_modified: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LaneCfg {
    pub enabled: bool,
    pub name: String,
    pub bind_ip: String,
    pub proxy: String,
}

impl Default for LaneCfg {
    fn default() -> Self {
        LaneCfg {
            enabled: false,
            name: "Lane".into(),
            bind_ip: String::new(),
            proxy: String::new(),
        }
    }
}

fn default_download_dir() -> String {
    std::env::var("USERPROFILE")
        .map(|p| format!("{}\\Downloads", p))
        .unwrap_or_else(|_| ".".to_string())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    pub download_dir: String,
    pub max_concurrent: u32,
    pub default_conns: u32,
    pub max_retries: u32,
    pub speed_limit_kbps: u32,
    pub auto_start: bool,
    pub clipboard_watch: bool,
    pub categorize: bool,
    pub dark: bool,
    pub scheduler_enabled: bool,
    pub schedule_start: String,
    pub schedule_stop: String,
    pub user_agent: String,
    pub lanes: Vec<LaneCfg>,
    pub last_url_dir: String,
    #[serde(default)]
    pub yt_dir: String,
    #[serde(default)]
    pub yt_proxy: String,
    #[serde(default)]
    pub yt_cookies: String,
    #[serde(default)]
    pub yt_quality: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            download_dir: default_download_dir(),
            max_concurrent: 3,
            default_conns: 8,
            max_retries: 5,
            speed_limit_kbps: 0,
            auto_start: true,
            clipboard_watch: true,
            categorize: true,
            dark: true,
            scheduler_enabled: false,
            schedule_start: "01:00".into(),
            schedule_stop: "07:00".into(),
            user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) IDM-RS/1.0".into(),
            lanes: Vec::new(),
            last_url_dir: String::new(),
            yt_dir: String::new(),
            yt_proxy: String::new(),
            yt_cookies: String::new(),
            yt_quality: "1080".into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedTask {
    pub url: String,
    pub file: String,
    pub dir: String,
    pub conns: u32,
    pub total: u64,
    pub done: u64,
    pub segments: Vec<Seg>,
    pub meta: Meta,
    pub status: Status,
    pub created: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryItem {
    pub url: String,
    pub path: String,
    pub size: u64,
    pub secs: u64,
    pub finished: i64,
}

pub struct Download {
    pub id: u64,
    pub url: String,
    pub file: Mutex<String>,
    pub dir: String,
    pub conns: u32,
    pub total: AtomicU64,
    pub done: AtomicU64,
    pub speed: AtomicU64,
    pub eta: AtomicU64,
    pub active_segs: AtomicU32,
    pub retries: AtomicU32,
    pub paused: AtomicBool,
    pub canceled: AtomicBool,
    pub abort: AtomicBool,
    pub starting: AtomicBool,
    pub auto_name: AtomicBool,
    pub status: Mutex<Status>,
    pub error: Mutex<Option<String>>,
    pub segments: Mutex<Vec<Seg>>,
    pub meta: Mutex<Meta>,
    pub created: i64,
    pub finished: Mutex<Option<i64>>,
    pub elapsed_secs: AtomicU64,
    pub start_instant: Mutex<Option<Instant>>,
    pub path_final: Mutex<Option<String>>,
}

impl Download {
    pub fn new(id: u64, url: String, file: String, dir: String, conns: u32, meta: Meta, created: i64) -> Self {
        Download {
            id,
            url,
            file: Mutex::new(file),
            dir,
            conns: conns.clamp(1, 32),
            total: AtomicU64::new(0),
            done: AtomicU64::new(0),
            speed: AtomicU64::new(0),
            eta: AtomicU64::new(0),
            active_segs: AtomicU32::new(0),
            retries: AtomicU32::new(0),
            paused: AtomicBool::new(false),
            canceled: AtomicBool::new(false),
            abort: AtomicBool::new(false),
            starting: AtomicBool::new(false),
            auto_name: AtomicBool::new(true),
            status: Mutex::new(Status::Queued),
            error: Mutex::new(None),
            segments: Mutex::new(Vec::new()),
            meta: Mutex::new(meta),
            created,
            finished: Mutex::new(None),
            elapsed_secs: AtomicU64::new(0),
            start_instant: Mutex::new(None),
            path_final: Mutex::new(None),
        }
    }

    pub fn status(&self) -> Status {
        *self.status.lock().unwrap()
    }
    pub fn set_status(&self, s: Status) {
        *self.status.lock().unwrap() = s;
    }
    pub fn total(&self) -> u64 {
        self.total.load(Ordering::Relaxed)
    }
    pub fn done(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }
    pub fn percent(&self) -> f32 {
        let t = self.total();
        if t == 0 {
            0.0
        } else {
            (self.done() as f64 / t as f64).clamp(0.0, 1.0) as f32
        }
    }
    pub fn file_name(&self) -> String {
        self.file.lock().unwrap().clone()
    }
    pub fn set_file_name(&self, name: &str) {
        *self.file.lock().unwrap() = name.to_string();
    }
    pub fn path_string(&self) -> String {
        if let Some(p) = self.path_final.lock().unwrap().clone() {
            return p;
        }
        format!("{}\\{}", self.dir, self.file_name())
    }
    pub fn mark_start(&self) {
        *self.start_instant.lock().unwrap() = Some(Instant::now());
    }
    pub fn elapsed(&self) -> u64 {
        if let Some(t) = *self.start_instant.lock().unwrap() {
            let s = t.elapsed().as_secs();
            if s > 0 {
                return s;
            }
        }
        self.elapsed_secs.load(Ordering::Relaxed)
    }
    pub fn to_saved(&self) -> SavedTask {
        SavedTask {
            url: self.url.clone(),
            file: self.file_name(),
            dir: self.dir.clone(),
            conns: self.conns,
            total: self.total(),
            done: self.done(),
            segments: self.segments.lock().unwrap().clone(),
            meta: self.meta.lock().unwrap().clone(),
            status: self.status(),
            created: self.created,
        }
    }
}