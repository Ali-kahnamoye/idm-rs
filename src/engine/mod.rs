pub mod http;

use crate::model::*;
use crate::util;
use futures_util::StreamExt;
use http::{build_client, friendly, Lane};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};
use tokio::task::JoinSet;

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();

pub fn init_log(path: PathBuf) {
    let _ = LOG_PATH.set(path);
}

pub fn log_line(msg: &str) {
    if let Some(p) = LOG_PATH.get() {
        if let Ok(meta) = std::fs::metadata(p) {
            if meta.len() > 3_000_000 {
                let _ = std::fs::remove_file(p);
            }
        }
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = writeln!(
                f,
                "{} {}",
                chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
                msg
            );
        }
    }
}

#[derive(Clone)]
pub struct Paths {
    pub data: PathBuf,
    pub queue: PathBuf,
    pub history: PathBuf,
    pub settings: PathBuf,
    pub log: PathBuf,
}

impl Paths {
    pub fn resolve(over: Option<PathBuf>) -> Paths {
        let base = over
            .or_else(|| {
                std::env::var("APPDATA")
                    .ok()
                    .map(|p| PathBuf::from(p).join("IDM-RS"))
            })
            .or_else(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(|x| x.to_path_buf()))
            })
            .unwrap_or_else(|| PathBuf::from("."));
        let _ = std::fs::create_dir_all(&base);
        Paths {
            queue: base.join("queue.json"),
            history: base.join("history.json"),
            settings: base.join("settings.json"),
            log: base.join("idm-rs.log"),
            data: base,
        }
    }
}

fn part_path(dir: &Path, file: &str, created: i64) -> PathBuf {
    dir.join(format!("{}.{}.idmrs.part", file, created))
}
fn side_path(dir: &Path, file: &str, created: i64) -> PathBuf {
    dir.join(format!("{}.{}.idmrs", file, created))
}

fn write_atomic(path: &Path, data: &str) {
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, data).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

fn save_json<T: serde::Serialize>(path: &Path, value: &T) {
    if let Ok(s) = serde_json::to_string_pretty(value) {
        write_atomic(path, &s);
    }
}

fn load_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let s = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&s).ok()
}

pub fn build_lanes(settings: &Settings) -> Vec<Arc<Lane>> {
    let mut out: Vec<Arc<Lane>> = Vec::new();
    match build_client(settings, None) {
        Ok(c) => out.push(Arc::new(Lane {
            label: "Default".into(),
            bind: String::new(),
            client: c,
        })),
        Err(e) => log_line(&format!("default lane: {}", e)),
    }
    for l in settings.lanes.iter().filter(|l| l.enabled) {
        match build_client(settings, Some(l)) {
            Ok(c) => {
                let tag = if !l.bind_ip.trim().is_empty() {
                    l.bind_ip.trim().to_string()
                } else {
                    l.proxy.trim().to_string()
                };
                out.push(Arc::new(Lane {
                    label: if l.name.trim().is_empty() {
                        tag.clone()
                    } else {
                        l.name.trim().to_string()
                    },
                    bind: tag,
                    client: c,
                }))
            }
            Err(e) => log_line(&format!("lane '{}': {}", l.name, e)),
        }
    }
    out
}

pub struct Limiter {
    rate: u64,
    base: Instant,
    next_ns: AtomicU64,
}

impl Limiter {
    pub fn new(rate_bps: u64) -> Self {
        Limiter {
            rate: rate_bps.max(1),
            base: Instant::now(),
            next_ns: AtomicU64::new(0),
        }
    }

    pub async fn acquire(&self, bytes: u64, dl: &Download) {
        let cost = ((bytes as u128 * 1_000_000_000u128) / self.rate as u128).max(1) as u64;
        let now = self.base.elapsed().as_nanos() as u64;
        let mut cur = self.next_ns.load(Ordering::Relaxed);
        let mut wait_ns = 0u64;
        for _ in 0..64 {
            let start = cur.max(now);
            let new = start.saturating_add(cost);
            match self.next_ns.compare_exchange_weak(
                cur,
                new,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    wait_ns = start.saturating_sub(now);
                    break;
                }
                Err(v) => cur = v,
            }
        }
        let mut remaining = wait_ns;
        while remaining > 0 {
            if dl.canceled.load(Ordering::Relaxed) || dl.paused.load(Ordering::Relaxed) {
                return;
            }
            let step = remaining.min(80_000_000);
            tokio::time::sleep(Duration::from_nanos(step)).await;
            remaining -= step;
        }
    }
}

fn make_limiter(kbps: u32) -> Option<Arc<Limiter>> {
    if kbps == 0 {
        None
    } else {
        Some(Arc::new(Limiter::new(kbps as u64 * 1024)))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum SegEnd {
    Done,
    Paused,
    Canceled,
}

enum RunEnd {
    Done,
    Paused,
    Canceled,
    Failed(String),
}

struct ActiveGuard(Arc<Download>);
impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.active_segs.fetch_sub(1, Ordering::Relaxed);
    }
}

