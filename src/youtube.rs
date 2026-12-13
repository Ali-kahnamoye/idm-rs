//! YouTube / media download support for IDM-RS.
//!
//! IDM-RS speaks plain HTTP, so a YouTube watch page is not a downloadable file: the
//! real stream URLs are hidden behind a signed player response. Instead of
//! re-implementing YouTube's client, this module drives `yt-dlp.exe` (which handles
//! signature deciphering, DASH manifests, 4K/8K and multi-hour videos) and parses its
//! progress output into the same visual language the rest of the app uses.

use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Spawn helper that never flashes a console window on Windows.
fn command(exe: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(exe);
    #[cfg(windows)]
    {
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JobStatus {
    Queued,
    Downloading,
    Processing,
    Done,
    Error,
    Canceled,
}

impl JobStatus {
    pub fn label(self) -> &'static str {
        match self {
            JobStatus::Queued => "Queued",
            JobStatus::Downloading => "Downloading",
            JobStatus::Processing => "Muxing",
            JobStatus::Done => "Completed",
            JobStatus::Error => "Error",
            JobStatus::Canceled => "Canceled",
        }
    }
    pub fn active(self) -> bool {
        matches!(
            self,
            JobStatus::Queued | JobStatus::Downloading | JobStatus::Processing
        )
    }
}

#[derive(Clone)]
pub struct Job {
    pub id: u64,
    pub url: String,
    pub title: String,
    pub quality: String,
    pub status: JobStatus,
    pub percent: f32,
    pub speed: String,
    pub eta: String,
    pub downloaded: String,
    pub total: String,
    pub file: String,
    pub size: String,
    pub height: u32,
    pub has_audio: bool,
    pub error: Option<String>,
    pub log: Vec<String>,
    pub canceled: Arc<AtomicBool>,
    pub started: SystemTime,
}

#[derive(Clone, Default, Debug)]
pub struct Info {
    pub id: String,
    pub title: String,
    pub uploader: String,
    pub duration: f64,
    pub live: bool,
    pub heights: Vec<u32>,
    pub thumbnail: Option<String>,
}

impl Info {
    pub fn duration_text(&self) -> String {
        let s = self.duration.max(0.0) as u64;
        let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
        if h > 0 {
            format!("{}:{:02}:{:02}", h, m, sec)
        } else {
            format!("{}:{:02}", m, sec)
        }
    }
    pub fn max_height(&self) -> u32 {
        self.heights.first().copied().unwrap_or(0)
    }
}

#[derive(Clone, Default)]
pub struct Tools {
    pub ytdlp: Option<PathBuf>,
    pub ffmpeg_dir: Option<PathBuf>,
}

/// yt-dlp needs a JavaScript runtime for YouTube's nsig/challenge code; without one the
/// player response comes back with no usable formats ("Requested format is not available").
fn node_available() -> bool {
    static NODE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *NODE.get_or_init(|| works(Path::new("node.exe"), "--version") || works(Path::new("node"), "--version"))
}

fn works(exe: &Path, arg: &str) -> bool {
    command(exe)
        .arg(arg)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn probe_candidates(exe_dir: Option<&Path>, name: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(p) = std::env::var("IDMRS_YTDLP_DIR") {
        out.push(PathBuf::from(p).join(name));
    }
    if let Some(d) = exe_dir {
        out.push(d.join(name));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        out.push(PathBuf::from(&local).join("hermes\\tools\\yt-dlp").join(name));
        out.push(
            PathBuf::from(&local)
                .join("hermes\\tools\\ffmpeg-9.0.1-win32-x64\\bin")
                .join(name),
        );
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        out.push(PathBuf::from(&home).join("Desktop\\YouTube-Downloader").join(name));
    }
    out
}

impl Tools {
    pub fn detect(exe_dir: Option<&Path>) -> Tools {
        let mut t = Tools::default();
        // 1) explicit locations on disk
        for cand in probe_candidates(exe_dir, "yt-dlp.exe") {
            if t.ytdlp.is_none() && cand.is_file() && works(&cand, "--version") {
                t.ytdlp = Some(cand);
            }
        }
        // 2) PATH
        if t.ytdlp.is_none() {
            let p = PathBuf::from("yt-dlp.exe");
            if works(&p, "--version") {
                t.ytdlp = Some(p);
            }
        }
        for cand in probe_candidates(exe_dir, "ffmpeg.exe") {
            if t.ffmpeg_dir.is_none() && cand.is_file() && works(&cand, "-version") {
                t.ffmpeg_dir = cand.parent().map(|p| p.to_path_buf());
            }
        }
        if t.ffmpeg_dir.is_none() && works(Path::new("ffmpeg.exe"), "-version") {
            t.ffmpeg_dir = Some(PathBuf::from("."));
        }
        t
    }

    pub fn ready(&self) -> bool {
        self.ytdlp.is_some()
    }
}

pub struct Yt {
    pub url: String,
    pub quality: String,
    pub audio_only: bool,
    pub subtitles: bool,
    pub info: Option<Info>,
    pub error: Option<String>,
    pub probing: bool,
    pub dir: String,
    pub proxy: String,
    pub cookies: String,
    pub tools: Tools,
    pub jobs: Arc<Mutex<Vec<Job>>>,
    pub next_id: u64,
    pub note: Option<String>,
    probed_url: String,
    rx: Option<Receiver<Result<Info, String>>>,
}

impl Yt {
    pub fn new(tools: Tools, dir: String, proxy: String) -> Yt {
        Yt {
            url: String::new(),
            quality: "1080".into(),
            audio_only: false,
            subtitles: false,
            info: None,
            error: None,
            probing: false,
            dir,
            proxy,
            cookies: String::new(),
            tools,
            jobs: Arc::new(Mutex::new(Vec::new())),
            next_id: 1,
            note: None,
            probed_url: String::new(),
            rx: None,
        }
    }

    pub fn ready(&self) -> bool {
        self.tools.ready()
    }

    pub fn active_jobs(&self) -> usize {
        self.jobs
            .lock()
            .map(|j| j.iter().filter(|x| x.status.active()).count())
            .unwrap_or(0)
    }

    fn base_args(&self) -> Vec<String> {
        let mut a: Vec<String> = vec![
            "--newline".into(),
            "--no-color".into(),
            "--no-playlist".into(),
            "--windows-filenames".into(),
            "--trim-filenames".into(),
            "160".into(),
            "--retries".into(),
            "10".into(),
            "--fragment-retries".into(),
            "10".into(),
            "--concurrent-fragments".into(),
            "4".into(),
        ];
        if node_available() {
            a.push("--js-runtimes".into());
            a.push("node".into());
        }
        if let Some(dir) = &self.tools.ffmpeg_dir {
            a.push("--ffmpeg-location".into());
            a.push(dir.display().to_string());
        }
        let proxy = self.proxy.trim();
        if !proxy.is_empty() {
            a.push("--proxy".into());
            a.push(proxy.to_string());
        }
        let ck = self.cookies.trim();
        if !ck.is_empty() {
            a.push("--cookies-from-browser".into());
            a.push(ck.to_string());
        }
        a
    }

    fn format_selector(&self) -> String {
        if self.audio_only {
            return "ba[ext=m4a]/ba/b".into();
        }
        match self.quality.as_str() {
            "best" => "bv*[ext=mp4]+ba[ext=m4a]/bv*+ba/b".into(),
            q => {
                let h: u32 = q.parse().unwrap_or(1080);
                format!(
                    "bv*[height<={h}][ext=mp4]+ba[ext=m4a]/bv*[height<={h}]+ba/b[height<={h}]/b"
                )
            }
        }
    }

    /// Kick off metadata probing on a background thread; poll() collects the result.
    pub fn start_probe(&mut self) {
        let url = self.url.trim().to_string();
        if url.is_empty() {
            self.error = Some("Paste a YouTube link first".into());
            return;
        }
        let Some(exe) = self.tools.ytdlp.clone() else {
            self.error = Some("yt-dlp.exe not found — put it next to IDM-RS.exe or in PATH".into());
            return;
        };
        let mut args = self.base_args();
        args.extend(["-J".into(), "--skip-download".into(), url.clone()]);
        let (tx, rx) = channel();
        self.probed_url = url.clone();
        self.probing = true;
        self.error = None;
        self.info = None;
        std::thread::spawn(move || {
            let _ = tx.send(run_probe(&exe, &args));
        });
        self.rx = Some(rx);
    }

    pub fn poll(&mut self) {
        let Some(rx) = self.rx.as_ref() else { return };
        match rx.try_recv() {
            Ok(res) => {
                self.probing = false;
                self.rx = None;
                match res {
                    Ok(info) => {
                        if let Some(h) = info.heights.first() {
                            let wanted: u32 = self.quality.parse().unwrap_or(1080);
                            self.quality = if wanted > *h { "best".into() } else { self.quality.clone() };
                        }
                        self.info = Some(info);
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(_) => {
                self.probing = false;
                self.rx = None;
                self.error = Some("Probe channel closed".into());
            }
        }
    }

    /// Start a download for the currently probed video.
    pub fn start_download(&mut self) -> bool {
        let Some(info) = self.info.clone() else {
            self.error = Some("Probe the link first".into());
            return false;
        };
        let Some(exe) = self.tools.ytdlp.clone() else {
            self.error = Some("yt-dlp.exe not found".into());
            return false;
        };
        let dir = if self.dir.trim().is_empty() {
            std::env::var("USERPROFILE")
                .map(|p| format!("{p}\\Downloads\\YouTube"))
                .unwrap_or_else(|_| ".".into())
        } else {
            self.dir.trim().to_string()
        };
        let _ = std::fs::create_dir_all(&dir);

        let mut args = self.base_args();
        args.extend([
            "-P".into(),
            dir.clone(),
            "-o".into(),
            "%(title)s [%(id)s].%(ext)s".into(),
            "--merge-output-format".into(),
            "mp4".into(),
            "--no-mtime".into(),
            "-f".into(),
            self.format_selector(),
            "--progress-template".into(),
            "download:##P|%(progress._percent_str)s|%(progress._speed_str)s|%(progress._eta_str)s|%(progress.downloaded_bytes)s|%(progress.total_bytes_estimate)s".into(),
        ]);
        if self.audio_only {
            args.extend(["-x".into(), "--audio-format".into(), "m4a".into()]);
        }
        if self.subtitles {
            args.extend([
                "--write-subs".into(),
                "--write-auto-subs".into(),
                "--sub-langs".into(),
                "fa.*,en.*,en".into(),
                "--embed-subs".into(),
            ]);
        }
        let target = if self.probed_url.is_empty() {
            self.url.clone()
        } else {
            self.probed_url.clone()
        };
        args.push(target.clone());

        let id = self.next_id;
        self.next_id += 1;
        let job = Job {
            id,
            url: target,
            title: info.title.clone(),
            quality: if self.audio_only { "audio".into() } else { self.quality.clone() },
            status: JobStatus::Queued,
            percent: 0.0,
            speed: String::new(),
            eta: String::new(),
            downloaded: String::new(),
            total: String::new(),
            file: String::new(),
            size: String::new(),
            height: 0,
            has_audio: false,
            error: None,
            log: Vec::new(),
            canceled: Arc::new(AtomicBool::new(false)),
            started: SystemTime::now(),
        };
        let job_started = job.started;
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.push(job);
        }
        let jobs = Arc::clone(&self.jobs);
        let vid = info.id.clone();
        let started = job_started;
        std::thread::spawn(move || run_download(exe, args, id, jobs, vid, dir, started));
        self.note = Some("Added to the YouTube queue".into());
        true
    }

    pub fn cancel(&self, id: u64) {
        if let Ok(jobs) = self.jobs.lock() {
            if let Some(j) = jobs.iter().find(|j| j.id == id) {
                j.canceled.store(true, Ordering::SeqCst);
            }
        }
    }

    pub fn clear_finished(&self) {
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.retain(|j| j.status.active());
        }
    }
}

fn run_probe(exe: &Path, args: &[String]) -> Result<Info, String> {
    let out = command(exe)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Could not run yt-dlp: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(friendly_error(err.trim()));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let v: Value = serde_json::from_str(&text).map_err(|_| "Unreadable yt-dlp JSON".to_string())?;
    let mut heights: Vec<u32> = v["formats"]
        .as_array()
        .map(|fs| {
            fs.iter()
                .filter(|f| f["vcodec"].as_str().map(|c| c != "none").unwrap_or(false))
                .filter_map(|f| f["height"].as_u64())
                .map(|h| h as u32)
                .collect()
        })
        .unwrap_or_default();
    heights.sort_unstable();
    heights.dedup();
    heights.reverse();
    Ok(Info {
        id: v["id"].as_str().unwrap_or_default().to_string(),
        title: v["title"].as_str().unwrap_or("(unknown title)").to_string(),
        uploader: v["uploader"]
            .as_str()
            .or_else(|| v["channel"].as_str())
            .unwrap_or_default()
            .to_string(),
        duration: v["duration"].as_f64().unwrap_or(0.0),
        live: v["is_live"].as_bool().unwrap_or(false),
        heights,
        thumbnail: v["thumbnail"].as_str().map(|s| s.to_string()),
    })
}

pub fn friendly_error(raw: &str) -> String {
    let line = raw
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("Unknown error")
        .to_string();
    let low = line.to_lowercase();
    if low.contains("getaddrinfo") || low.contains("name or service") || low.contains("nodename") {
        "Cannot reach YouTube (DNS blocked). Turn on your VPN/proxy and retry.".into()
    } else if low.contains("timed out")
        || low.contains("timeout")
        || low.contains("connection reset")
        || low.contains("connection refused")
        || low.contains("unreachable")
    {
        "Cannot reach YouTube. Check the proxy / VPN.".into()
    } else if low.contains("sign in to confirm") || low.contains("not a bot") {
        "YouTube asked for sign-in. Set cookies (Chrome/Firefox) in the YouTube panel.".into()
    } else if low.contains("requested format is not available") {
        "That quality is not offered for this video — pick another one.".into()
    } else if low.contains("private video") {
        "This video is private.".into()
    } else {
        line.trim_start_matches("ERROR:").trim().chars().take(260).collect()
    }
}

fn human(bytes: f64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut b = bytes;
    let mut i = 0;
    while b >= 1024.0 && i < U.len() - 1 {
        b /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{:.0} B", b)
    } else {
        format!("{:.1} {}", b, U[i])
    }
}

fn parse_progress(line: &str) -> Option<(f32, String, String, String, String)> {
    let rest = line.strip_prefix("##P|")?;
    let f: Vec<&str> = rest.split('|').collect();
    if f.len() < 5 {
        return None;
    }
    let pct = f[0].trim().trim_end_matches('%').trim().parse::<f32>().unwrap_or(0.0);
    let num = |s: &str| -> String {
        s.trim()
            .parse::<f64>()
            .map(human)
            .unwrap_or_default()
    };
    Some((pct, f[1].trim().to_string(), f[2].trim().to_string(), num(f[3]), num(f[4])))
}

/// yt-dlp writes `Title [id].f298.mp4` while merging — such names confuse players
/// (double extension) and must never be reported as the result.
fn is_intermediate(name: &str) -> bool {
    let b = name.as_bytes();
    let mut i = 0;
    while i + 3 < b.len() {
        if b[i] == b'.' && (b[i + 1] == b'f' || b[i + 1] == b'F') && b[i + 2].is_ascii_digit() {
            let mut j = i + 2;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j < b.len() && b[j] == b'.' {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn strip_intermediate(name: &str) -> String {
    // "Title [id].f298.mp4" -> "Title [id].mp4"
    let mut out = String::new();
    let chars: Vec<char> = name.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '.' && i + 2 < chars.len() && chars[i + 1] == 'f' && chars[i + 2].is_ascii_digit() {
            let mut j = i + 2;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
            if j < chars.len() && chars[j] == '.' {
                i = j;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// (has_video, has_audio, height) via ffprobe; (false,false,0) when it cannot be read.
fn probe_media(ffdir: &Path, file: &Path) -> (bool, bool, u32) {
    let exe = ffdir.join("ffprobe.exe");
    let out = match command(&exe)
        .args(["-v", "error", "-print_format", "json", "-show_streams"])
        .arg(file)
        .output()
    {
        Ok(o) => o,
        Err(_) => return (false, false, 0),
    };
    let v: Value = match serde_json::from_slice(&out.stdout) {
        Ok(v) => v,
        Err(_) => return (false, false, 0),
    };
    let mut has_v = false;
    let mut has_a = false;
    let mut height = 0u32;
    if let Some(list) = v["streams"].as_array() {
        for s in list {
            match s["codec_type"].as_str() {
                Some("video") if !has_v => {
                    has_v = true;
                    height = s["height"].as_u64().unwrap_or(0) as u32;
                }
                Some("audio") => has_a = true,
                _ => {}
            }
        }
    }
    (has_v, has_a, height)
}

fn mux_tracks(ffdir: &Path, video: &Path, audio: &Path, out: &Path) -> bool {
    let exe = ffdir.join("ffmpeg.exe");
    command(&exe)
        .args(["-y", "-loglevel", "error"])
        .arg("-i")
        .arg(video)
        .arg("-i")
        .arg(audio)
        .args(["-c", "copy", "-map", "0:v:0", "-map", "1:a:0", "-movflags", "+faststart"])
        .arg(out)
        .status()
        .map(|s| s.success() && out.exists())
        .unwrap_or(false)
}

fn audio_sibling(dir: &str, vid: &str, video: &Path, ffdir: &Path) -> Option<PathBuf> {
    let mut best: Option<(SystemTime, PathBuf)> = None;
    let rd = std::fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        if !p.is_file() || p == video {
            continue;
        }
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !vid.is_empty() && !name.contains(&format!("[{vid}]")) && !name.starts_with("audio-track") {
            continue;
        }
        let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !matches!(ext.as_str(), "m4a" | "webm" | "opus" | "mp3" | "aac" | "mp4") {
            continue;
        }
        let (has_v, has_a, _) = probe_media(ffdir, &p);
        if !has_a || has_v {
            continue;
        }
        let m = e.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        if best.as_ref().map(|(bm, _)| m > *bm).unwrap_or(true) {
            best = Some((m, p));
        }
    }
    best.map(|(_, p)| p)
}

/// Give the file a clean single extension (players refuse `name.f298.mp4` or no suffix).
fn clean_name(path: PathBuf) -> PathBuf {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_string()) else {
        return path;
    };
    let mut new_name = if is_intermediate(&name) { strip_intermediate(&name) } else { name.clone() };
    let has_media_ext = matches!(
        path.extension().map(|x| x.to_string_lossy().to_lowercase()).as_deref(),
        Some("mp4") | Some("mkv") | Some("webm") | Some("m4a") | Some("mp3") | Some("opus")
    );
    if !has_media_ext {
        new_name.push_str(".mp4");
    }
    if new_name == name {
        return path;
    }
    let target = path.with_file_name(new_name);
    if target.exists() {
        return path;
    }
    if std::fs::rename(&path, &target).is_ok() {
        target
    } else {
        path
    }
}

fn find_output(dir: &str, vid: &str, since: Option<SystemTime>) -> Option<PathBuf> {
    let tag = format!("[{vid}]");
    let rd = std::fs::read_dir(dir).ok()?;
    let mut merged: Option<(SystemTime, PathBuf)> = None;
    let mut partial: Option<(SystemTime, PathBuf)> = None;
    for e in rd.flatten() {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !vid.is_empty() && !name.contains(&tag) {
            continue;
        }
        if name.ends_with(".part") || name.ends_with(".idmrs") || name.ends_with(".ytdl") {
            continue;
        }
        let ext = p
            .extension()
            .map(|x| x.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "mp4" | "mkv" | "webm" | "m4a" | "mp3" | "opus") {
            continue;
        }
        let m = e
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        if let Some(s) = since {
            if m + std::time::Duration::from_secs(5) < s {
                continue;
            }
        }
        let slot = if is_intermediate(&name) { &mut partial } else { &mut merged };
        if slot.as_ref().map(|(bm, _)| m > *bm).unwrap_or(true) {
            *slot = Some((m, p));
        }
    }
    merged.or(partial).map(|(_, p)| p)
}

fn run_download(
    exe: PathBuf,
    args: Vec<String>,
    id: u64,
    jobs: Arc<Mutex<Vec<Job>>>,
    vid: String,
    dir: String,
    started: SystemTime,
) {
    let mut child = match command(&exe)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            update(&jobs, id, |j| {
                j.status = JobStatus::Error;
                j.error = Some(format!("Could not start yt-dlp: {e}"));
            });
            return;
        }
    };

    update(&jobs, id, |j| j.status = JobStatus::Downloading);
    let stderr = child.stderr.take();
    let errtail = Arc::new(Mutex::new(Vec::<String>::new()));
    let et = Arc::clone(&errtail);
    if let Some(err) = stderr {
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                let mut g = et.lock().unwrap();
                g.push(line);
                if g.len() > 30 {
                    g.remove(0);
                }
            }
        });
    }

    let canceled = jobs
        .lock()
        .ok()
        .and_then(|j| j.iter().find(|x| x.id == id).map(|x| Arc::clone(&x.canceled)))
        .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));

    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if canceled.load(Ordering::SeqCst) {
                let _ = child.kill();
                update(&jobs, id, |j| j.status = JobStatus::Canceled);
                return;
            }
            if let Some((pct, speed, eta, down, total)) = parse_progress(&line) {
                update(&jobs, id, |j| {
                    j.percent = pct;
                    j.status = JobStatus::Downloading;
                    if !speed.is_empty() && speed != "NA" && !speed.contains("Unknown") {
                        j.speed = speed;
                    }
                    if !eta.is_empty() && eta != "NA" {
                        j.eta = eta;
                    }
                    j.downloaded = down;
                    j.total = total;
                });
                continue;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.starts_with("[Merger]")
                || trimmed.starts_with("[ffmpeg]")
                || trimmed.starts_with("[ExtractAudio]")
                || trimmed.starts_with("[VideoConvertor]")
            {
                update(&jobs, id, |j| {
                    j.status = JobStatus::Processing;
                    push_log(j, trimmed);
                });
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("[download] Destination:") {
                let path = rest.trim().to_string();
                update(&jobs, id, |j| j.file = path.clone());
            }
            if trimmed.starts_with("ERROR") || trimmed.contains("ERROR:") {
                update(&jobs, id, |j| push_log(j, trimmed));
            }
        }
    }

    let status = child.wait();
    let ok = status.map(|s| s.success()).unwrap_or(false);
    let cancelled_now = canceled.load(Ordering::SeqCst);
    if cancelled_now {
        update(&jobs, id, |j| j.status = JobStatus::Canceled);
        return;
    }
    if !ok {
        let tail = errtail.lock().map(|g| g.join("\n")).unwrap_or_default();
        let msg = friendly_error(&tail);
        update(&jobs, id, |j| {
            j.status = JobStatus::Error;
            j.error = Some(msg);
        });
        return;
    }
    let ffdir = forwarded_arg(&args, "--ffmpeg-location").map(PathBuf::from);
    let mut path = find_output(&dir, &vid, Some(started));
    if let Some(p) = path.take() {
        let mut p = clean_name(p);
        if let Some(ff) = &ffdir {
            if !probe_media(ff, &p).1 {
                update(&jobs, id, |j| {
                    j.status = JobStatus::Processing;
                    push_log(j, "adding audio track");
                });
                p = ensure_audio(&exe, &args, ff, &dir, &vid, p);
            }
        }
        path = Some(p);
    }
    let (height, has_audio) = match (&ffdir, &path) {
        (Some(ff), Some(p)) => {
            let (_, a, h) = probe_media(ff, p);
            (h, a)
        }
        _ => (0, false),
    };
    let file = path.map(|p| p.display().to_string()).unwrap_or_default();
    let size = std::fs::metadata(&file)
        .map(|m| human(m.len() as f64))
        .unwrap_or_default();
    update(&jobs, id, |j| {
        j.status = JobStatus::Done;
        j.percent = 100.0;
        j.file = file;
        j.size = size;
        j.height = height;
        j.has_audio = has_audio;
        j.speed.clear();
        j.eta.clear();
    });
}

fn find_audio_track(dir: &str, ffdir: &Path) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !name.starts_with("audio-track") {
            continue;
        }
        if probe_media(ffdir, &p).1 {
            return Some(p);
        }
    }
    None
}

