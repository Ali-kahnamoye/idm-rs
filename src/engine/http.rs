use crate::model::{LaneCfg, Meta, Settings};
use reqwest::header::{
    HeaderMap, HeaderValue, ACCEPT, ACCEPT_ENCODING, ACCEPT_RANGES, CONTENT_DISPOSITION,
    CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG, LAST_MODIFIED, RANGE, REFERER, USER_AGENT,
};
use reqwest::{Client, Proxy, RequestBuilder};
use std::net::IpAddr;
use std::time::Duration;

#[derive(Clone)]
pub struct Lane {
    pub label: String,
    pub bind: String,
    pub client: Client,
}

#[derive(Clone, Default, Debug)]
pub struct RemoteInfo {
    pub size: Option<u64>,
    pub ranges: bool,
    pub filename: Option<String>,
    pub content_type: String,
    pub etag: String,
    pub last_modified: String,
}

pub fn build_client(settings: &Settings, lane: Option<&LaneCfg>) -> Result<Client, String> {
    let mut ua = settings.user_agent.clone();
    let mut b = Client::builder()
        .connect_timeout(Duration::from_secs(25))
        .pool_max_idle_per_host(24)
        .tcp_nodelay(true)
        .redirect(reqwest::redirect::Policy::limited(10));
    if let Some(l) = lane {
        if !l.bind_ip.trim().is_empty() {
            match l.bind_ip.trim().parse::<IpAddr>() {
                Ok(ip) => {
                    b = b.local_address(ip);
                }
                Err(_) => return Err(format!("Invalid bind IP: {}", l.bind_ip)),
            }
        }
        if !l.proxy.trim().is_empty() {
            b = b.proxy(Proxy::all(l.proxy.trim()).map_err(|e| format!("Proxy error: {}", e))?);
        }
        if !l.name.trim().is_empty() {
            ua = format!("{} IDM-RS/1.0", settings.user_agent);
        }
    }
    if ua.trim().is_empty() {
        ua = "Mozilla/5.0 IDM-RS/1.0".into();
    }
    b = b.user_agent(ua);
    b.build().map_err(|e| format!("HTTP client error: {}", e))
}

fn hval(s: &str) -> Option<HeaderValue> {
    if s.trim().is_empty() {
        None
    } else {
        HeaderValue::from_str(s.trim()).ok()
    }
}

fn apply_meta(rb: RequestBuilder, meta: &Meta) -> RequestBuilder {
    let mut rb = rb;
    if let Some(v) = hval(&meta.referer) {
        rb = rb.header(REFERER, v);
    }
    if let Some(v) = hval(&meta.user_agent) {
        rb = rb.header(USER_AGENT, v);
    }
    if let Some(v) = hval(&meta.cookie) {
        rb = rb.header(reqwest::header::COOKIE, v);
    }
    rb
}

pub fn parse_content_range_total(s: &str) -> Option<u64> {
    let slash = s.rfind('/')?;
    let total = s[slash + 1..].trim();
    total.parse::<u64>().ok()
}

pub fn content_length(h: &HeaderMap) -> Option<u64> {
    h.get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
}

fn read_headers(info: &mut RemoteInfo, h: &HeaderMap) {
    if info.size.is_none() {
        info.size = content_length(h);
    }
    if let Some(v) = h.get(ACCEPT_RANGES).and_then(|v| v.to_str().ok()) {
        if v.to_ascii_lowercase().contains("bytes") {
            info.ranges = true;
        }
    }
    if let Some(v) = h.get(CONTENT_TYPE).and_then(|v| v.to_str().ok()) {
        if info.content_type.is_empty() {
            info.content_type = v.to_string();
        }
    }
    if let Some(v) = h.get(ETAG).and_then(|v| v.to_str().ok()) {
        if info.etag.is_empty() {
            info.etag = v.to_string();
        }
    }
    if let Some(v) = h.get(LAST_MODIFIED).and_then(|v| v.to_str().ok()) {
        if info.last_modified.is_empty() {
            info.last_modified = v.to_string();
        }
    }
    if info.filename.is_none() {
        if let Some(v) = h.get(CONTENT_DISPOSITION).and_then(|v| v.to_str().ok()) {
            info.filename = parse_content_disposition(v);
        }
    }
}

pub fn parse_content_disposition(s: &str) -> Option<String> {
    // filename*=UTF-8''name  (RFC 5987)
    let lower = s.to_ascii_lowercase();
    if let Some(idx) = lower.find("filename*=") {
        let rest = &s[idx + "filename*=".len()..];
        let rest = rest.split(';').next().unwrap_or(rest).trim();
        let val = match rest.split_once("''") {
            Some((_, v)) => v,
            None => rest,
        };
        let decoded = crate::util::percent_decode(val.trim_matches('"'));
        if !decoded.trim().is_empty() {
            return Some(crate::util::sanitize_name(&decoded));
        }
    }
    if let Some(idx) = lower.find("filename=") {
        let rest = &s[idx + "filename=".len()..];
        let rest = rest.split(';').next().unwrap_or(rest).trim();
        let val = rest.trim_matches('"').trim();
        if !val.is_empty() {
            return Some(crate::util::sanitize_name(val));
        }
    }
    None
}

pub fn friendly(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "Connection timed out".into()
    } else if e.is_connect() {
        "Cannot connect (DNS, network or TLS failure)".into()
    } else if e.is_body() || e.is_decode() {
        "Transfer interrupted".into()
    } else if e.is_redirect() {
        "Too many redirects".into()
    } else {
        let s = e.to_string();
        if s.chars().count() > 200 {
            s.chars().take(200).collect()
        } else {
            s
        }
    }
}

pub async fn probe(client: &Client, url: &str, meta: &Meta) -> Result<RemoteInfo, String> {
    let mut info = RemoteInfo::default();

    let head = apply_meta(
        client
            .head(url)
            .header(ACCEPT_ENCODING, "identity")
            .header(ACCEPT, "*/*"),
        meta,
    );
    if let Ok(resp) = head.send().await {
        if resp.status().is_success() {
            read_headers(&mut info, resp.headers());
        }
    }

    if info.size.is_none() || !info.ranges || info.filename.is_none() {
        let rb = apply_meta(
            client
                .get(url)
                .header(ACCEPT_ENCODING, "identity")
                .header(ACCEPT, "*/*")
                .header(RANGE, "bytes=0-0"),
            meta,
        );
        let resp = rb.send().await.map_err(|e| friendly(&e))?;
        let st = resp.status();
        if st.as_u16() == 206 {
            info.ranges = true;
            if let Some(v) = resp.headers().get(CONTENT_RANGE).and_then(|v| v.to_str().ok()) {
                if let Some(total) = parse_content_range_total(v) {
                    info.size = Some(total);
                }
            }
            read_headers(&mut info, resp.headers());
        } else if st.is_success() {
            info.ranges = false;
            if info.size.is_none() {
                info.size = content_length(resp.headers());
            }
            read_headers(&mut info, resp.headers());
        } else if st.as_u16() == 416 {
            // Range not satisfiable: empty file or no range support
            info.ranges = false;
        } else {
            return Err(format!("Server returned HTTP {}", st.as_u16()));
        }
    }

    Ok(info)
}