fn write_all_at(file: &std::fs::File, mut buf: &[u8], mut off: u64) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        let n = file.seek_write(buf, off)?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::WriteZero,
                "short write",
            ));
        }
        buf = &buf[n..];
        off += n as u64;
    }
    Ok(())
}

pub fn plan_segments(total: u64, conns: u32) -> Vec<Seg> {
    if total == 0 {
        return vec![];
    }
    let min_chunk: u64 = 512 * 1024;
    let mut count = conns.clamp(1, 32) as u64;
    let max_by_size = (total / min_chunk).max(1);
    if count > max_by_size {
        count = max_by_size;
    }
    let chunk = total / count;
    let mut segs = Vec::new();
    for i in 0..count {
        let start = i * chunk;
        let end = if i + 1 == count { total - 1 } else { start + chunk - 1 };
        segs.push(Seg {
            start,
            end,
            done: 0,
        });
    }
    segs
}

fn add_meta_headers(mut rb: reqwest::RequestBuilder, meta: &Meta) -> reqwest::RequestBuilder {
    use reqwest::header::{HeaderValue, COOKIE, REFERER, USER_AGENT};
    if !meta.referer.trim().is_empty() {
        if let Ok(v) = HeaderValue::from_str(meta.referer.trim()) {
            rb = rb.header(REFERER, v);
        }
    }
    if !meta.user_agent.trim().is_empty() {
        if let Ok(v) = HeaderValue::from_str(meta.user_agent.trim()) {
            rb = rb.header(USER_AGENT, v);
        }
    }
    if !meta.cookie.trim().is_empty() {
        if let Ok(v) = HeaderValue::from_str(meta.cookie.trim()) {
            rb = rb.header(COOKIE, v);
        }
    }
    rb
}

fn save_seg(dl: &Download, idx: usize, done: u64) {
    if let Ok(mut s) = dl.segments.lock() {
        if let Some(seg) = s.get_mut(idx) {
            seg.done = done;
        }
    }
}

async fn run_segment(
    dl: Arc<Download>,
    idx: usize,
    file: Arc<std::fs::File>,
    lanes: Vec<Arc<Lane>>,
    meta: Meta,
    start: u64,
    end: u64,
    limiter: Option<Arc<Limiter>>,
    max_retries: u32,
) -> Result<SegEnd, String> {
    let base_done = dl
        .segments
        .lock()
        .ok()
        .and_then(|s| s.get(idx).map(|x| x.done))
        .unwrap_or(0);
    let mut pos = start + base_done;
    let mut attempt: u32 = 0;
    let mut stall: u32 = 0;
    let mut last_err = String::new();
    let mut saved_at = pos;
    dl.active_segs.fetch_add(1, Ordering::Relaxed);
    let _guard = ActiveGuard(dl.clone());

    if pos > end {
        return Ok(SegEnd::Done);
    }

    loop {
        if dl.canceled.load(Ordering::Relaxed) || dl.abort.load(Ordering::Relaxed) {
            save_seg(&dl, idx, pos - start);
            return Ok(SegEnd::Canceled);
        }
        if dl.paused.load(Ordering::Relaxed) {
            save_seg(&dl, idx, pos - start);
            return Ok(SegEnd::Paused);
        }
        let lane = lanes[(idx + attempt as usize) % lanes.len()].clone();
        let mut rb = lane
            .client
            .get(&dl.url)
            .header(reqwest::header::RANGE, format!("bytes={}-{}", pos, end))
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
            .header(reqwest::header::ACCEPT, "*/*");
        if !meta.etag.trim().is_empty() {
            if let Ok(v) = reqwest::header::HeaderValue::from_str(meta.etag.trim()) {
                rb = rb.header(reqwest::header::IF_RANGE, v);
            }
        }
        rb = add_meta_headers(rb, &meta);

        match rb.send().await {
            Ok(resp) => {
                let st = resp.status();
                if st.as_u16() == 206 {
                    let mut stream = resp.bytes_stream();
                    let mut got: u64 = 0;
                    let mut stream_err: Option<String> = None;
                    while let Some(item) = stream.next().await {
                        if dl.canceled.load(Ordering::Relaxed) || dl.abort.load(Ordering::Relaxed) {
                            save_seg(&dl, idx, pos - start);
                            return Ok(SegEnd::Canceled);
                        }
                        if dl.paused.load(Ordering::Relaxed) {
                            save_seg(&dl, idx, pos - start);
                            return Ok(SegEnd::Paused);
                        }
                        match item {
                            Ok(bytes) => {
                                let n = bytes.len() as u64;
                                if n == 0 {
                                    continue;
                                }
                                if let Err(e) = write_all_at(&file, &bytes, pos) {
                                    save_seg(&dl, idx, pos - start);
                                    return Err(format!("Disk write failed: {}", e));
                                }
                                pos += n;
                                got += n;
                                dl.done.fetch_add(n, Ordering::Relaxed);
                                if let Some(l) = &limiter {
                                    l.acquire(n, &dl).await;
                                }
                                if pos > end {
                                    break;
                                }
                                if pos - saved_at > 2 * 1024 * 1024 {
                                    save_seg(&dl, idx, pos - start);
                                    saved_at = pos;
                                }
                            }
                            Err(e) => {
                                stream_err = Some(friendly(&e));
                                break;
                            }
                        }
                    }
                    if pos > end {
                        save_seg(&dl, idx, pos - start);
                        return Ok(SegEnd::Done);
                    }
                    if let Some(e) = stream_err {
                        last_err = e;
                        attempt += 1;
                        dl.retries.fetch_add(1, Ordering::Relaxed);
                    } else if got == 0 {
                        stall += 1;
                        last_err = "Server closed the connection without data".into();
                    } else {
                        // Made progress but the range ended early: continue without penalty.
                        stall = 0;
                    }
                } else if st.as_u16() == 200 {
                    return Err(
                        "Server ignored the Range request (multi-connection not possible)".into(),
                    );
                } else if st.as_u16() == 416 {
                    save_seg(&dl, idx, pos - start);
                    return Ok(SegEnd::Done);
                } else {
                    last_err = format!("HTTP {}", st.as_u16());
                    attempt += 1;
                    dl.retries.fetch_add(1, Ordering::Relaxed);
                }
            }
            Err(e) => {
                last_err = friendly(&e);
                attempt += 1;
                dl.retries.fetch_add(1, Ordering::Relaxed);
            }
        }

        if attempt > max_retries || stall > max_retries {
            save_seg(&dl, idx, pos - start);
            return Err(if last_err.is_empty() {
                "Connection failed".into()
            } else {
                last_err
            });
        }
        let backoff = 400u64.saturating_mul(1u64 << attempt.min(5));
        tokio::time::sleep(Duration::from_millis(backoff)).await;
    }
}

