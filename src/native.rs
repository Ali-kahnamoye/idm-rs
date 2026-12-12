use crate::engine::{AddReq, Manager};
use crate::model::Meta;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub const PORT: u16 = 47823;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AddPayload {
    pub url: String,
    #[serde(default)]
    pub referer: String,
    #[serde(default)]
    pub cookie: String,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub user_agent: String,
    #[serde(default)]
    pub conns: u32,
}

#[derive(Serialize)]
struct HostMessage<'a> {
    action: &'a str,
    #[serde(flatten)]
    payload: AddPayload,
}

pub fn apply_payloads(mgr: &Arc<Manager>, payloads: &[AddPayload]) {
    for p in payloads {
        if p.url.trim().is_empty() {
            continue;
        }
        let meta = Meta {
            referer: p.referer.clone(),
            cookie: p.cookie.clone(),
            user_agent: p.user_agent.clone(),
            ..Default::default()
        };
        let req = AddReq {
            url: p.url.trim().to_string(),
            dir: None,
            file: if p.filename.trim().is_empty() {
                None
            } else {
                Some(p.filename.trim().to_string())
            },
            conns: if p.conns == 0 { None } else { Some(p.conns) },
            meta,
            start: true,
        };
        mgr.add(req);
    }
}

pub fn spawn_listener(mgr: Arc<Manager>, listener: TcpListener) {
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            if let Ok(mut s) = conn {
                let m = mgr.clone();
                std::thread::spawn(move || handle_client(&m, &mut s));
            }
        }
    });
}

fn handle_client(mgr: &Arc<Manager>, s: &mut TcpStream) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(4)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(4)));
    let clone = match s.try_clone() {
        Ok(c) => c,
        Err(_) => return,
    };
    let mut reader = BufReader::new(clone);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let v: serde_json::Value = match serde_json::from_str(line.trim()) {
        Ok(v) => v,
        Err(_) => {
            let _ = s.write_all(b"{\"ok\":false,\"message\":\"bad json\"}\n");
            return;
        }
    };
    match v.get("action").and_then(|a| a.as_str()).unwrap_or("add") {
        "ping" => {
            let _ = s.write_all(b"{\"ok\":true,\"app\":\"idm-rs\"}\n");
        }
        "add" => match serde_json::from_value::<AddPayload>(v) {
            Ok(p) => {
                apply_payloads(mgr, &[p]);
                let _ = s.write_all(b"{\"ok\":true,\"message\":\"queued\"}\n");
            }
            Err(e) => {
                let _ = writeln!(s, "{{\"ok\":false,\"message\":\"{}\"}}", e);
            }
        },
        other => {
            let _ = writeln!(s, "{{\"ok\":false,\"message\":\"unknown action {}\"}}", other);
        }
    }
}

pub fn ping() -> bool {
    let addr = match format!("127.0.0.1:{}", PORT).parse() {
        Ok(a) => a,
        Err(_) => return false,
    };
    let mut s = match TcpStream::connect_timeout(&addr, Duration::from_millis(400)) {
        Ok(s) => s,
        Err(_) => return false,
    };
    let _ = s.set_read_timeout(Some(Duration::from_millis(800)));
    if s.write_all(b"{\"action\":\"ping\"}\n").is_err() {
        return false;
    }
    let mut line = String::new();
    if BufReader::new(s).read_line(&mut line).is_err() {
        return false;
    }
    line.contains("\"idm-rs\"")
}

pub fn forward(payloads: &[AddPayload]) -> bool {
    if !ping() {
        return false;
    }
    if payloads.is_empty() {
        // A primary instance is alive; a second window is not useful.
        return true;
    }
    let addr = match format!("127.0.0.1:{}", PORT).parse() {
        Ok(a) => a,
        Err(_) => return false,
    };
    for p in payloads {
        if p.url.trim().is_empty() {
            continue;
        }
        let mut s = match TcpStream::connect_timeout(&addr, Duration::from_millis(800)) {
            Ok(s) => s,
            Err(_) => return false,
        };
        let msg = HostMessage {
            action: "add",
            payload: p.clone(),
        };
        let mut bytes = match serde_json::to_vec(&msg) {
            Ok(b) => b,
            Err(_) => return false,
        };
        bytes.push(b'\n');
        let _ = s.write_all(&bytes);
        let mut line = String::new();
        let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = BufReader::new(s).read_line(&mut line);
    }
    true
}