fn forwarded_arg(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

/// If the finished file has no audio track (separate DASH streams), mux the audio in.
fn ensure_audio(exe: &Path, args: &[String], ffdir: &Path, dir: &str, vid: &str, file: PathBuf) -> PathBuf {
    let (has_v, has_a, _) = probe_media(ffdir, &file);
    if has_a || !has_v {
        return file;
    }
    let mut audio = audio_sibling(dir, vid, &file, ffdir);
    if audio.is_none() {
        let mut a: Vec<String> = vec!["--no-playlist".into(), "--no-warnings".into()];
        for flag in ["--proxy", "--cookies-from-browser", "--js-runtimes"] {
            if let Some(v) = forwarded_arg(args, flag) {
                a.push(flag.into());
                a.push(v);
            }
        }
        a.extend([
            "-f".into(),
            "ba[ext=m4a]/ba/b".into(),
            "-P".into(),
            dir.into(),
            "-o".into(),
            "audio-track.%(ext)s".into(),
            "--no-mtime".into(),
        ]);
        if let Some(url) = args.last() {
            a.push(url.clone());
        }
        let _ = command(exe).args(&a).stdout(Stdio::null()).stderr(Stdio::null()).status();
        audio = audio_sibling(dir, vid, &file, ffdir).or_else(|| find_audio_track(dir, ffdir));
    }
    let Some(audio) = audio else {
        return file;
    };
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "out".into());
    let out = file.with_file_name(format!("{stem}.muxed.mp4"));
    if mux_tracks(ffdir, &file, &audio, &out) {
        if std::fs::rename(&out, &file).is_ok() {
            return file;
        }
        return out;
    }
    file
}