#[derive(Clone)]
pub struct AddReq {
    pub url: String,
    pub dir: Option<String>,
    pub file: Option<String>,
    pub conns: Option<u32>,
    pub meta: Meta,
    pub start: bool,
}

pub struct Manager {
    pub rt: tokio::runtime::Runtime,
    pub tasks: Mutex<Vec<Arc<Download>>>,
    pub settings: Mutex<Settings>,
    pub history: Mutex<Vec<HistoryItem>>,
    pub paths: Paths,
    pub next_id: AtomicU64,
    pub total_speed: AtomicU64,
    pub session_bytes: AtomicU64,
    pub limiter: Mutex<Option<Arc<Limiter>>>,
    pub lanes: RwLock<Vec<Arc<Lane>>>,
    pub sched_inside: AtomicBool,
    pub speed_samples: Mutex<Vec<f32>>,
}

impl Manager {
    pub fn new() -> Arc<Self> {
        Self::new_with(None, None)
    }

    pub fn new_with(settings_override: Option<Settings>, data_dir: Option<PathBuf>) -> Arc<Self> {
        let paths = Paths::resolve(data_dir);
        init_log(paths.log.clone());
        let settings = settings_override
            .or_else(|| load_json::<Settings>(&paths.settings))
            .unwrap_or_default();
        let history = load_json::<Vec<HistoryItem>>(&paths.history).unwrap_or_default();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .thread_name("idm-rs-io")
            .build()
            .expect("runtime");
        let lanes = build_lanes(&settings);
        let limiter = make_limiter(settings.speed_limit_kbps);
        let mgr = Arc::new(Manager {
            rt,
            tasks: Mutex::new(Vec::new()),
            settings: Mutex::new(settings),
            history: Mutex::new(history),
            paths,
            next_id: AtomicU64::new(util::now_secs() as u64 * 1000),
            total_speed: AtomicU64::new(0),
            session_bytes: AtomicU64::new(0),
            limiter: Mutex::new(limiter),
            lanes: RwLock::new(lanes),
            sched_inside: AtomicBool::new(false),
            speed_samples: Mutex::new(Vec::new()),
        });
        mgr.restore_queue();
        mgr.spawn_ticker();
        mgr
    }

    fn restore_queue(self: &Arc<Self>) {
        if let Some(list) = load_json::<Vec<SavedTask>>(&self.paths.queue) {
            let mut tasks = self.tasks.lock().unwrap();
            for st in list {
                let id = self.next_id.fetch_add(1, Ordering::Relaxed);
                let d = Arc::new(Download::new(
                    id,
                    st.url,
                    st.file,
                    st.dir,
                    st.conns,
                    st.meta,
                    st.created,
                ));
                d.auto_name.store(false, Ordering::Relaxed);
                d.total.store(st.total, Ordering::Relaxed);
                d.done.store(st.done, Ordering::Relaxed);
                *d.segments.lock().unwrap() = st.segments;
                let status = match st.status {
                    Status::Connecting | Status::Downloading => Status::Paused,
                    other => other,
                };
                d.set_status(status);
                if status == Status::Paused {
                    d.paused.store(true, Ordering::Relaxed);
                }
                tasks.push(d);
            }
        }
    }

