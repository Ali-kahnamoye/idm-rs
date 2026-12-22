use std::io::Read;
use std::path::Path;

pub fn human_size(n: u64) -> String {
    const U: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{} {}", n, U[0])
    } else if v >= 100.0 {
        format!("{:.0} {}", v, U[i])
    } else if v >= 10.0 {
        format!("{:.1} {}", v, U[i])
    } else {
        format!("{:.2} {}", v, U[i])
    }
}

pub fn human_speed(bps: u64) -> String {
    format!("{}/s", human_size(bps))
}

pub fn fmt_eta(secs: u64) -> String {
    if secs == 0 {
        return "--".into();
    }
    if secs < 60 {
        format!("{}s", secs)
    } else if secs < 3600 {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    } else {
        format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
    }
}

pub fn fmt_duration(secs: u64) -> String {
    if secs < 60 {
        format!("{}s", secs)
    } else if secs < 3600 {
        format!("{}m {}s", secs / 60, secs % 60)
    } else {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    }
}

pub fn sanitize_name(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_control() || "<>:\"/\\|?*".contains(ch) {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let out = out.trim().trim_matches('.').trim().to_string();
    let out = if out.is_empty() { "download".to_string() } else { out };
    if out.chars().count() > 150 {
        let ext = Path::new(&out)
            .extension()
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_default();
        let stem: String = out.chars().take(140).collect();
        if ext.is_empty() {
            stem
        } else {
            format!("{}.{}", stem, ext)
        }
    } else {
        out
    }
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let h = (b[i + 1] as char).to_digit(16);
            let l = (b[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (h, l) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn filename_from_url(u: &str) -> Option<String> {
    let parsed = url::Url::parse(u).ok()?;
    let seg = parsed.path_segments()?.last()?;
    if seg.is_empty() {
        return None;
    }
    let name = percent_decode(seg);
    if name.trim().is_empty() || name == "/" {
        None
    } else {
        Some(sanitize_name(&name))
    }
}

pub fn is_http_url(s: &str) -> bool {
    let s = s.trim().to_ascii_lowercase();
    s.starts_with("http://") || s.starts_with("https://")
}

/// Decode dropped text payloads: UTF-8 (with or without BOM) or UTF-16LE.
pub fn decode_text(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    let b = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &bytes[3..]
    } else {
        bytes
    };
    if b.len() >= 2 && b[0] == 0xFF && b[1] == 0xFE {
        let units: Vec<u16> = b[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return Some(String::from_utf16_lossy(&units));
    }
    std::str::from_utf8(b).ok().map(|s| s.to_string())
}

/// Pull every http(s) URL out of arbitrary text (.url shortcuts, .txt lists, HTML, ...).
/// Keeps order, removes duplicates and trailing punctuation.
pub fn extract_urls(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut idx = 0usize;
    while idx < text.len() {
        let Some(rel) = text[idx..].find("http") else {
            break;
        };
        let start = idx + rel;
        let head = text.get(start..start + 8).unwrap_or("").to_ascii_lowercase();
        let is_http = head.starts_with("http://");
        let is_https = head.starts_with("https://");
        if !is_http && !is_https {
            idx = start + 4;
            continue;
        }
        let mut end = start;
        for (off, ch) in text[start..].char_indices() {
            let stop = ch.is_whitespace()
                || matches!(ch, '"' | '\'' | '<' | '>' | '`' | '\\' | '|' | '^' | '\0');
            if stop {
                break;
            }
            end = start + off + ch.len_utf8();
        }
        let mut url = &text[start..end];
        loop {
            let Some(last) = url.chars().last() else { break };
            if matches!(last, '.' | ',' | ';' | ':') {
                url = &url[..url.len() - last.len_utf8()];
                continue;
            }
            if matches!(last, ')' | ']' | '}') {
                let open = match last {
                    ')' => '(',
                    ']' => '[',
                    _ => '{',
                };
                let opens = url.matches(open).count();
                let closes = url.matches(last).count();
                if closes > opens {
                    url = &url[..url.len() - last.len_utf8()];
                    continue;
                }
            }
            break;
        }
        if url.len() > 8 && is_http_url(url) && !out.iter().any(|u| u == url) {
            out.push(url.to_string());
        }
        idx = end.max(start + 4);
    }
    out
}

pub fn host_of(u: &str) -> String {
    url::Url::parse(u)
        .ok()
        .and_then(|p| p.host_str().map(|h| h.to_string()))
        .unwrap_or_else(|| "unknown".into())
}

/// Expand IDM-style batch patterns: file[01-10].zip
pub fn expand_batch(u: &str) -> Vec<String> {
    let bytes = u.as_bytes();
    let open = match u.rfind('[') {
        Some(i) => i,
        None => return vec![u.to_string()],
    };
    let close = match u[open..].find(']') {
        Some(i) => open + i,
        None => return vec![u.to_string()],
    };
    let inner = &u[open + 1..close];
    let parts: Vec<&str> = inner.split('-').collect();
    if parts.len() != 2 {
        return vec![u.to_string()];
    }
    let a = parts[0].trim();
    let b = parts[1].trim();
    if a.is_empty() || b.is_empty() || !a.chars().all(|c| c.is_ascii_digit()) || !b.chars().all(|c| c.is_ascii_digit()) {
        return vec![u.to_string()];
    }
    let (mut start, mut end) = match (a.parse::<i64>(), b.parse::<i64>()) {
        (Ok(x), Ok(y)) => (x, y),
        _ => return vec![u.to_string()],
    };
    let mut step: i64 = 1;
    if start > end {
        std::mem::swap(&mut start, &mut end);
        step = -1;
    }
    let pad = a.len();
    let count = (end - start).abs() / step.abs() + 1;
    if count > 1000 || count <= 0 {
        return vec![u.to_string()];
    }
    let mut out = Vec::new();
    let mut cur = start;
    loop {
        let num = if pad > 1 {
            format!("{:0width$}", cur, width = pad)
        } else {
            cur.to_string()
        };
        out.push(format!("{}{}{}", &u[..open], num, &u[close + 1..]));
        if cur == end {
            break;
        }
        cur += step;
        if out.len() > 2000 {
            break;
        }
    }
    let _ = bytes;
    out
}

pub fn category_for(name: &str) -> &'static str {
    let ext = Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg" | "ts" | "3gp" => "Video",
        "mp3" | "flac" | "wav" | "aac" | "ogg" | "m4a" | "wma" | "opus" | "mid" => "Music",
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "epub" | "rtf" | "odt" | "csv" => "Documents",
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "iso" | "cab" | "zst" => "Archives",
        "exe" | "msi" | "apk" | "dmg" | "deb" | "rpm" | "appx" | "msix" | "bat" | "cmd" => "Programs",
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico" | "tif" | "tiff" | "psd" => "Images",
        "ttf" | "otf" | "woff" | "woff2" => "Fonts",
        "json" | "xml" | "html" | "htm" | "css" | "js" | "rs" | "py" | "c" | "cpp" | "h" | "java" | "php" | "sh" => "Code",
        _ => "Other",
    }
}

pub fn reveal_in_explorer(path: &str) {
    let p = path.replace('/', "\\");
    let _ = std::process::Command::new("explorer.exe")
        .arg(format!("/select,{}", p))
        .spawn();
}

pub fn open_file(path: &str) {
    let p = path.replace('/', "\\");
    let _ = std::process::Command::new("cmd")
        .arg("/C")
        .arg("start")
        .arg("")
        .arg(p)
        .spawn();
}

pub fn open_dir(path: &str) {
    let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn fmt_timestamp(ts: i64) -> String {
    use chrono::TimeZone;
    match chrono::Local.timestamp_opt(ts, 0).single() {
        Some(dt) => dt.format("%b %d, %H:%M").to_string(),
        None => "--".into(),
    }
}

pub fn unique_path(dir: &Path, name: &str) -> std::path::PathBuf {
    let mut p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let path = Path::new(name);
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| name.into());
    let ext = path.extension().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    for i in 1..2000 {
        let cand = if ext.is_empty() {
            format!("{} ({})", stem, i)
        } else {
            format!("{} ({}).{}", stem, i, ext)
        };
        p = dir.join(&cand);
        if !p.exists() {
            return p;
        }
    }
    dir.join(format!("{}-{}", now_secs(), name))
}

pub fn parse_hhmm(s: &str) -> Option<(u32, u32)> {
    let mut it = s.trim().split(':');
    let h: u32 = it.next()?.trim().parse().ok()?;
    let m: u32 = it.next()?.trim().parse().ok()?;
    if h < 24 && m < 60 {
        Some((h, m))
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Category {
    Video,
    Music,
    Archive,
    Document,
    Program,
    Image,
    Other,
}

pub fn category_icon(name: &str) -> Category {
    match category_for(name) {
        "Video" => Category::Video,
        "Music" => Category::Music,
        "Archives" => Category::Archive,
        "Documents" | "Code" | "Fonts" => Category::Document,
        "Programs" => Category::Program,
        "Images" => Category::Image,
        _ => Category::Other,
    }
}


/// Does the name already end in something that looks like a file extension?
pub fn has_media_ext(name: &str) -> bool {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => {
            (1..=5).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric())
        }
        _ => false,
    }
}

/// Map a response Content-Type to a file extension, so URLs without a suffix
/// (googlevideo streams, `/download?id=123`) still produce playable files.
pub fn ext_from_content_type(ct: &str) -> Option<&'static str> {
    let base = ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let ext = match base.as_str() {
        "video/mp4" => ".mp4",
        "video/webm" => ".webm",
        "video/x-matroska" => ".mkv",
        "video/quicktime" => ".mov",
        "video/mp2t" => ".ts",
        "audio/mp4" | "audio/x-m4a" => ".m4a",
        "audio/mpeg" | "audio/mp3" => ".mp3",
        "audio/webm" | "audio/ogg" | "application/ogg" => ".webm",
        "audio/aac" => ".aac",
        "audio/flac" => ".flac",
        "audio/wav" | "audio/x-wav" => ".wav",
        "application/pdf" => ".pdf",
        "application/zip" => ".zip",
        "application/x-7z-compressed" => ".7z",
        "application/x-rar-compressed" | "application/vnd.rar" => ".rar",
        "application/x-iso9660-image" => ".iso",
        "image/jpeg" => ".jpg",
        "image/png" => ".png",
        "image/gif" => ".gif",
        "image/webp" => ".webp",
        _ => return None,
    };
    Some(ext)
}

#[cfg(test)]
mod content_type_tests {
    use super::*;

    #[test]
    fn extension_from_content_type() {
        assert_eq!(ext_from_content_type("video/mp4"), Some(".mp4"));
        assert_eq!(ext_from_content_type("audio/mp4; codecs=\"mp4a.40.2\""), Some(".m4a"));
        assert_eq!(ext_from_content_type("text/html"), None);
    }

    #[test]
    fn existing_extensions_are_kept() {
        assert!(has_media_ext("movie.mp4"));
        assert!(has_media_ext("clip.f298.mp4"));
        assert!(!has_media_ext("videoplayback"));
        assert!(!has_media_ext("name."));
    }
}
