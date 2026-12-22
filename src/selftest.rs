use crate::engine::{AddReq, Manager};
use crate::model::{LaneCfg, Meta, Settings, Status};
use crate::util;
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct TestServer {
    base: String,
    data: Arc<Vec<u8>>,
    sha: String,
    stop: Arc<AtomicBool>,
}

fn gen_data(size: usize, seed: u64) -> Vec<u8> {
    let mut v = vec![0u8; size];
    let mut x = seed | 1;
    for b in v.iter_mut() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *b = (x & 0xff) as u8;
    }
    v
}

fn sha_bytes(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    hex::encode(h.finalize())
}

fn parse_range(v: &str) -> Option<(u64, u64)> {
    let v = v.trim();
    let v = v.strip_prefix("bytes=")?;
    let (a, b) = v.split_once('-')?;
    let start: u64 = a.trim().parse().ok()?;
    let end: u64 = if b.trim().is_empty() {
        u64::MAX
    } else {
        b.trim().parse().ok()?
    };
    Some((start, end))
}

fn handle_conn(mut s: TcpStream, data: Arc<Vec<u8>>) {
    let _ = s.set_nodelay(true);
    let clone = match s.try_clone() {
        Ok(c) => c,
        Err(_) => return,
    };
    let mut reader = BufReader::new(clone);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let parts: Vec<String> = line.split_whitespace().map(|x| x.to_string()).collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0].clone();
    let path = parts[1].clone();
    let mut range: Option<(u64, u64)> = None;
    loop {
        let mut h = String::new();
        match reader.read_line(&mut h) {
            Ok(0) => break,
            Ok(_) => {
                if h == "\r\n" || h == "\n" {
                    break;
                }
                let low = h.to_ascii_lowercase();
                if let Some(rest) = low.strip_prefix("range:") {
                    range = parse_range(rest);
                }
            }
            Err(_) => return,
        }
    }
    let is_head = method.eq_ignore_ascii_case("HEAD");
    let norange = path.contains("norange");
    let slow = path.contains("slow");
    let flaky = path.contains("flaky");
    let total = data.len() as u64;

    let use_range = !norange && range.is_some();
    let (start, end) = if use_range {
        let (a, b) = range.unwrap();
        if a >= total {
            let head = format!(
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                total
            );
            let _ = s.write_all(head.as_bytes());
            return;
        }
        (a, b.min(total - 1))
    } else {
        (0, total - 1)
    };
    let body_len = end - start + 1;
    let mut head = String::new();
    if use_range {
        head.push_str(&format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\n",
            start, end, total
        ));
    } else {
        head.push_str("HTTP/1.1 200 OK\r\n");
    }
    head.push_str(&format!(
        "Content-Length: {}\r\nContent-Type: application/octet-stream\r\nETag: \"selftest-etag\"\r\n",
        body_len
    ));
    if !norange {
        head.push_str("Accept-Ranges: bytes\r\n");
    }
    head.push_str("Connection: close\r\n\r\n");
    if s.write_all(head.as_bytes()).is_err() {
        return;
    }
    if is_head {
        return;
    }
    let body = &data[start as usize..(end as usize + 1)];
    let chunk = 64 * 1024;
    let mut sent = 0usize;
    while sent < body.len() {
        let n = chunk.min(body.len() - sent);
        if slow {
            std::thread::sleep(Duration::from_millis(12));
        }
        if s.write_all(&body[sent..sent + n]).is_err() {
            return;
        }
        sent += n;
        if flaky && sent >= 300 * 1024 {
            // Abrupt close in the middle of the promised body.
            drop(s);
            return;
        }
    }
}

impl TestServer {
    fn start(size: usize) -> TestServer {
        let data = Arc::new(gen_data(size, 0x5eed_1234));
        let sha = sha_bytes(&data);
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let base = format!("http://{}", addr);
        let stop = Arc::new(AtomicBool::new(false));
        let d2 = data.clone();
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                if let Ok(s) = conn {
                    let d = d2.clone();
                    std::thread::spawn(move || handle_conn(s, d));
                }
            }
        });
        TestServer {
            base,
            data,
            sha,
            stop,
        }
    }
}

struct Outcome {
    name: &'static str,
    ok: bool,
    detail: String,
}