    fn spawn_ticker(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        self.rt.spawn(async move {
            let mut prev: HashMap<u64, u64> = HashMap::new();
            let mut tick: u64 = 0;
            loop {
                tokio::time::sleep(Duration::from_millis(500)).await;
                let Some(me) = weak.upgrade() else {
                    break;
                };
                me.tick(&mut prev);
                tick += 1;
                if tick % 10 == 0 {
                    me.save_queue();
                    for t in me.snapshot() {
                        if t.status().active() {
                            me.save_sidecar(&t);
                        }
                    }
                }
                if tick % 8 == 0 {
                    me.check_scheduler();
                }
            }
        });
    }

    fn tick(self: &Arc<Self>, prev: &mut HashMap<u64, u64>) {
        let tasks = self.snapshot();
        let mut total: u64 = 0;
        let mut delta_sum: u64 = 0;
        for t in &tasks {
            let d = t.done();
            let p = *prev.get(&t.id).unwrap_or(&d);
            prev.insert(t.id, d);
            let delta = d.saturating_sub(p);
            delta_sum += delta;
            let sp = delta.saturating_mul(2);
            if t.status().active() {
                t.speed.store(sp, Ordering::Relaxed);
                let sz = t.total();
                let eta = if sp > 0 && sz > d { (sz - d) / sp } else { 0 };
                t.eta.store(eta, Ordering::Relaxed);
                total += sp;
            } else {
                t.speed.store(0, Ordering::Relaxed);
            }
            if let Some(inst) = *t.start_instant.lock().unwrap() {
                t.elapsed_secs.store(inst.elapsed().as_secs(), Ordering::Relaxed);
            }
        }
        prev.retain(|k, _| tasks.iter().any(|t| t.id == *k));
        self.total_speed.store(total, Ordering::Relaxed);
        if delta_sum > 0 {
            self.session_bytes.fetch_add(delta_sum, Ordering::Relaxed);
        }
        {
            let mut s = self.speed_samples.lock().unwrap();
            s.push(total as f32);
            if s.len() > 120 {
                s.remove(0);
            }
        }
        self.start_next();
    }

    pub fn snapshot(&self) -> Vec<Arc<Download>> {
        self.tasks.lock().unwrap().clone()
    }

    pub fn get(&self, id: u64) -> Option<Arc<Download>> {
        self.tasks
            .lock()
            .unwrap()
            .iter()
            .find(|t| t.id == id)
            .cloned()
    }

    pub fn add(self: &Arc<Self>, req: AddReq) -> Vec<Arc<Download>> {
        let settings = self.settings.lock().unwrap().clone();
        let urls = util::expand_batch(req.url.trim());
        let mut out = Vec::new();
        for u in urls {
            if !util::is_http_url(&u) {
                continue;
            }
            let name = req
                .file
                .clone()
                .filter(|f| !f.trim().is_empty())
                .map(|f| util::sanitize_name(&f))
                .or_else(|| util::filename_from_url(&u))
                .unwrap_or_else(|| format!("download-{}", util::now_secs()));
            let base_dir = req
                .dir
                .clone()
                .filter(|d| !d.trim().is_empty())
                .unwrap_or_else(|| settings.download_dir.clone());
            let mut dir = PathBuf::from(&base_dir);
            if settings.categorize {
                dir = dir.join(util::category_for(&name));
            }
            let _ = std::fs::create_dir_all(&dir);
            let id = self.next_id.fetch_add(1, Ordering::Relaxed);
            let created = util::now_secs();
            let conns = req.conns.unwrap_or(settings.default_conns);
            let d = Arc::new(Download::new(
                id,
                u.clone(),
                name,
                dir.to_string_lossy().to_string(),
                conns,
                req.meta.clone(),
                created,
            ));
            d.auto_name.store(req.file.is_none(), Ordering::Relaxed);
            d.set_status(Status::Queued);
            self.tasks.lock().unwrap().push(d.clone());
            out.push(d);
        }
        self.save_queue();
        if req.start {
            self.start_next();
        }
        out
    }

    pub fn start(self: &Arc<Self>, dl: &Arc<Download>) {
        if dl.starting.swap(true, Ordering::Relaxed) {
            return;
        }
        if dl.status().finished() {
            dl.starting.store(false, Ordering::Relaxed);
            return;
        }
        dl.paused.store(false, Ordering::Relaxed);
        dl.canceled.store(false, Ordering::Relaxed);
        dl.abort.store(false, Ordering::Relaxed);
        *dl.error.lock().unwrap() = None;
        dl.set_status(Status::Connecting);
        dl.mark_start();
        let me = self.clone();
        let d = dl.clone();
        self.rt.spawn(async move {
            me.run_task(d).await;
        });
    }