fn now_nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

pub fn spawn_app(p: &AddPayload) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = std::env::var("TEMP")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let path = dir.join(format!("idmrs-add-{}-{}.json", std::process::id(), now_nanos()));
    let list = vec![p.clone()];
    std::fs::write(
        &path,
        serde_json::to_string(&list).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--add-file").arg(&path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.spawn().map_err(|e| e.to_string())?;
    Ok(())
}

fn handle_message(buf: &[u8]) -> String {
    let v: serde_json::Value = match serde_json::from_slice(buf) {
        Ok(v) => v,
        Err(e) => return format!("{{\"ok\":false,\"message\":\"bad json: {}\"}}", e),
    };
    match v.get("action").and_then(|a| a.as_str()).unwrap_or("add") {
        "ping" => r#"{"ok":true,"app":"idm-rs"}"#.to_string(),
        "add" => {
            let p: AddPayload = match serde_json::from_value(v) {
                Ok(p) => p,
                Err(e) => return format!("{{\"ok\":false,\"message\":\"{}\"}}", e),
            };
            if p.url.trim().is_empty() {
                return r#"{"ok":false,"message":"empty url"}"#.to_string();
            }
            let addr = match format!("127.0.0.1:{}", PORT).parse() {
                Ok(a) => a,
                Err(_) => return r#"{"ok":false,"message":"bad address"}"#.to_string(),
            };
            match TcpStream::connect_timeout(&addr, Duration::from_millis(450)) {
                Ok(mut s) => {
                    let msg = HostMessage {
                        action: "add",
                        payload: p.clone(),
                    };
                    let mut bytes = match serde_json::to_vec(&msg) {
                        Ok(b) => b,
                        Err(e) => return format!("{{\"ok\":false,\"message\":\"{}\"}}", e),
                    };
                    bytes.push(b'\n');
                    let _ = s.write_all(&bytes);
                    let mut line = String::new();
                    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
                    let _ = BufReader::new(s).read_line(&mut line);
                    if line.contains("\"ok\":true") {
                        r#"{"ok":true,"message":"queued"}"#.to_string()
                    } else {
                        r#"{"ok":true,"message":"sent"}"#.to_string()
                    }
                }
                Err(_) => match spawn_app(&p) {
                    Ok(_) => r#"{"ok":true,"message":"app started"}"#.to_string(),
                    Err(e) => format!("{{\"ok\":false,\"message\":\"{}\"}}", e),
                },
            }
        }
        other => format!("{{\"ok\":false,\"message\":\"unknown action {}\"}}", other),
    }
}

pub fn run_host() {
    let mut stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    loop {
        let mut lenbuf = [0u8; 4];
        if stdin.read_exact(&mut lenbuf).is_err() {
            break;
        }
        let len = u32::from_le_bytes(lenbuf) as usize;
        if len == 0 || len > 4 * 1024 * 1024 {
            break;
        }
        let mut buf = vec![0u8; len];
        if stdin.read_exact(&mut buf).is_err() {
            break;
        }
        let reply = handle_message(&buf);
        let out = reply.as_bytes();
        if stdout.write_all(&(out.len() as u32).to_le_bytes()).is_err() {
            break;
        }
        if stdout.write_all(out).is_err() {
            break;
        }
        let _ = stdout.flush();
    }
}

pub fn payload_from_protocol(arg: &str) -> Option<AddPayload> {
    let u = url::Url::parse(arg).ok()?;
    if u.scheme() != "idmrs" {
        return None;
    }
    let mut p = AddPayload::default();
    for (k, v) in u.query_pairs() {
        match k.as_ref() {
            "url" => p.url = v.into_owned(),
            "referer" => p.referer = v.into_owned(),
            "cookie" => p.cookie = v.into_owned(),
            "filename" => p.filename = v.into_owned(),
            "ua" => p.user_agent = v.into_owned(),
            "conns" => p.conns = v.parse().unwrap_or(0),
            _ => {}
        }
    }
    if p.url.trim().is_empty() {
        None
    } else {
        Some(p)
    }
}

pub fn read_add_file(path: &str) -> Vec<AddPayload> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let _ = std::fs::remove_file(path);
    if let Ok(list) = serde_json::from_str::<Vec<AddPayload>>(&text) {
        return list;
    }
    if let Ok(one) = serde_json::from_str::<AddPayload>(&text) {
        return vec![one];
    }
    Vec::new()
}