fn test_settings(dir: &Path, conns: u32) -> Settings {
    let mut s = Settings::default();
    s.download_dir = dir.to_string_lossy().to_string();
    s.categorize = false;
    s.auto_start = true;
    s.max_concurrent = 2;
    s.default_conns = conns;
    s.max_retries = 10;
    s.clipboard_watch = false;
    s
}

fn new_manager(dir: &Path, settings: Settings) -> Arc<Manager> {
    let _ = std::fs::create_dir_all(dir);
    Manager::new_with(Some(settings), Some(dir.join(".appdata")))
}

fn wait_status(mgr: &Arc<Manager>, id: u64, want: Status, timeout: Duration) -> bool {
    let t0 = Instant::now();
    while t0.elapsed() < timeout {
        if let Some(d) = mgr.get(id) {
            if d.status() == want {
                return true;
            }
        } else {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn wait_done_above(mgr: &Arc<Manager>, id: u64, bytes: u64, timeout: Duration) -> bool {
    let t0 = Instant::now();
    while t0.elapsed() < timeout {
        if let Some(d) = mgr.get(id) {
            if d.done() >= bytes {
                return true;
            }
            if d.status() == Status::Error || d.status() == Status::Completed {
                return true;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn verify_file(mgr: &Arc<Manager>, id: u64, expected_sha: &str) -> (bool, String) {
    let d = match mgr.get(id) {
        Some(d) => d,
        None => return (false, "task disappeared".into()),
    };
    let path = d.path_string();
    let p = PathBuf::from(&path);
    if !p.exists() {
        return (false, format!("file missing: {}", path));
    }
    match util::sha256_file(&p) {
        Ok(h) => {
            if h == expected_sha {
                (true, format!("sha256 ok, {} bytes", p.metadata().map(|m| m.len()).unwrap_or(0)))
            } else {
                (false, format!("sha256 mismatch: {} vs {}", &h[..16], &expected_sha[..16]))
            }
        }
        Err(e) => (false, format!("hash error: {}", e)),
    }
}

fn test_segmented(base: &Path, srv: &TestServer) -> Outcome {
    let dir = base.join("segmented");
    let mgr = new_manager(&dir, test_settings(&dir, 8));
    let dl = mgr.add(AddReq {
        url: format!("{}/file.bin", srv.base),
        dir: Some(dir.to_string_lossy().to_string()),
        file: Some("segmented.bin".into()),
        conns: Some(8),
        meta: Meta::default(),
        start: true,
    });
    let id = dl[0].id;
    let ok = wait_status(&mgr, id, Status::Completed, Duration::from_secs(90));
    if !ok {
        let st = mgr.get(id).map(|d| d.status()).unwrap_or(Status::Error);
        let err = mgr
            .get(id)
            .and_then(|d| d.error.lock().unwrap().clone())
            .unwrap_or_default();
        return Outcome {
            name: "segmented 8-connection download",
            ok: false,
            detail: format!("status {:?} err {}", st, err),
        };
    }
    let segs = mgr.get(id).unwrap().segments.lock().unwrap().len();
    let (sha_ok, detail) = verify_file(&mgr, id, &srv.sha);
    Outcome {
        name: "segmented 8-connection download",
        ok: sha_ok && segs >= 2,
        detail: format!("{} segments; {}", segs, detail),
    }
}

fn test_resume(base: &Path, srv: &TestServer) -> Outcome {
    let dir = base.join("resume");
    let mgr = new_manager(&dir, test_settings(&dir, 4));
    let dl = mgr.add(AddReq {
        url: format!("{}/slow.bin", srv.base),
        dir: Some(dir.to_string_lossy().to_string()),
        file: Some("resume.bin".into()),
        conns: Some(4),
        meta: Meta::default(),
        start: true,
    });
    let id = dl[0].id;
    let total = srv.data.len() as u64;
    let reached = wait_done_above(&mgr, id, total * 25 / 100, Duration::from_secs(30));
    if !reached {
        return Outcome {
            name: "pause + resume integrity",
            ok: false,
            detail: "never reached 25% before pause".into(),
        };
    }
    let before = mgr.get(id).unwrap().done();
    mgr.pause(id);
    let paused = wait_status(&mgr, id, Status::Paused, Duration::from_secs(20));
    if !paused {
        return Outcome {
            name: "pause + resume integrity",
            ok: false,
            detail: "did not reach Paused state".into(),
        };
    }
    std::thread::sleep(Duration::from_millis(300));
    let at_pause = mgr.get(id).unwrap().done();
    mgr.resume(id);
    let done = wait_status(&mgr, id, Status::Completed, Duration::from_secs(90));
    if !done {
        let e = mgr
            .get(id)
            .and_then(|d| d.error.lock().unwrap().clone())
            .unwrap_or_default();
        return Outcome {
            name: "pause + resume integrity",
            ok: false,
            detail: format!("resume did not finish: {}", e),
        };
    }
    let (sha_ok, detail) = verify_file(&mgr, id, &srv.sha);
    Outcome {
        name: "pause + resume integrity",
        ok: sha_ok && at_pause >= before / 2,
        detail: format!("paused at {} bytes, resumed; {}", at_pause, detail),
    }
}

fn test_flaky(base: &Path, srv: &TestServer) -> Outcome {
    let dir = base.join("flaky");
    let mut st = test_settings(&dir, 6);
    st.max_retries = 30;
    let mgr = new_manager(&dir, st);
    let dl = mgr.add(AddReq {
        url: format!("{}/flaky.bin", srv.base),
        dir: Some(dir.to_string_lossy().to_string()),
        file: Some("flaky.bin".into()),
        conns: Some(6),
        meta: Meta::default(),
        start: true,
    });
    let id = dl[0].id;
    let ok = wait_status(&mgr, id, Status::Completed, Duration::from_secs(90));
    let retries = mgr.get(id).map(|d| d.retries.load(Ordering::Relaxed)).unwrap_or(0);
    if !ok {
        let e = mgr
            .get(id)
            .and_then(|d| d.error.lock().unwrap().clone())
            .unwrap_or_default();
        return Outcome {
            name: "flaky connection retries",
            ok: false,
            detail: format!("err {} retries {}", e, retries),
        };
    }
    let (sha_ok, detail) = verify_file(&mgr, id, &srv.sha);
    Outcome {
        name: "flaky connection retries",
        ok: sha_ok && retries > 0,
        detail: format!("{} retries; {}", retries, detail),
    }
}

fn test_no_range(base: &Path, srv: &TestServer) -> Outcome {
    let dir = base.join("norange");
    let mgr = new_manager(&dir, test_settings(&dir, 8));
    let dl = mgr.add(AddReq {
        url: format!("{}/norange.bin", srv.base),
        dir: Some(dir.to_string_lossy().to_string()),
        file: Some("norange.bin".into()),
        conns: Some(8),
        meta: Meta::default(),
        start: true,
    });
    let id = dl[0].id;
    let ok = wait_status(&mgr, id, Status::Completed, Duration::from_secs(60));
    if !ok {
        let e = mgr
            .get(id)
            .and_then(|d| d.error.lock().unwrap().clone())
            .unwrap_or_default();
        return Outcome {
            name: "single-stream fallback",
            ok: false,
            detail: format!("err {}", e),
        };
    }
    let (sha_ok, detail) = verify_file(&mgr, id, &srv.sha);
    Outcome {
        name: "single-stream fallback",
        ok: sha_ok,
        detail,
    }
}

fn test_speed_limit(base: &Path, srv: &TestServer) -> Outcome {
    let dir = base.join("limit");
    let mut st = test_settings(&dir, 4);
    st.speed_limit_kbps = 1024;
    let mgr = new_manager(&dir, st);
    let t0 = Instant::now();
    let dl = mgr.add(AddReq {
        url: format!("{}/file.bin", srv.base),
        dir: Some(dir.to_string_lossy().to_string()),
        file: Some("limit.bin".into()),
        conns: Some(4),
        meta: Meta::default(),
        start: true,
    });
    let id = dl[0].id;
    let ok = wait_status(&mgr, id, Status::Completed, Duration::from_secs(60));
    let elapsed = t0.elapsed().as_secs_f32();
    if !ok {
        return Outcome {
            name: "global speed limit",
            ok: false,
            detail: "did not finish".into(),
        };
    }
    // 3 MiB at 1 MiB/s must take at least ~2s
    let (sha_ok, detail) = verify_file(&mgr, id, &srv.sha);
    Outcome {
        name: "global speed limit",
        ok: sha_ok && elapsed >= 2.0,
        detail: format!("{:.2}s for 3 MiB at 1 MiB/s; {}", elapsed, detail),
    }
}

fn test_multilane(base: &Path, srv: &TestServer) -> Outcome {
    let dir = base.join("lanes");
    let mut st = test_settings(&dir, 6);
    st.lanes = vec![LaneCfg {
        enabled: true,
        name: "loopback".into(),
        bind_ip: "127.0.0.1".into(),
        proxy: String::new(),
    }];
    let mgr = new_manager(&dir, st);
    let dl = mgr.add(AddReq {
        url: format!("{}/file.bin", srv.base),
        dir: Some(dir.to_string_lossy().to_string()),
        file: Some("lanes.bin".into()),
        conns: Some(6),
        meta: Meta::default(),
        start: true,
    });
    let id = dl[0].id;
    let ok = wait_status(&mgr, id, Status::Completed, Duration::from_secs(60));
    if !ok {
        let e = mgr
            .get(id)
            .and_then(|d| d.error.lock().unwrap().clone())
            .unwrap_or_default();
        return Outcome {
            name: "two network lanes",
            ok: false,
            detail: format!("err {}", e),
        };
    }
    let (sha_ok, detail) = verify_file(&mgr, id, &srv.sha);
    Outcome {
        name: "two network lanes",
        ok: sha_ok,
        detail: format!("default + 127.0.0.1 lanes; {}", detail),
    }
}

fn test_restart_resume(base: &Path, srv: &TestServer) -> Outcome {
    let dir = base.join("restart");
    let data = base.join("restart-data");
    let mut st = test_settings(&dir, 4);
    st.max_retries = 30;
    let mgr = Manager::new_with(Some(st.clone()), Some(data.clone()));
    let dl = mgr.add(AddReq {
        url: format!("{}/slow.bin", srv.base),
        dir: Some(dir.to_string_lossy().to_string()),
        file: Some("restart.bin".into()),
        conns: Some(4),
        meta: Meta::default(),
        start: true,
    });
    let id = dl[0].id;
    let total = srv.data.len() as u64;
    if !wait_done_above(&mgr, id, total * 20 / 100, Duration::from_secs(30)) {
        return Outcome {
            name: "resume after restart",
            ok: false,
            detail: "never reached 20%".into(),
        };
    }
    mgr.pause(id);
    if !wait_status(&mgr, id, Status::Paused, Duration::from_secs(20)) {
        return Outcome {
            name: "resume after restart",
            ok: false,
            detail: "did not pause".into(),
        };
    }
    let partial = mgr.get(id).unwrap().done();
    for _ in 0..400 {
        let running = mgr
            .get(id)
            .map(|d| d.starting.load(Ordering::Relaxed))
            .unwrap_or(false);
        if !running {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    mgr.save_queue();
    drop(mgr);

    let mut st2 = st.clone();
    st2.auto_start = false;
    let mgr2 = Manager::new_with(Some(st2), Some(data));
    let task = mgr2
        .snapshot()
        .into_iter()
        .find(|t| t.url.contains("/slow.bin"));
    let task = match task {
        Some(t) => t,
        None => {
            return Outcome {
                name: "resume after restart",
                ok: false,
                detail: "queue did not restore the task".into(),
            }
        }
    };
    let id2 = task.id;
    let restored = task.done();
    task.paused.store(false, Ordering::Relaxed);
    mgr2.resume(id2);
    let ok = wait_status(&mgr2, id2, Status::Completed, Duration::from_secs(90));
    if !ok {
        let e = mgr2
            .get(id2)
            .and_then(|d| d.error.lock().unwrap().clone())
            .unwrap_or_default();
        return Outcome {
            name: "resume after restart",
            ok: false,
            detail: format!("err {}", e),
        };
    }
    let (sha_ok, detail) = verify_file(&mgr2, id2, &srv.sha);
    Outcome {
        name: "resume after restart",
        ok: sha_ok && restored > 0,
        detail: format!("paused at {} bytes, restored {}, {}", partial, restored, detail),
    }
}

fn test_telemetry(base: &Path, srv: &TestServer) -> Outcome {
    let dir = base.join("telemetry");
    let mut st = test_settings(&dir, 4);
    st.speed_limit_kbps = 300;
    let mgr = new_manager(&dir, st);
    let dl = mgr.add(AddReq {
        url: format!("{}/slow.bin", srv.base),
        dir: Some(dir.to_string_lossy().to_string()),
        file: Some("telemetry.bin".into()),
        conns: Some(4),
        meta: Meta::default(),
        start: true,
    });
    let id = dl[0].id;
    std::thread::sleep(Duration::from_millis(400));
    std::thread::sleep(Duration::from_millis(1300));
    let sp = mgr
        .get(id)
        .map(|d| d.speed.load(Ordering::Relaxed))
        .unwrap_or(0);
    let total = mgr.total_speed.load(Ordering::Relaxed);
    let samples = mgr.speed_samples.lock().unwrap().len();
    mgr.cancel(id);
    Outcome {
        name: "speed telemetry",
        ok: sp > 0 && total > 0 && samples > 0,
        detail: format!("task {} B/s, total {} B/s, {} samples", sp, total, samples),
    }
}

fn test_util() -> Outcome {
    let b = util::expand_batch("http://x/file[01-03].zip");
    let ok1 = b.len() == 3 && b[0].ends_with("file01.zip") && b[2].ends_with("file03.zip");
    let s = util::sanitize_name("bad:name?*.zip");
    let ok2 = !s.contains(':') && !s.contains('?') && !s.contains('*');
    let h = util::human_size(1536 * 1024);
    let ok3 = h.contains("MB");
    Outcome {
        name: "helpers (batch, sanitize, format)",
        ok: ok1 && ok2 && ok3,
        detail: format!("batch={:?} sanitize={} size={}", b.len(), s, h),
    }
}

fn test_drop_links() -> Outcome {
    let shortcut = "[InternetShortcut]\r\nURL=https://example.com/a.zip\r\n";
    let list = "https://a.test/one.bin\nhttp://b.test/two (mirror: https://c.test/three.zip).\nhttps://a.test/one.bin";
    let u1 = util::extract_urls(shortcut);
    let u2 = util::extract_urls(list);
    let ok1 = u1 == vec!["https://example.com/a.zip".to_string()];
    let ok2 = u2.len() == 3
        && u2[1] == "http://b.test/two"
        && u2[2] == "https://c.test/three.zip";
    Outcome {
        name: "drop link parsing (.url, lists, dedupe)",
        ok: ok1 && ok2,
        detail: format!("url={:?} list={:?}", u1, u2),
    }
}

pub fn run_all() -> i32 {
    let stamp = util::now_secs();
    let base = std::env::temp_dir().join(format!("idmrs-selftest-{}", stamp));
    let _ = std::fs::create_dir_all(&base);
    let srv = TestServer::start(3 * 1024 * 1024);

    let mut outcomes: Vec<Outcome> = Vec::new();
    outcomes.push(test_segmented(&base, &srv));
    outcomes.push(test_resume(&base, &srv));
    outcomes.push(test_flaky(&base, &srv));
    outcomes.push(test_no_range(&base, &srv));
    outcomes.push(test_speed_limit(&base, &srv));
    outcomes.push(test_multilane(&base, &srv));
    outcomes.push(test_restart_resume(&base, &srv));
    outcomes.push(test_telemetry(&base, &srv));
    outcomes.push(test_util());
    outcomes.push(test_drop_links());

    srv.stop.store(true, Ordering::Relaxed);

    let mut log = String::new();
    log.push_str("IDM-RS self-test\n");
    log.push_str(&format!(
        "time: {}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
    ));
    log.push_str(&format!("server: {}\n\n", srv.base));
    let mut all_ok = true;
    for o in &outcomes {
        all_ok &= o.ok;
        log.push_str(&format!(
            "[{}] {}\n      {}\n",
            if o.ok { "PASS" } else { "FAIL" },
            o.name,
            o.detail
        ));
    }
    log.push_str(&format!(
        "\nsummary: {}/{} passed\n",
        outcomes.iter().filter(|o| o.ok).count(),
        outcomes.len()
    ));
    let log_path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("selftest.log")))
        .unwrap_or_else(|| PathBuf::from("selftest.log"));
    let _ = std::fs::write(&log_path, &log);
    let _ = std::fs::write(base.join("selftest.log"), &log);
    let mut out = std::io::stdout();
    let _ = write!(out, "{}", log);
    let _ = out.flush();
    if all_ok {
        0
    } else {
        1
    }
}