    pub fn start_next(self: &Arc<Self>) {
        let settings = self.settings.lock().unwrap().clone();
        if !settings.auto_start {
            return;
        }
        let maxc = settings.max_concurrent.max(1);
        loop {
            let active = self
                .tasks
                .lock()
                .unwrap()
                .iter()
                .filter(|t| t.status().active())
                .count() as u32;
            if active >= maxc {
                return;
            }
            let cand = {
                let ts = self.tasks.lock().unwrap();
                ts.iter()
                    .find(|t| t.status() == Status::Queued && !t.starting.load(Ordering::Relaxed))
                    .cloned()
            };
            match cand {
                Some(d) => {
                    if d.starting.load(Ordering::Relaxed) {
                        return;
                    }
                    self.start(&d);
                }
                None => return,
            }
        }
    }

    pub fn pause(self: &Arc<Self>, id: u64) {
        if let Some(d) = self.get(id) {
            if d.status().active() || d.status() == Status::Queued {
                d.paused.store(true, Ordering::Relaxed);
                d.speed.store(0, Ordering::Relaxed);
                d.eta.store(0, Ordering::Relaxed);
                d.set_status(Status::Paused);
            }
        }
    }

    pub fn resume(self: &Arc<Self>, id: u64) {
        if let Some(d) = self.get(id) {
            if d.status() == Status::Completed || d.status() == Status::Canceled {
                return;
            }
            d.paused.store(false, Ordering::Relaxed);
            if d.starting.load(Ordering::Relaxed) {
                return; // run_task will notice and restart
            }
            d.set_status(Status::Queued);
            self.start(&d);
        }
    }

    pub fn pause_all(&self) {
        for t in self.snapshot() {
            if t.status().active() {
                t.paused.store(true, Ordering::Relaxed);
                t.set_status(Status::Paused);
            }
        }
    }

    pub fn resume_all(self: &Arc<Self>) {
        for t in self.snapshot() {
            if t.status() == Status::Paused || t.status() == Status::Error {
                t.paused.store(false, Ordering::Relaxed);
                if !t.starting.load(Ordering::Relaxed) {
                    t.set_status(Status::Queued);
                }
            }
        }
        self.start_next();
    }

    pub fn retry(self: &Arc<Self>, id: u64) {
        if let Some(d) = self.get(id) {
            if d.status() == Status::Error || d.status() == Status::Paused {
                *d.error.lock().unwrap() = None;
                d.paused.store(false, Ordering::Relaxed);
                d.abort.store(false, Ordering::Relaxed);
                d.canceled.store(false, Ordering::Relaxed);
                d.set_status(Status::Queued);
                self.start(&d);
            }
        }
    }

    pub fn cancel(self: &Arc<Self>, id: u64) {
        if let Some(d) = self.get(id) {
            d.canceled.store(true, Ordering::Relaxed);
            d.paused.store(true, Ordering::Relaxed);
            d.abort.store(true, Ordering::Relaxed);
            d.set_status(Status::Canceled);
            d.speed.store(0, Ordering::Relaxed);
            self.tasks.lock().unwrap().retain(|t| t.id != id);
            let me = self.clone();
            let d2 = d.clone();
            self.rt.spawn(async move {
                tokio::time::sleep(Duration::from_millis(400)).await;
                me.cleanup_files(&d2);
            });
            self.save_queue();
            self.start_next();
        }
    }

    pub fn remove(&self, id: u64, delete_files: bool) {
        let found = self.get(id);
        if let Some(d) = &found {
            if d.status().active() {
                d.canceled.store(true, Ordering::Relaxed);
                d.paused.store(true, Ordering::Relaxed);
                d.abort.store(true, Ordering::Relaxed);
            }
            self.tasks.lock().unwrap().retain(|t| t.id != id);
            if delete_files {
                self.cleanup_files(d);
            }
        }
        self.save_queue();
    }

    pub fn clear_finished(&self) {
        self.tasks
            .lock()
            .unwrap()
            .retain(|t| !t.status().finished());
        self.save_queue();
    }

    fn cleanup_files(&self, dl: &Arc<Download>) {
        let dir = PathBuf::from(&dl.dir);
        let name = dl.file_name();
        let _ = std::fs::remove_file(part_path(&dir, &name, dl.created));
        let _ = std::fs::remove_file(side_path(&dir, &name, dl.created));
    }

    pub fn save_sidecar(&self, dl: &Arc<Download>) {
        let dir = PathBuf::from(&dl.dir);
        let side = side_path(&dir, &dl.file_name(), dl.created);
        save_json(&side, &dl.to_saved());
    }

    pub fn save_queue(&self) {
        let tasks = self.snapshot();
        let mut list = Vec::new();
        for t in tasks {
            if !t.status().finished() {
                list.push(t.to_saved());
            }
        }
        save_json(&self.paths.queue, &list);
    }

    pub fn save_history(&self) {
        save_json(&self.paths.history, &*self.history.lock().unwrap());
    }