fn push_log(j: &mut Job, line: &str) {
    j.log.push(line.chars().take(220).collect());
    if j.log.len() > 40 {
        j.log.remove(0);
    }
}

fn update<F: FnOnce(&mut Job)>(jobs: &Arc<Mutex<Vec<Job>>>, id: u64, f: F) {
    if let Ok(mut g) = jobs.lock() {
        if let Some(j) = g.iter_mut().find(|j| j.id == id) {
            f(j);
        }
    }
}

/// Headless entry point used for verification and for scripting:
/// `IDM-RS.exe --yt-check <url>` / `--yt-get <url> [--yt-dir DIR] [--yt-quality 1080] [--yt-proxy URL]`
/// Debug builds keep the console, so progress lands on stdout.
pub fn cli_run(cmd: &str, url: &str, dir: &str, quality: &str, proxy: &str, cookies: &str) -> i32 {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let tools = Tools::detect(exe_dir.as_deref());
    println!("tools: yt-dlp={:?} ffmpeg={:?}", tools.ytdlp, tools.ffmpeg_dir);
    if tools.ytdlp.is_none() {
        eprintln!("ERR yt-dlp.exe not found");
        return 2;
    }
    let mut y = Yt::new(tools, dir.to_string(), proxy.to_string());
    y.cookies = cookies.to_string();
    y.url = url.to_string();
    if !quality.is_empty() {
        y.quality = quality.to_string();
    }
    y.start_probe();
    let t0 = std::time::Instant::now();
    while y.probing {
        y.poll();
        if t0.elapsed().as_secs() > 240 {
            eprintln!("ERR probe timeout");
            return 3;
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    if let Some(e) = y.error.clone() {
        eprintln!("PROBE-ERR {}", e);
        return 4;
    }
    let Some(info) = y.info.clone() else {
        eprintln!("ERR no metadata");
        return 5;
    };
    println!("TITLE {}", info.title);
    println!("ID {}", info.id);
    println!("DURATION {} ({})", info.duration, info.duration_text());
    println!("HEIGHTS {:?}", info.heights);
    println!("MAX {}", info.max_height());
    if cmd == "check" {
        return 0;
    }
    if !y.start_download() {
        eprintln!("ERR start failed: {:?}", y.error);
        return 6;
    }
    let mut last = -1i64;
    loop {
        let snap = y.jobs.lock().map(|j| j.clone()).unwrap_or_default();
        if let Some(j) = snap.last() {
            let pct = (j.percent * 10.0) as i64;
            if pct != last {
                last = pct;
                println!(
                    "PROGRESS {:.1}% {} {} {} / {}",
                    j.percent, j.speed, j.eta, j.downloaded, j.total
                );
            }
            match j.status {
                JobStatus::Done => {
                    println!("OK {}", j.file);
                    println!("SIZE {}", j.size);
                    return 0;
                }
                JobStatus::Error => {
                    eprintln!("DL-ERR {:?}", j.error);
                    return 7;
                }
                JobStatus::Canceled => {
                    eprintln!("CANCELED");
                    return 8;
                }
                _ => {}
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_format_id_names() {
        assert!(is_intermediate("STG vs Inks [qE2].f298.mp4"));
        assert!(is_intermediate("x.f140.m4a"));
        assert!(!is_intermediate("STG vs Inks [qE2].mp4"));
        assert!(!is_intermediate("lecture final.mp4"));
        assert_eq!(strip_intermediate("STG vs Inks [qE2].f298.mp4"), "STG vs Inks [qE2].mp4");
        assert_eq!(strip_intermediate("plain.mp4"), "plain.mp4");
    }

    #[test]
    fn clean_name_strips_format_and_adds_extension() {
        let dir = std::env::temp_dir().join("idmrs-clean-name-test");
        let _ = std::fs::create_dir_all(&dir);
        let a = dir.join("Clip [Q1].f298.mp4");
        std::fs::write(&a, b"x").unwrap();
        let fixed = clean_name(a.clone());
        assert_eq!(fixed.file_name().unwrap().to_string_lossy(), "Clip [Q1].mp4");
        assert!(fixed.exists());

        let b = dir.join("no-extension-file");
        std::fs::write(&b, b"x").unwrap();
        let fixed_b = clean_name(b);
        assert_eq!(fixed_b.file_name().unwrap().to_string_lossy(), "no-extension-file.mp4");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