    pub fn save_settings(&self) {
        save_json(&self.paths.settings, &*self.settings.lock().unwrap());
    }

    pub fn set_settings(&self, s: Settings) {
        let (changed, lanes_changed, limiter_changed) = {
            let cur = self.settings.lock().unwrap();
            (
                *cur != s,
                cur.lanes != s.lanes || cur.user_agent != s.user_agent,
                cur.speed_limit_kbps != s.speed_limit_kbps,
            )
        };
        if !changed {
            return;
        }
        if lanes_changed {
            *self.lanes.write().unwrap() = build_lanes(&s);
        }
        if limiter_changed {
            *self.limiter.lock().unwrap() = make_limiter(s.speed_limit_kbps);
        }
        *self.settings.lock().unwrap() = s.clone();
        self.save_settings();
    }

    fn check_scheduler(self: &Arc<Self>) {
        let s = self.settings.lock().unwrap().clone();
        if !s.scheduler_enabled {
            self.sched_inside.store(false, Ordering::Relaxed);
            return;
        }
        let now = chrono::Local::now();
        use chrono::Timelike;
        let mins = now.hour() as i64 * 60 + now.minute() as i64;
        let (sh, sm) = util::parse_hhmm(&s.schedule_start).unwrap_or((1, 0));
        let (eh, em) = util::parse_hhmm(&s.schedule_stop).unwrap_or((7, 0));
        let start = sh as i64 * 60 + sm as i64;
        let end = eh as i64 * 60 + em as i64;
        let inside = if start <= end {
            mins >= start && mins < end
        } else {
            mins >= start || mins < end
        };
        let was = self.sched_inside.swap(inside, Ordering::Relaxed);
        if inside && !was {
            log_line("scheduler: window opened");
            self.start_next();
        } else if !inside && was {
            log_line("scheduler: window closed, pausing all");
            self.pause_all();
        }
    }

    async fn run_task(self: Arc<Self>, dl: Arc<Download>) {
        let res = self.download_inner(&dl).await;
        dl.starting.store(false, Ordering::Relaxed);
        match res {
            RunEnd::Done => {
                let total = dl.total();
                dl.done.store(total, Ordering::Relaxed);
                dl.speed.store(0, Ordering::Relaxed);
                dl.eta.store(0, Ordering::Relaxed);
                *dl.finished.lock().unwrap() = Some(util::now_secs());
                dl.set_status(Status::Completed);
                dl.active_segs.store(0, Ordering::Relaxed);
                let secs = dl.elapsed();
                {
                    let mut h = self.history.lock().unwrap();
                    h.insert(
                        0,
                        HistoryItem {
                            url: dl.url.clone(),
                            path: dl.path_string(),
                            size: total,
                            secs,
                            finished: util::now_secs(),
                        },
                    );
                    h.truncate(500);
                }
                self.save_history();
                log_line(&format!("completed {} ({} bytes)", dl.url, total));
            }
            RunEnd::Paused => {
                dl.speed.store(0, Ordering::Relaxed);
                dl.eta.store(0, Ordering::Relaxed);
                dl.active_segs.store(0, Ordering::Relaxed);
                dl.set_status(Status::Paused);
                self.save_sidecar(&dl);
            }
            RunEnd::Canceled => {
                dl.speed.store(0, Ordering::Relaxed);
                dl.eta.store(0, Ordering::Relaxed);
                dl.active_segs.store(0, Ordering::Relaxed);
                dl.set_status(Status::Canceled);
                self.cleanup_files(&dl);
            }
            RunEnd::Failed(e) => {
                log_line(&format!("failed {}: {}", dl.url, e));
                *dl.error.lock().unwrap() = Some(e);
                dl.speed.store(0, Ordering::Relaxed);
                dl.eta.store(0, Ordering::Relaxed);
                dl.active_segs.store(0, Ordering::Relaxed);
                dl.set_status(Status::Error);
                self.save_sidecar(&dl);
            }
        }
        self.save_queue();
        if dl.status() == Status::Paused
            && !dl.paused.load(Ordering::Relaxed)
            && !dl.canceled.load(Ordering::Relaxed)
        {
            self.start(&dl);
            return;
        }
        self.start_next();
    }

    async fn download_inner(self: &Arc<Self>, dl: &Arc<Download>) -> RunEnd {
        let settings = self.settings.lock().unwrap().clone();
        let mut meta = dl.meta.lock().unwrap().clone();
        let lanes = self.lanes.read().unwrap().clone();
        if lanes.is_empty() {
            return RunEnd::Failed("No network lane available".into());
        }
        let dir = PathBuf::from(&dl.dir);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return RunEnd::Failed(format!("Cannot create folder: {}", e));
        }

        let mut total = dl.total();
        let mut segs = dl.segments.lock().unwrap().clone();
        let mut part = part_path(&dir, &dl.file_name(), dl.created);
        let mut side = side_path(&dir, &dl.file_name(), dl.created);
        let mut resuming = total > 0 && !segs.is_empty() && part.exists();
        if resuming {
            let len = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            if len != total {
                resuming = false;
            }
        }

        if !resuming {
            let info = match http::probe(&lanes[0].client, &dl.url, &meta).await {
                Ok(i) => i,
                Err(e) => {
                    if dl.canceled.load(Ordering::Relaxed) {
                        return RunEnd::Canceled;
                    }
                    if dl.paused.load(Ordering::Relaxed) {
                        return RunEnd::Paused;
                    }
                    return RunEnd::Failed(e);
                }
            };
            if let Some(f) = &info.filename {
                if dl.auto_name.load(Ordering::Relaxed) {
                    dl.set_file_name(f);
                }
            }
            if !info.content_type.is_empty() {
                meta.content_type = info.content_type.clone();
            }
            // A URL (e.g. a googlevideo stream) often carries no extension, and Windows then
            // cannot pick a player for the file. Give it the one the server just told us.
            if let Some(ext) = util::ext_from_content_type(&info.content_type) {
                let name = dl.file_name();
                if !util::has_media_ext(&name) {
                    dl.set_file_name(&format!("{name}{ext}"));
                }
            }
            if !info.etag.is_empty() {
                meta.etag = info.etag.clone();
            }
            if !info.last_modified.is_empty() {
                meta.last_modified = info.last_modified.clone();
            }
            *dl.meta.lock().unwrap() = meta.clone();
            part = part_path(&dir, &dl.file_name(), dl.created);
            side = side_path(&dir, &dl.file_name(), dl.created);
            total = info.size.unwrap_or(0);
            dl.total.store(total, Ordering::Relaxed);
            dl.done.store(0, Ordering::Relaxed);
            let _ = std::fs::remove_file(&side);

            if !info.ranges || total == 0 {
                return self.run_sequential(dl, lanes, meta, &part).await;
            }
            segs = plan_segments(total, dl.conns);
            *dl.segments.lock().unwrap() = segs.clone();
        }

        let file = match std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(&part)
        {
            Ok(f) => Arc::new(f),
            Err(e) => return RunEnd::Failed(format!("Cannot open file: {}", e)),
        };
        if total > 0 {
            if let Err(e) = file.set_len(total) {
                return RunEnd::Failed(format!("Cannot allocate file: {}", e));
            }
        }
        let done0: u64 = segs.iter().map(|s| s.done).sum();
        dl.done.store(done0, Ordering::Relaxed);
        dl.active_segs.store(0, Ordering::Relaxed);

        let limiter = self.limiter.lock().unwrap().clone();
        let retries = settings.max_retries.max(1);
        let mut set: JoinSet<Result<SegEnd, String>> = JoinSet::new();
        for (i, seg) in segs.iter().enumerate() {
            if seg.done >= seg.len() {
                continue;
            }
            let d2 = dl.clone();
            let f2 = file.clone();
            let l2 = lanes.clone();
            let m2 = meta.clone();
            let lim2 = limiter.clone();
            let (s, e) = (seg.start, seg.end);
            set.spawn(async move {
                run_segment(d2, i, f2, l2, m2, s, e, lim2, retries).await
            });
        }

        let mut paused = false;
        let mut canceled = false;
        let mut err: Option<String> = None;
        while let Some(res) = set.join_next().await {
            match res {
                Ok(Ok(SegEnd::Done)) => {}
                Ok(Ok(SegEnd::Paused)) => paused = true,
                Ok(Ok(SegEnd::Canceled)) => canceled = true,
                Ok(Err(e)) => {
                    if err.is_none() {
                        err = Some(e);
                    }
                    dl.abort.store(true, Ordering::Relaxed);
                }
                Err(e) => {
                    if err.is_none() {
                        err = Some(format!("Worker error: {}", e));
                    }
                }
            }
        }
        drop(set);
        dl.abort.store(false, Ordering::Relaxed);

        if let Some(e) = err {
            self.save_sidecar(dl);
            return RunEnd::Failed(e);
        }
        if canceled || dl.canceled.load(Ordering::Relaxed) {
            return RunEnd::Canceled;
        }
        if paused || dl.paused.load(Ordering::Relaxed) {
            return RunEnd::Paused;
        }
        let complete = dl.segments.lock().unwrap().iter().all(|s| s.done >= s.len());
        if !complete {
            self.save_sidecar(dl);
            return RunEnd::Failed("Download incomplete, resume to continue".into());
        }

        let _ = file.sync_all();
        drop(file);
        self.finalize(dl, &dir, &part, &side, total, &meta).await
    }

    async fn run_sequential(
        self: &Arc<Self>,
        dl: &Arc<Download>,
        lanes: Vec<Arc<Lane>>,
        meta: Meta,
        part: &Path,
    ) -> RunEnd {
        let settings = self.settings.lock().unwrap().clone();
        let limiter = self.limiter.lock().unwrap().clone();
        let retries = settings.max_retries.max(1);
        let mut attempt = 0u32;
        loop {
            if dl.canceled.load(Ordering::Relaxed) {
                return RunEnd::Canceled;
            }
            if dl.paused.load(Ordering::Relaxed) {
                return RunEnd::Paused;
            }
            let file = match std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .read(true)
                .truncate(true)
                .open(part)
            {
                Ok(f) => f,
                Err(e) => return RunEnd::Failed(format!("Cannot open file: {}", e)),
            };
            dl.done.store(0, Ordering::Relaxed);
            let lane = lanes[attempt as usize % lanes.len()].clone();
            let rb = add_meta_headers(
                lane.client
                    .get(&dl.url)
                    .header(reqwest::header::ACCEPT_ENCODING, "identity"),
                &meta,
            );
            match rb.send().await {
                Ok(resp) => {
                    if !resp.status().is_success() {
                        if attempt >= retries {
                            return RunEnd::Failed(format!("HTTP {}", resp.status().as_u16()));
                        }
                        attempt += 1;
                        dl.retries.fetch_add(1, Ordering::Relaxed);
                        tokio::time::sleep(Duration::from_millis(600 * attempt as u64)).await;
                        continue;
                    }
                    let mut stream = resp.bytes_stream();
                    let mut pos = 0u64;
                    let mut failed: Option<String> = None;
                    while let Some(item) = stream.next().await {
                        if dl.canceled.load(Ordering::Relaxed) {
                            return RunEnd::Canceled;
                        }
                        if dl.paused.load(Ordering::Relaxed) {
                            return RunEnd::Paused;
                        }
                        match item {
                            Ok(bytes) => {
                                if let Err(e) = write_all_at(&file, &bytes, pos) {
                                    return RunEnd::Failed(format!("Disk write failed: {}", e));
                                }
                                let n = bytes.len() as u64;
                                pos += n;
                                dl.done.fetch_add(n, Ordering::Relaxed);
                                if let Some(l) = &limiter {
                                    l.acquire(n, dl).await;
                                }
                            }
                            Err(e) => {
                                failed = Some(friendly(&e));
                                break;
                            }
                        }
                    }
                    match failed {
                        None => {
                            dl.total.store(pos, Ordering::Relaxed);
                            let _ = file.sync_all();
                            drop(file);
                            let side = side_path(
                                &PathBuf::from(&dl.dir),
                                &dl.file_name(),
                                dl.created,
                            );
                            return self.finalize(dl, part.parent().unwrap_or(Path::new(".")), part, &side, pos, &meta).await;
                        }
                        Some(e) => {
                            if attempt >= retries {
                                return RunEnd::Failed(e);
                            }
                            attempt += 1;
                            dl.retries.fetch_add(1, Ordering::Relaxed);
                            tokio::time::sleep(Duration::from_millis(600 * attempt as u64)).await;
                        }
                    }
                }
                Err(e) => {
                    if attempt >= retries {
                        return RunEnd::Failed(friendly(&e));
                    }
                    attempt += 1;
                    dl.retries.fetch_add(1, Ordering::Relaxed);
                    tokio::time::sleep(Duration::from_millis(600 * attempt as u64)).await;
                }
            }
        }
    }

    async fn finalize(
        self: &Arc<Self>,
        dl: &Arc<Download>,
        dir: &Path,
        part: &Path,
        side: &Path,
        total: u64,
        meta: &Meta,
    ) -> RunEnd {
        if total > 0 {
            if let Ok(f) = std::fs::OpenOptions::new().write(true).open(part) {
                let _ = f.set_len(total);
                let _ = f.sync_all();
            }
        }
        let final_path = util::unique_path(dir, &dl.file_name());
        if let Err(e) = std::fs::rename(part, &final_path) {
            return RunEnd::Failed(format!("Cannot finalize file: {}", e));
        }
        let _ = std::fs::remove_file(side);
        *dl.path_final.lock().unwrap() = Some(final_path.to_string_lossy().to_string());
        dl.done.store(total.max(dl.done()), Ordering::Relaxed);
        if !meta.checksum.trim().is_empty() {
            match util::sha256_file(&final_path) {
                Ok(h) => {
                    if h.eq_ignore_ascii_case(meta.checksum.trim()) {
                        log_line("checksum verified");
                    } else {
                        return RunEnd::Failed(format!(
                            "Checksum mismatch: got {}",
                            &h[..h.len().min(16)]
                        ));
                    }
                }
                Err(e) => return RunEnd::Failed(format!("Checksum read failed: {}", e)),
            }
        }
        RunEnd::Done
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        let tasks = self.tasks.lock().map(|t| t.clone()).unwrap_or_default();
        let mut list = Vec::new();
        for t in tasks {
            if !t.status().finished() {
                list.push(t.to_saved());
            }
        }
        save_json(&self.paths.queue, &list);
        save_json(&self.paths.settings, &*self.settings.lock().unwrap());
        save_json(&self.paths.history, &*self.history.lock().unwrap());
    }
}
