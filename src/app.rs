use crate::engine::{AddReq, Manager};
use crate::model::*;
use crate::native;
use crate::theme::{self, lerp_color, Palette, Icon};
use crate::util;
use crate::youtube::{self, JobStatus, Yt};
use eframe::egui::{
    self, Align, Align2, Color32, Context, Frame, Id, Layout, Margin, Pos2, Rect, Response,
    Rounding, ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Downloads,
    YouTube,
    Completed,
    Scheduled,
    Settings,
    About,
}

#[derive(Clone, Copy, PartialEq)]
enum ToastKind {
    Info,
    Ok,
    Err,
    Warn,
}

struct Toast {
    text: String,
    kind: ToastKind,
    born: f32,
}

struct AddDialog {
    open: bool,
    url: String,
    file: String,
    dir: String,
    conns: u32,
    advanced: bool,
    referer: String,
    cookie: String,
    ua: String,
    checksum: String,
    error: Option<String>,
    dir_rx: Option<std::sync::mpsc::Receiver<Option<String>>>,
    settings_dir_rx: Option<std::sync::mpsc::Receiver<Option<String>>>,
}

struct Smooth {
    frac: f32,
    speed: f32,
}

struct DropItem {
    url: String,
    checked: bool,
}

struct DropState {
    open: bool,
    items: Vec<DropItem>,
    hover: bool,
}

impl DropState {
    fn new() -> Self {
        DropState {
            open: false,
            items: Vec::new(),
            hover: false,
        }
    }
}

pub struct App {
    mgr: Arc<Manager>,
    page: Page,
    settings: Settings,
    settings_dirty: bool,
    yt: Yt,
    search: String,
    add: AddDialog,
    expanded: HashSet<u64>,
    toasts: Vec<Toast>,
    delete_confirm: Option<u64>,
    smooth: HashMap<u64, Smooth>,
    smooth_total_speed: f32,
    theme_t: f32,
    applied_theme: f32,
    page_fade: f32,
    nav_y: f32,
    time: f32,
    clipboard: Option<arboard::Clipboard>,
    clip_last: String,
    clip_check: Instant,
    clip_pending: Option<String>,
    adapters: Vec<(String, String)>,
    settings_dir_rx: Option<std::sync::mpsc::Receiver<Option<String>>>,
    seen: HashMap<u64, Status>,
    shot: Option<(PathBuf, bool)>,
    shot_start: Instant,
    smoke_until: Option<Instant>,
    demo: bool,
    demo_ids: Vec<u64>,
    start_minimized: bool,
    min_done: bool,
    yt_focus: bool,
    drop: DropState,
    ext_drop_tx: Option<std::sync::mpsc::Sender<crate::drop_target::DropMsg>>,
    ext_drop_rx: std::sync::mpsc::Receiver<crate::drop_target::DropMsg>,
    ext_installed: bool,
}

fn cat_color(cat: util::Category, p: &Palette) -> Color32 {
    match cat {
        util::Category::Video => p.accent2,
        util::Category::Music => p.success,
        util::Category::Archive => p.warn,
        util::Category::Document => p.accent,
        util::Category::Program => Color32::from_rgb(236, 72, 153),
        util::Category::Image => Color32::from_rgb(56, 189, 248),
        util::Category::Other => p.muted,
    }
}

fn ext_label(name: &str) -> String {
    let ext = std::path::Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_uppercase())
        .unwrap_or_default();
    if ext.is_empty() {
        "FILE".into()
    } else if ext.len() > 4 {
        ext[..4].to_string()
    } else {
        ext
    }
}

fn status_color(st: Status, p: &Palette) -> Color32 {
    match st {
        Status::Downloading | Status::Connecting => p.accent,
        Status::Queued => p.muted,
        Status::Paused => p.warn,
        Status::Completed => p.success,
        Status::Error => p.danger,
        Status::Canceled => p.muted,
    }
}

fn card(ui: &mut Ui, p: &Palette, add: impl FnOnce(&mut Ui)) {
    Frame::none()
        .fill(p.card)
        .rounding(Rounding::same(14.0))
        .stroke(Stroke::new(1.0, p.border))
        .inner_margin(Margin {
            left: 18.0,
            right: 18.0,
            top: 16.0,
            bottom: 16.0,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

fn setting_row(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    hint: &str,
    add: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(title).font(theme::semibold(13.5)).color(p.text));
            if !hint.is_empty() {
                theme::hint(ui, hint, p);
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            add(ui);
        });
    });
    ui.add_space(2.0);
}

fn text_input(ui: &mut Ui, p: &Palette, value: &mut String, hint: &str, multiline: bool) {
    let mut frame = Frame::none()
        .fill(p.input)
        .rounding(Rounding::same(9.0))
        .stroke(Stroke::new(1.0, p.border))
        .inner_margin(Margin {
            left: 10.0,
            right: 10.0,
            top: 8.0,
            bottom: 8.0,
        });
    let out = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let te = if multiline {
            TextEdit::multiline(value).desired_rows(3).frame(false)
        } else {
            TextEdit::singleline(value).frame(false)
        };
        ui.add(te.hint_text(hint).desired_width(f32::INFINITY))
    });
    if out.inner.has_focus() {
        ui.painter().rect_stroke(
            out.response.rect,
            Rounding::same(9.0),
            Stroke::new(1.5, p.accent.gamma_multiply(0.9)),
        );
        ui.painter().rect_stroke(
            out.response.rect.expand(2.5),
            Rounding::same(11.0),
            Stroke::new(2.5, p.accent.gamma_multiply(0.18)),
        );
    }
}

/// Fixed-width single-line input used in horizontal rows (YouTube link bar).
/// Unlike `text_input`, this never relies on the parent's available width, so the
/// clickable rect matches the painted frame exactly.
fn text_input_w(
    ui: &mut Ui,
    p: &Palette,
    value: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    let inner_w = (width - 20.0).max(40.0);
    let out = Frame::none()
        .fill(p.input)
        .rounding(Rounding::same(9.0))
        .stroke(Stroke::new(1.0, p.border))
        .inner_margin(Margin {
            left: 10.0,
            right: 10.0,
            top: 8.0,
            bottom: 8.0,
        })
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.add_sized(
                [inner_w, 20.0],
                TextEdit::singleline(value)
                    .frame(false)
                    .hint_text(hint),
            )
        });
    if out.inner.has_focus() {
        ui.painter().rect_stroke(
            out.response.rect,
            Rounding::same(9.0),
            Stroke::new(1.5, p.accent.gamma_multiply(0.9)),
        );
        ui.painter().rect_stroke(
            out.response.rect.expand(2.5),
            Rounding::same(11.0),
            Stroke::new(2.5, p.accent.gamma_multiply(0.18)),
        );
    }
    out.inner
}

fn labeled_input(ui: &mut Ui, p: &Palette, label: &str, value: &mut String, hint: &str, multiline: bool) {
    ui.label(egui::RichText::new(label).font(theme::semibold(11.5)).color(p.muted));
    text_input(ui, p, value, hint, multiline);
}


fn pill(ui: &mut Ui, p: &Palette, text: &str, selected: bool, enabled: bool) -> Response {
    let w = theme::measure(ui.ctx(), text, theme::semibold(12.0)) + 24.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
    let bg = if selected {
        p.accent
    } else if enabled {
        p.input
    } else {
        p.card
    };
    ui.painter().rect_filled(rect, Rounding::same(8.0), bg);
    ui.painter().rect_stroke(
        rect,
        Rounding::same(8.0),
        Stroke::new(1.0, if selected { p.accent } else { p.border }),
    );
    let fg = if selected {
        Color32::WHITE
    } else if enabled {
        p.text
    } else {
        p.muted.gamma_multiply(0.6)
    };
    theme::text_center(
        ui.painter(),
        ui.ctx(),
        rect.center(),
        text,
        theme::semibold(12.0),
        fg,
        rect.width() - 6.0,
    );
    if resp.hovered() && enabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        mgr: Arc<Manager>,
        shot: Option<PathBuf>,
        smoke: Option<u64>,
        demo: bool,
        page: Option<String>,
        dialog: bool,
        start_minimized: bool,
        drops: Vec<String>,
        drop_ch: (
            std::sync::mpsc::Sender<crate::drop_target::DropMsg>,
            std::sync::mpsc::Receiver<crate::drop_target::DropMsg>,
        ),
    ) -> App {
        theme::install_fonts(&cc.egui_ctx);
        let settings = mgr.settings.lock().unwrap().clone();
        let mut page0 = Page::Downloads;
        if let Some(p) = page.as_deref() {
            page0 = match p.to_ascii_lowercase().as_str() {
                "youtube" | "yt" => Page::YouTube,
                "completed" => Page::Completed,
                "scheduler" | "scheduled" => Page::Scheduled,
                "settings" => Page::Settings,
                "about" => Page::About,
                _ => Page::Downloads,
            };
        }
        let mut app = App {
            mgr,
            page: page0,
            settings: settings.clone(),
            settings_dirty: false,
            yt: {
                let exe_dir = std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(|d| d.to_path_buf()));
                let mut y = Yt::new(
                    youtube::Tools::detect(exe_dir.as_deref()),
                    settings.yt_dir.clone(),
                    settings.yt_proxy.clone(),
                );
                y.cookies = settings.yt_cookies.clone();
                if !settings.yt_quality.is_empty() {
                    y.quality = settings.yt_quality.clone();
                }
                y
            },
            search: String::new(),
            add: AddDialog {
                open: false,
                url: String::new(),
                file: String::new(),
                dir: settings.download_dir.clone(),
                conns: settings.default_conns,
                advanced: false,
                referer: String::new(),
                cookie: String::new(),
                ua: String::new(),
                checksum: String::new(),
                error: None,
                dir_rx: None,
                settings_dir_rx: None,
            },
            expanded: HashSet::new(),
            toasts: Vec::new(),
            delete_confirm: None,
            smooth: HashMap::new(),
            smooth_total_speed: 0.0,
            theme_t: if settings.dark { 0.0 } else { 1.0 },
            applied_theme: -1.0,
            page_fade: 0.0,
            nav_y: 0.0,
            time: 0.0,
            clipboard: arboard::Clipboard::new().ok(),
            clip_last: String::new(),
            clip_check: Instant::now(),
            clip_pending: None,
            adapters: detect_adapters(),
            settings_dir_rx: None,
            seen: HashMap::new(),
            shot: shot.map(|p| (p, false)),
            shot_start: Instant::now(),
            smoke_until: smoke.map(|s| Instant::now() + Duration::from_secs(s)),
            demo,
            demo_ids: Vec::new(),
            start_minimized,
            min_done: false,
            yt_focus: false,
            drop: DropState::new(),
            ext_drop_tx: Some(drop_ch.0),
            ext_drop_rx: drop_ch.1,
            ext_installed: false,
        };
        if !drops.is_empty() {
            let mut urls: Vec<String> = Vec::new();
            for d in &drops {
                if util::is_http_url(d) {
                    urls.push(d.clone());
                } else {
                    Self::collect_urls_from_path(std::path::Path::new(d), &mut urls);
                }
            }
            app.push_dropped_urls(urls);
        }
        if demo {
            app.demo_ids = app.seed_demo();
        }
        if dialog {
            app.open_add_for(
                "https://releases.ubuntu.com/24.04/ubuntu-24.04.3-desktop-amd64.iso".to_string(),
            );
        }
        app
    }

    fn toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.toasts.push(Toast {
            text: text.into(),
            kind,
            born: self.time,
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    fn seed_demo(&self) -> Vec<u64> {
        let dir = std::env::temp_dir().join("idm-rs-demo");
        let _ = std::fs::create_dir_all(&dir);
        let mut ids = Vec::new();
        let specs: [(&str, &str, Status, u64, u64, usize); 3] = [
            (
                "Rust-1.100-x86_64-pc-windows-msvc.exe",
                "https://static.rust-lang.org/dist/rust-1.100-x86_64-pc-windows-msvc.exe",
                Status::Downloading,
                42_000_000,
                96_000_000,
                8,
            ),
            (
                "Nature_4K_HDR_Documentary.mp4",
                "https://cdn.example.com/media/nature4k.mp4",
                Status::Queued,
                0,
                1_870_000_000,
                12,
            ),
            (
                "icons-pack-2026.zip",
                "https://files.example.net/assets/icons-pack-2026.zip",
                Status::Paused,
                5_200_000,
                18_400_000,
                6,
            ),
        ];
        for (i, (name, url, status, done, total, conns)) in specs.into_iter().enumerate() {
            let id = 9000 + i as u64;
            let d = Arc::new(Download::new(
                id,
                url.to_string(),
                name.to_string(),
                dir.to_string_lossy().to_string(),
                conns as u32,
                Meta::default(),
                util::now_secs() - i as i64,
            ));
            d.auto_name.store(false, std::sync::atomic::Ordering::Relaxed);
            d.total.store(total, std::sync::atomic::Ordering::Relaxed);
            d.done.store(done, std::sync::atomic::Ordering::Relaxed);
            let mut segs = crate::engine::plan_segments(total, conns as u32);
            let mut remain = done;
            for s in segs.iter_mut() {
                let take = remain.min(s.len());
                s.done = take;
                remain -= take;
            }
            *d.segments.lock().unwrap() = segs;
            d.set_status(status);
            d.speed.store(9_400_000, std::sync::atomic::Ordering::Relaxed);
            d.eta.store(6, std::sync::atomic::Ordering::Relaxed);
            if status == Status::Paused {
                d.paused.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            self.mgr.tasks.lock().unwrap().push(d);
            ids.push(id);
        }
        let mut hist = self.mgr.history.lock().unwrap();
        hist.insert(
            0,
            HistoryItem {
                url: "https://releases.ubuntu.com/24.04/ubuntu-desktop.iso".into(),
                path: format!("{}\\Archives\\ubuntu-desktop.iso", dir.to_string_lossy()),
                size: 6_200_000_000,
                secs: 214,
                finished: util::now_secs() - 3600,
            },
        );
        hist.insert(
            1,
            HistoryItem {
                url: "https://example.com/album.zip".into(),
                path: format!("{}\\Archives\\album.zip", dir.to_string_lossy()),
                size: 88_000_000,
                secs: 12,
                finished: util::now_secs() - 7200,
            },
        );
        ids
    }

    fn poll_file_dialog(&mut self) {
        if let Some(rx) = &self.add.dir_rx {
            if let Ok(v) = rx.try_recv() {
                if let Some(dir) = v {
                    self.add.dir = dir;
                }
                self.add.dir_rx = None;
            }
        }
        if let Some(rx) = &self.settings_dir_rx {
            if let Ok(v) = rx.try_recv() {
                if let Some(dir) = v {
                    self.settings.download_dir = dir;
                    self.settings_dirty = true;
                }
                self.settings_dir_rx = None;
            }
        }
    }

    fn poll_clipboard(&mut self) {
        if !self.settings.clipboard_watch {
            return;
        }
        if self.clip_check.elapsed() < Duration::from_millis(700) {
            return;
        }
        self.clip_check = Instant::now();
        if let Some(cb) = self.clipboard.as_mut() {
            if let Ok(text) = cb.get_text() {
                let t = text.trim().to_string();
                if util::is_http_url(&t) && t != self.clip_last && t.len() < 2000 {
                    self.clip_last = t.clone();
                    if !self.add.open {
                        self.clip_pending = Some(t);
                    }
                }
            }
        }
    }

    fn detect_completions(&mut self) {
        let tasks = self.mgr.snapshot();
        for t in &tasks {
            let prev = self.seen.insert(t.id, t.status());
            if let Some(prev) = prev {
                if prev != Status::Completed && t.status() == Status::Completed {
                    self.toast(format!("Completed  {}", t.file_name()), ToastKind::Ok);
                }
                if prev != Status::Error && t.status() == Status::Error {
                    let e = t
                        .error
                        .lock()
                        .unwrap()
                        .clone()
                        .unwrap_or_else(|| "Download failed".into());
                    self.toast(format!("Error  {}: {}", t.file_name(), e), ToastKind::Err);
                }
            }
        }
        self.seen.retain(|k, _| tasks.iter().any(|t| t.id == *k));
    }

    fn update_smooth(&mut self, dt: f32) {
        let tasks = self.mgr.snapshot();
        let mut keep = HashSet::new();
        for t in &tasks {
            keep.insert(t.id);
            let target_frac = t.percent();
            let target_speed = t.speed.load(std::sync::atomic::Ordering::Relaxed) as f32;
            let e = self.smooth.entry(t.id).or_insert(Smooth {
                frac: target_frac,
                speed: target_speed,
            });
            let k = 1.0 - (-dt * 11.0).exp();
            e.frac += (target_frac - e.frac) * k;
            let ks = 1.0 - (-dt * 7.0).exp();
            e.speed += (target_speed - e.speed) * ks;
        }
        self.smooth.retain(|k, _| keep.contains(k));
        let total = self
            .mgr
            .total_speed
            .load(std::sync::atomic::Ordering::Relaxed) as f32;
        self.smooth_total_speed += (total - self.smooth_total_speed) * (1.0 - (-dt * 6.0).exp());
    }

    fn apply_pending_settings(&mut self) {
        if self.settings_dirty {
            self.mgr.set_settings(self.settings.clone());
            self.settings_dirty = false;
        }
    }

    fn open_add_for(&mut self, url: String) {
        self.add.open = true;
        self.add.url = url;
        self.add.error = None;
        if self.add.dir.trim().is_empty() {
            self.add.dir = self.settings.download_dir.clone();
        }
    }

    fn submit_add(&mut self) {
        let urls: Vec<String> = self
            .add
            .url
            .lines()
            .map(|s| s.trim().to_string())
            .filter(|s| util::is_http_url(s))
            .collect();
        if urls.is_empty() {
            self.add.error = Some("Enter at least one valid http(s) URL".into());
            return;
        }
        let dir = if self.add.dir.trim().is_empty() {
            self.settings.download_dir.clone()
        } else {
            self.add.dir.trim().to_string()
        };
        let meta = Meta {
            referer: self.add.referer.trim().to_string(),
            cookie: self.add.cookie.trim().to_string(),
            user_agent: self.add.ua.trim().to_string(),
            checksum: self.add.checksum.trim().to_string(),
            ..Default::default()
        };
        let single = urls.len() == 1;
        let fname = if single && !self.add.file.trim().is_empty() {
            Some(self.add.file.trim().to_string())
        } else {
            None
        };
        let mut n = 0;
        for u in urls {
            let mut req = AddReq {
                url: u,
                dir: Some(dir.clone()),
                file: fname.clone(),
                conns: Some(self.add.conns),
                meta: meta.clone(),
                start: true,
            };
            let added = self.mgr.add(req.clone());
            if added.is_empty() {
                req.start = true;
                let _ = self.mgr.add(req);
            } else {
                n += added.len();
            }
        }
        self.toast(
            format!("Added {} download{}", n, if n == 1 { "" } else { "s" }),
            ToastKind::Info,
        );
        self.add.open = false;
        self.add.url.clear();
        self.add.file.clear();
        self.add.error = None;
        self.page = Page::Downloads;
    }

    // --------------------------------------------------------- drag and drop

    fn collect_urls_from_path(path: &std::path::Path, out: &mut Vec<String>) {
        let Ok(meta) = std::fs::metadata(path) else {
            return;
        };
        if !meta.is_file() || meta.len() > 8 * 1024 * 1024 {
            return;
        }
        let Ok(bytes) = std::fs::read(path) else {
            return;
        };
        if let Some(text) = util::decode_text(&bytes) {
            let found = util::extract_urls(&text);
            if !found.is_empty() {
                out.extend(found);
                return;
            }
        }
        // Older .url shortcuts can be UTF-16LE; try a lossy pass as a fallback.
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let lossy = String::from_utf16_lossy(&units);
        out.extend(util::extract_urls(&lossy));
    }

    fn ingest_dropped_files(&mut self, files: &[egui::DroppedFile]) {
        let mut urls: Vec<String> = Vec::new();
        for f in files {
            if let Some(path) = &f.path {
                Self::collect_urls_from_path(path, &mut urls);
            }
            if let Some(bytes) = &f.bytes {
                if let Some(text) = util::decode_text(bytes) {
                    urls.extend(util::extract_urls(&text));
                }
            }
            if f.path.is_none() && util::is_http_url(&f.name) {
                urls.push(f.name.clone());
            }
        }
        self.push_dropped_urls(urls);
    }

    fn push_dropped_urls(&mut self, urls: Vec<String>) {
        let mut added = 0usize;
        for u in urls {
            let u = u
                .trim()
                .trim_matches(|c| c == '"' || c == '\'')
                .to_string();
            if !util::is_http_url(&u) || u.len() > 2048 {
                continue;
            }
            if self.drop.items.iter().any(|i| i.url == u) {
                continue;
            }
            self.drop.items.push(DropItem { url: u, checked: true });
            added += 1;
        }
        if added > 0 {
            self.drop.open = true;
        } else if self.drop.items.is_empty() {
            self.toast(
                "No http(s) links found in the dropped item(s)".to_string(),
                ToastKind::Warn,
            );
        }
    }

    fn poll_dropped(&mut self, ctx: &Context) {
        if !self.ext_installed {
            let (hovered, dropped) = ctx.input(|i| {
                (
                    !i.raw.hovered_files.is_empty(),
                    i.raw.dropped_files.clone(),
                )
            });
            self.drop.hover = hovered;
            if !dropped.is_empty() {
                self.ingest_dropped_files(&dropped);
            }
        }
        while let Ok(msg) = self.ext_drop_rx.try_recv() {
            match msg {
                crate::drop_target::DropMsg::Hover(h) => {
                    self.drop.hover = h;
                }
                crate::drop_target::DropMsg::Drop { paths, urls } => {
                    let mut all = urls;
                    for p in paths {
                        Self::collect_urls_from_path(std::path::Path::new(&p), &mut all);
                    }
                    self.push_dropped_urls(all);
                }
            }
        }
    }

    fn enqueue_urls(&mut self, urls: Vec<String>) -> usize {
        let dir = self.settings.download_dir.clone();
        let conns = self.settings.default_conns;
        let mut n = 0usize;
        for u in urls {
            let mut req = AddReq {
                url: u,
                dir: Some(dir.clone()),
                file: None,
                conns: Some(conns),
                meta: Meta::default(),
                start: true,
            };
            let added = self.mgr.add(req.clone());
            if added.is_empty() {
                req.start = true;
                let _ = self.mgr.add(req);
            } else {
                n += added.len();
            }
        }
        n
    }

    fn ui_drop_overlay(&mut self, ctx: &Context, p: &Palette) {
        if !self.drop.hover {
            return;
        }
        let screen = ctx.screen_rect();
        let layer = egui::LayerId::new(egui::Order::Foreground, Id::new("drop_overlay"));
        let painter = ctx.layer_painter(layer);
        painter.rect_filled(
            screen,
            0.0,
            Color32::from_rgba_unmultiplied(6, 10, 18, 180),
        );
        let pulse = 0.5 + 0.5 * (self.time * 4.0).sin();
        painter.rect_stroke(
            screen.shrink(12.0),
            Rounding::same(18.0),
            Stroke::new(2.0 + pulse * 1.5, p.accent),
        );
        let c = screen.center();
        theme::paint_icon(
            &painter,
            c - Vec2::new(0.0, 42.0),
            46.0,
            p.accent,
            Icon::Download,
        );
        painter.text(
            c + Vec2::new(0.0, 16.0),
            Align2::CENTER_CENTER,
            "Drop links here",
            theme::bold(24.0),
            Color32::WHITE,
        );
        painter.text(
            c + Vec2::new(0.0, 50.0),
            Align2::CENTER_CENTER,
            "You can then tick which links to download",
            theme::regular(13.5),
            Color32::from_gray(205),
        );
    }

    fn ui_drop_dialog(&mut self, ctx: &Context, p: &Palette) {
        if !self.drop.open {
            return;
        }
        let t = ctx.animate_bool_with_time(Id::new("dropmodal"), self.drop.open, 0.15);
        let screen = ctx.screen_rect();
        egui::Area::new(Id::new("dropbackdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(
                    rect,
                    0.0,
                    Color32::from_rgba_unmultiplied(0, 0, 0, (140.0 * t) as u8),
                );
                if resp.clicked() {
                    self.drop.open = false;
                    self.drop.items.clear();
                }
            });

        let w = 720.0;
        let count = self.drop.items.len();
        let checked_n = self.drop.items.iter().filter(|i| i.checked).count();
        let pos = Pos2::new(
            screen.center().x - w / 2.0,
            screen.center().y - 260.0 + (1.0 - t) * 18.0,
        );
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new("drop_dialog")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .fixed_pos(pos)
            .min_width(w)
            .max_width(w)
            .frame(
                Frame::none()
                    .fill(p.card)
                    .rounding(Rounding::same(16.0))
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin {
                        left: 22.0,
                        right: 22.0,
                        top: 18.0,
                        bottom: 18.0,
                    }),
            )
            .show(ctx, |ui| {
                ui.set_width(w - 44.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Dropped links")
                            .font(theme::bold(18.0))
                            .color(p.text),
                    );
                    ui.add_space(8.0);
                    pill(
                        ui,
                        p,
                        &format!("{} link{}", count, if count == 1 { "" } else { "s" }),
                        true,
                        true,
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(26.0, 26.0), Sense::hover());
                        if theme::icon_button(ui, r, Icon::Close, true, "Close").clicked() {
                            cancel = true;
                        }
                    });
                });
                theme::hint(
                    ui,
                    "Pick the links you want. Checked items are added to the download queue.",
                    p,
                );
                ui.add_space(10.0);

                let all = count > 0 && checked_n == count;
                let mut all_mut = all;
                ui.horizontal(|ui| {
                    if ui.add(egui::Checkbox::new(&mut all_mut, "")).changed() {
                        for it in &mut self.drop.items {
                            it.checked = all_mut;
                        }
                    }
                    ui.label(
                        egui::RichText::new(format!("Select all ({})", count))
                            .font(theme::semibold(12.5))
                            .color(p.text),
                    );
                });
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(ui, |ui| {
                        for it in &mut self.drop.items {
                            let host = util::host_of(&it.url);
                            Frame::none()
                                .fill(p.input)
                                .rounding(Rounding::same(8.0))
                                .inner_margin(Margin {
                                    left: 8.0,
                                    right: 8.0,
                                    top: 6.0,
                                    bottom: 6.0,
                                })
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.add(egui::Checkbox::new(&mut it.checked, ""));
                                        ui.vertical(|ui| {
                                            ui.label(
                                                egui::RichText::new(host)
                                                    .font(theme::semibold(11.0))
                                                    .color(p.accent),
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&it.url)
                                                        .font(theme::regular(11.5))
                                                        .color(p.muted),
                                                )
                                                .truncate(),
                                            );
                                        });
                                    });
                                });
                            ui.add_space(4.0);
                        }
                    });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let label = format!("Download selected ({})", checked_n);
                    if theme::primary_button(ui, &label, 190.0, p).clicked() && checked_n > 0 {
                        confirm = true;
                    }
                    ui.add_space(8.0);
                    if theme::secondary_button(ui, "Cancel", 90.0, p).clicked() {
                        cancel = true;
                    }
                });
            });

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancel = true;
        }
        if confirm {
            let urls: Vec<String> = self
                .drop
                .items
                .iter()
                .filter(|i| i.checked)
                .map(|i| i.url.clone())
                .collect();
            let n = self.enqueue_urls(urls);
            self.drop.open = false;
            self.drop.items.clear();
            self.toast(
                format!("Added {} download{}", n, if n == 1 { "" } else { "s" }),
                ToastKind::Ok,
            );
            self.page = Page::Downloads;
        }
        if cancel {
            self.drop.open = false;
            self.drop.items.clear();
        }
    }

    fn handle_shot(&mut self, ctx: &Context) {
        if let Some((path, sent)) = &mut self.shot {
            if self.shot_start.elapsed() > Duration::from_millis(1400) && !*sent {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
                *sent = true;
            }
            let img = ctx.input(|i| {
                i.events.iter().find_map(|e| {
                    if let egui::Event::Screenshot { image, .. } = e {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            });
            if let Some(img) = img {
                let _ = save_png(path, &img);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    // ---------------------------------------------------------------- sidebar
    fn ui_sidebar(&mut self, ctx: &Context, p: &Palette) {
        egui::SidePanel::left("sidebar")
            .exact_width(228.0)
            .resizable(false)
            .frame(
                Frame::none()
                    .fill(p.sidebar)
                    .inner_margin(Margin {
                        left: 16.0,
                        right: 16.0,
                        top: 18.0,
                        bottom: 14.0,
                    }),
            )
            .show(ctx, |ui| {
                let (logo_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::hover());
                let mark = Rect::from_min_size(
                    Pos2::new(logo_rect.left(), logo_rect.top() + 2.0),
                    Vec2::new(40.0, 40.0),
                );
                theme::gradient_rect(
                    ui.painter(),
                    mark,
                    Rounding::same(12.0),
                    p.accent,
                    p.accent2,
                );
                theme::paint_icon(
                    ui.painter(),
                    mark.center(),
                    20.0,
                    Color32::WHITE,
                    Icon::Download,
                );
                theme::text_left(
                    ui.painter(),
                    ui.ctx(),
                    Pos2::new(mark.right() + 10.0, logo_rect.center().y - 6.0),
                    "IDM-RS",
                    theme::bold(17.0),
                    p.text,
                    120.0,
                );
                theme::text_left(
                    ui.painter(),
                    ui.ctx(),
                    Pos2::new(mark.right() + 10.0, logo_rect.center().y + 11.0),
                    "Rust download manager",
                    theme::regular(10.5),
                    p.muted,
                    140.0,
                );

                ui.add_space(18.0);
                let start_y = ui.cursor().min.y;
                let item_h = 42.0;
                let gap = 6.0;
                let idx = self.page as i32 as f32;
                self.nav_y += (idx * (item_h + gap) - self.nav_y) * 0.22;
                let pill = Rect::from_min_size(
                    Pos2::new(ui.max_rect().left(), start_y + self.nav_y),
                    Vec2::new(ui.available_width(), item_h),
                );
                ui.painter()
                    .rect_filled(pill, Rounding::same(10.0), p.accent.gamma_multiply(0.14));
                let bar = Rect::from_min_size(
                    Pos2::new(pill.left(), pill.top() + 9.0),
                    Vec2::new(3.0, item_h - 18.0),
                );
                ui.painter()
                    .rect_filled(bar, Rounding::same(2.0), p.accent);

                let active_count = self
                    .mgr
                    .snapshot()
                    .iter()
                    .filter(|t| t.status().active())
                    .count();
                let queued = self
                    .mgr
                    .snapshot()
                    .iter()
                    .filter(|t| t.status() == Status::Queued)
                    .count();
                let yt_active = self.yt.active_jobs();
                let items: [(Page, Icon, &str, Option<usize>); 6] = [
                    (Page::Downloads, Icon::Download, "Downloads", Some(active_count + queued)),
                    (Page::YouTube, Icon::Play, "YouTube", Some(yt_active)),
                    (Page::Completed, Icon::Check, "Completed", None),
                    (Page::Scheduled, Icon::Clock, "Scheduler", None),
                    (Page::Settings, Icon::Gear, "Settings", None),
                    (Page::About, Icon::Bolt, "About", None),
                ];
                for (page, icon, label, badge) in items {
                    let (rect, resp) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), item_h), Sense::click());
                    let hover = ctx.animate_bool_with_time(
                        Id::new(("nav", label)),
                        resp.hovered() && self.page != page,
                        0.12,
                    );
                    if hover > 0.01 {
                        ui.painter().rect_filled(
                            rect,
                            Rounding::same(10.0),
                            p.text.gamma_multiply(0.035 * hover),
                        );
                    }
                    let col = if self.page == page {
                        p.text
                    } else {
                        lerp_color(p.muted, p.text, hover)
                    };
                    theme::paint_icon(
                        ui.painter(),
                        Pos2::new(rect.left() + 20.0, rect.center().y),
                        18.0,
                        if self.page == page { p.accent } else { col },
                        icon,
                    );
                    theme::text_left(
                        ui.painter(),
                        ui.ctx(),
                        Pos2::new(rect.left() + 40.0, rect.center().y),
                        label,
                        if self.page == page {
                            theme::semibold(13.5)
                        } else {
                            theme::regular(13.5)
                        },
                        col,
                        rect.width() - 70.0,
                    );
                    if let Some(n) = badge {
                        if n > 0 {
                            let bw = theme::measure(ui.ctx(), &n.to_string(), theme::semibold(10.5))
                                + 14.0;
                            let br = Rect::from_min_size(
                                Pos2::new(rect.right() - bw - 12.0, rect.center().y - 9.0),
                                Vec2::new(bw, 18.0),
                            );
                            theme::badge(ui.painter(), ui.ctx(), br, &n.to_string(), p.accent);
                        }
                    }
                    if resp.clicked() && self.page != page {
                        self.page = page;
                        self.page_fade = 0.0;
                        ctx.request_repaint();
                    }
                    if resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                }

                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.label(
                        egui::RichText::new(concat!("v", env!("CARGO_PKG_VERSION"), "  ·  Rust + egui"))
                            .font(theme::regular(10.0))
                            .color(p.muted.gamma_multiply(0.8)),
                    );
                    ui.add_space(6.0);
                    self.theme_toggle_row(ui, ctx, p);
                    ui.add_space(10.0);
                    let (lim_rect, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 64.0),
                        Sense::hover(),
                    );
                    ui.painter()
                        .rect_filled(lim_rect, Rounding::same(12.0), p.card);
                    ui.painter().rect_stroke(
                        lim_rect,
                        Rounding::same(12.0),
                        Stroke::new(1.0, p.border),
                    );
                    theme::paint_icon(
                        ui.painter(),
                        Pos2::new(lim_rect.left() + 20.0, lim_rect.center().y),
                        16.0,
                        p.muted,
                        Icon::Bolt,
                    );
                    theme::text_left(
                        ui.painter(),
                        ui.ctx(),
                        Pos2::new(lim_rect.left() + 36.0, lim_rect.center().y - 9.0),
                        "Speed limit",
                        theme::regular(10.5),
                        p.muted,
                        120.0,
                    );
                    let limit_txt = if self.settings.speed_limit_kbps == 0 {
                        "Unlimited".to_string()
                    } else {
                        format!("{} KB/s", self.settings.speed_limit_kbps)
                    };
                    theme::text_left(
                        ui.painter(),
                        ui.ctx(),
                        Pos2::new(lim_rect.left() + 36.0, lim_rect.center().y + 8.0),
                        &limit_txt,
                        theme::semibold(12.5),
                        p.text,
                        140.0,
                    );
                });
            });
    }

    fn theme_toggle_row(&mut self, ui: &mut Ui, ctx: &Context, p: &Palette) {
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
        let hov = ctx.animate_bool_with_time(Id::new("themetoggle"), resp.hovered(), 0.12);
        if hov > 0.01 {
            ui.painter()
                .rect_filled(rect, Rounding::same(8.0), p.text.gamma_multiply(0.04 * hov));
        }
        theme::paint_icon(
            ui.painter(),
            Pos2::new(rect.left() + 14.0, rect.center().y),
            15.0,
            p.muted,
            if self.settings.dark { Icon::Moon } else { Icon::Sun },
        );
        theme::text_left(
            ui.painter(),
            ui.ctx(),
            Pos2::new(rect.left() + 30.0, rect.center().y),
            if self.settings.dark { "Dark theme" } else { "Light theme" },
            theme::regular(11.5),
            p.muted,
            140.0,
        );
        if resp.clicked() {
            self.settings.dark = !self.settings.dark;
            self.settings_dirty = true;
        }
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }

    // ------------------------------------------------------------------- top
    fn ui_top(&mut self, ctx: &Context, p: &Palette) {
        egui::TopBottomPanel::top("topbar")
            .exact_height(72.0)
            .frame(
                Frame::none()
                    .fill(p.bg)
                    .inner_margin(Margin {
                        left: 24.0,
                        right: 24.0,
                        top: 6.0,
                        bottom: 4.0,
                    }),
            )
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let (title, sub) = match self.page {
                    Page::Downloads => {
                        let tasks = self.mgr.snapshot();
                        let active = tasks.iter().filter(|t| t.status().active()).count();
                        let queued = tasks.iter().filter(|t| t.status() == Status::Queued).count();
                        (
                            "Downloads".to_string(),
                            format!(
                                "{} active  ·  {} queued  ·  {}",
                                active,
                                queued,
                                util::human_speed(self.smooth_total_speed as u64)
                            ),
                        )
                    }
                    Page::Completed => (
                        "Completed".to_string(),
                        format!("{} items in history", self.mgr.history.lock().unwrap().len()),
                    ),
                    Page::YouTube => (
                        "YouTube".to_string(),
                        format!(
                            "{} fetching  ·  yt-dlp + ffmpeg  ·  any length, up to 4K/8K",
                            self.yt.active_jobs()
                        ),
                    ),
                    Page::Scheduled => ("Scheduler".to_string(), "Timed queue control".to_string()),
                    Page::Settings => (
                        "Settings".to_string(),
                        "Engine, network lanes, appearance".to_string(),
                    ),
                    Page::About => (
                        "About".to_string(),
                        format!("IDM-RS {}", env!("CARGO_PKG_VERSION")),
                    ),
                };
                theme::page_title(ui.painter(), ui.ctx(), rect, &title, &sub, p);

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let resp = theme::primary_button(ui, "+  Add download", 150.0, p);
                    if resp.clicked() {
                        self.open_add_for(String::new());
                    }
                    ui.add_space(6.0);
                    let (r, _) = ui.allocate_exact_size(Vec2::new(34.0, 34.0), Sense::hover());
                    if theme::icon_button(ui, r, Icon::Play, true, "Resume all").clicked() {
                        self.mgr.resume_all();
                    }
                    let (r, _) = ui.allocate_exact_size(Vec2::new(34.0, 34.0), Sense::hover());
                    if theme::icon_button(ui, r, Icon::Pause, true, "Pause all").clicked() {
                        self.mgr.pause_all();
                    }
                    ui.add_space(8.0);
                    Frame::none()
                        .fill(p.input)
                        .rounding(Rounding::same(9.0))
                        .stroke(Stroke::new(1.0, p.border))
                        .inner_margin(Margin {
                            left: 10.0,
                            right: 10.0,
                            top: 7.0,
                            bottom: 7.0,
                        })
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (ir, _) =
                                    ui.allocate_exact_size(Vec2::new(16.0, 16.0), Sense::hover());
                                theme::paint_icon(
                                    ui.painter(),
                                    ir.center(),
                                    14.0,
                                    p.muted,
                                    Icon::Search,
                                );
                                ui.add(
                                    TextEdit::singleline(&mut self.search)
                                        .frame(false)
                                        .hint_text("Search")
                                        .desired_width(150.0),
                                );
                            });
                        });
                });
            });
    }

    // ---------------------------------------------------------------- status
    fn ui_status(&mut self, ctx: &Context, p: &Palette) {
        egui::TopBottomPanel::bottom("status")
            .exact_height(38.0)
            .frame(
                Frame::none()
                    .fill(p.sidebar)
                    .inner_margin(Margin {
                        left: 22.0,
                        right: 22.0,
                        top: 0.0,
                        bottom: 0.0,
                    }),
            )
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let painter = ui.painter();
                painter.rect_filled(
                    Rect::from_min_size(rect.min, Vec2::new(rect.width(), 1.0)),
                    0.0,
                    p.border,
                );
                let up = "↓";
                theme::text_left(
                    painter,
                    ui.ctx(),
                    Pos2::new(rect.left(), rect.center().y),
                    &format!(
                        "{}  {}  ·  {} active  ·  {} this session",
                        up,
                        util::human_speed(self.smooth_total_speed as u64),
                        self.mgr.snapshot().iter().filter(|t| t.status().active()).count(),
                        util::human_size(
                            self.mgr
                                .session_bytes
                                .load(std::sync::atomic::Ordering::Relaxed)
                        )
                    ),
                    theme::regular(11.5),
                    p.muted,
                    520.0,
                );
                let graph = Rect::from_min_size(
                    Pos2::new(rect.right() - 190.0, rect.center().y - 10.0),
                    Vec2::new(130.0, 20.0),
                );
                let samples = self.mgr.speed_samples.lock().unwrap().clone();
                theme::sparkline(painter, graph, &samples, p.accent);
                let limit = if self.settings.speed_limit_kbps == 0 {
                    "no limit".to_string()
                } else {
                    format!("limit {} KB/s", self.settings.speed_limit_kbps)
                };
                theme::text_right(
                    painter,
                    ui.ctx(),
                    Pos2::new(rect.right(), rect.center().y),
                    &limit,
                    theme::regular(10.5),
                    p.muted,
                    60.0,
                );
            });
    }

    // --------------------------------------------------------------- central
    fn ui_central(&mut self, ctx: &Context, p: &Palette) {
        egui::CentralPanel::default()
            .frame(
                Frame::none()
                    .fill(p.bg)
                    .inner_margin(Margin {
                        left: 24.0,
                        right: 24.0,
                        top: 6.0,
                        bottom: 10.0,
                    }),
            )
            .show(ctx, |ui| {
                self.page_fade = (self.page_fade + ctx.input(|i| i.stable_dt) * 6.0).min(1.0);
                let fade = self.page_fade;
                // Ambient background glows: two slow drifting accents behind the page.
                let area = ui.max_rect();
                let t = self.time;
                let c1 = Pos2::new(
                    area.right() - 140.0 + (t * 0.07).sin() * 50.0,
                    area.top() + 30.0 + (t * 0.11).cos() * 25.0,
                );
                theme::radial_glow(ui.painter(), c1, 420.0, p.accent, 0.055);
                let c2 = Pos2::new(
                    area.left() + 120.0 + (t * 0.05).cos() * 60.0,
                    area.bottom() - 70.0 + (t * 0.09).sin() * 30.0,
                );
                theme::radial_glow(ui.painter(), c2, 460.0, p.accent2, 0.045);
                ui.scope(|ui| {
                    ui.multiply_opacity(fade);
                    ui.add_space((1.0 - fade) * 10.0);
                    match self.page {
                        Page::Downloads => self.page_downloads(ui, p),
                        Page::YouTube => self.page_youtube(ui, p),
                        Page::Completed => self.page_completed(ui, p),
                        Page::Scheduled => self.page_scheduled(ui, p),
                        Page::Settings => self.page_settings(ui, p),
                        Page::About => self.page_about(ui, p),
                    }
                });
            });
    }

    // ------------------------------------------------------------------ youtube
    fn page_youtube(&mut self, ui: &mut Ui, p: &Palette) {
        self.yt.poll();
        if self.yt.active_jobs() > 0 {
            ui.ctx().request_repaint_after(Duration::from_millis(300));
        }

        if !self.yt.ready() {
            card(ui, p, |ui| {
                ui.label(
                    egui::RichText::new("yt-dlp.exe not found")
                        .font(theme::bold(14.0))
                        .color(p.warn),
                );
                theme::hint(
                    ui,
                    "Drop yt-dlp.exe next to IDM-RS.exe (or put it on PATH). GitHub: github.com/yt-dlp/yt-dlp/releases/latest",
                    p,
                );
                theme::hint(
                    ui,
                    "ffmpeg must be reachable too: 1080p and above are delivered as separate video+audio streams that have to be muxed.",
                    p,
                );
            });
            ui.add_space(12.0);
        }

        card(ui, p, |ui| {
            theme::section_title(ui, "YouTube link", p);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 310.0).max(190.0);
                let resp = text_input_w(
                    ui,
                    p,
                    &mut self.yt.url,
                    "Paste a YouTube link…",
                    w,
                );
                if !self.yt_focus {
                    resp.request_focus();
                    self.yt_focus = true;
                }
                ui.add_space(8.0);
                if theme::secondary_button(ui, "Paste", 62.0, p).clicked() {
                    if let Some(cb) = self.clipboard.as_mut() {
                        if let Ok(t) = cb.get_text() {
                            self.yt.url = t.trim().to_string();
                        }
                    }
                }
                ui.add_space(6.0);
                if theme::secondary_button(ui, "Clear", 58.0, p).clicked() {
                    self.yt.url.clear();
                }
                ui.add_space(8.0);
                let label = if self.yt.probing { "Fetching…" } else { "Fetch info" };
                if theme::primary_button(ui, label, 126.0, p).clicked() && !self.yt.probing {
                    self.yt.start_probe();
                }
            });
            ui.add_space(4.0);
            theme::hint(
                ui,
                "No duration cap: multi-hour videos are fine. Quality is limited only by what the uploader provided.",
                p,
            );
        });

        if self.yt.probing {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(16.0));
                ui.label(
                    egui::RichText::new("Reading formats from YouTube…")
                        .font(theme::regular(12.5))
                        .color(p.muted),
                );
            });
        }

        if let Some(err) = self.yt.error.clone() {
            ui.add_space(10.0);
            card(ui, p, |ui| {
                ui.label(
                    egui::RichText::new(err)
                        .font(theme::semibold(12.5))
                        .color(p.danger),
                );
                theme::hint(
                    ui,
                    "Blocked networks need a proxy: set it in the YouTube settings below (e.g. http://127.0.0.1:10808).",
                    p,
                );
            });
        }

        if let Some(info) = self.yt.info.clone() {
            ui.add_space(12.0);
            card(ui, p, |ui| {
                ui.label(
                    egui::RichText::new(&info.title)
                        .font(theme::bold(15.5))
                        .color(p.text),
                );
                ui.add_space(2.0);
                let mut meta = Vec::new();
                if !info.uploader.is_empty() {
                    meta.push(info.uploader.clone());
                }
                if info.duration > 0.0 {
                    meta.push(info.duration_text());
                }
                meta.push(format!("{} formats", info.heights.len()));
                ui.label(
                    egui::RichText::new(meta.join("   ·   "))
                        .font(theme::regular(12.0))
                        .color(p.muted),
                );
                if info.live {
                    ui.label(
                        egui::RichText::new("live stream — grab it after it ends, or use the last segment")
                            .font(theme::regular(11.5))
                            .color(p.warn),
                    );
                }
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    let max = info.max_height();
                    let mut opts: Vec<(&str, &str)> = vec![("best", "Best")];
                    for (v, l) in [
                        ("2160", "2160p"),
                        ("1440", "1440p"),
                        ("1080", "1080p"),
                        ("720", "720p"),
                        ("480", "480p"),
                    ] {
                        if max == 0 || v.parse::<u32>().unwrap_or(0) <= max {
                            opts.push((v, l));
                        }
                    }
                    for (v, l) in opts {
                        let enabled = !self.yt.audio_only;
                        if pill(ui, p, l, self.yt.quality == v, enabled).clicked() && enabled {
                            self.yt.quality = v.to_string();
                            self.settings.yt_quality = v.to_string();
                            self.settings_dirty = true;
                        }
                    }
                    ui.add_space(8.0);
                    if pill(ui, p, "Audio only", self.yt.audio_only, true).clicked() {
                        self.yt.audio_only = !self.yt.audio_only;
                    }
                    if pill(ui, p, "Subtitles", self.yt.subtitles, true).clicked() {
                        self.yt.subtitles = !self.yt.subtitles;
                    }
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if theme::primary_button(ui, "Download", 150.0, p).clicked() {
                        if self.yt.start_download() {
                            self.toast("YouTube job queued".to_string(), ToastKind::Ok);
                        } else if let Some(e) = self.yt.error.clone() {
                            self.toast(e, ToastKind::Err);
                        }
                    }
                    ui.add_space(8.0);
                    if theme::secondary_button(ui, "Clear finished", 140.0, p).clicked() {
                        self.yt.clear_finished();
                    }
                });
            });
        }

        let jobs: Vec<youtube::Job> = self
            .yt
            .jobs
            .lock()
            .map(|j| j.clone())
            .unwrap_or_default();
        if !jobs.is_empty() {
            ui.add_space(16.0);
            theme::section_title(ui, "YouTube queue", p);
            ui.add_space(8.0);
            for j in jobs.iter().rev() {
                card(ui, p, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(&j.title)
                                .font(theme::semibold(13.5))
                                .color(p.text),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let st = j.status;
                            let col = match st {
                                JobStatus::Done => p.success,
                                JobStatus::Error => p.danger,
                                JobStatus::Canceled => p.muted,
                                _ => p.accent,
                            };
                            ui.label(
                                egui::RichText::new(st.label())
                                    .font(theme::semibold(11.5))
                                    .color(col),
                            );
                        });
                    });
                    let (rect, _) =
                        ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.0), Sense::hover());
                    theme::progress_bar(
                        ui.painter(),
                        ui.ctx(),
                        rect,
                        j.percent / 100.0,
                        p,
                        self.time,
                        j.status == JobStatus::Downloading,
                    );
                    ui.add_space(6.0);
                    let mut bits: Vec<String> = vec![j.quality.clone()];
                    if j.height > 0 {
                        bits.push(format!("{}p", j.height));
                    }
                    if j.status == JobStatus::Done {
                        bits.push(if j.has_audio { "audio ok".into() } else { "no audio".into() });
                    }
                    if !j.speed.is_empty() {
                        bits.push(format!("{} /s", j.speed));
                    }
                    if !j.eta.is_empty() && j.eta != "NA" {
                        bits.push(format!("ETA {}", j.eta));
                    }
                    if !j.downloaded.is_empty() {
                        if j.total.is_empty() {
                            bits.push(j.downloaded.clone());
                        } else {
                            bits.push(format!("{} / {}", j.downloaded, j.total));
                        }
                    }
                    if !j.size.is_empty() {
                        bits.push(j.size.clone());
                    }
                    bits.push(format!("{:.0}%", j.percent));
                    ui.label(
                        egui::RichText::new(bits.join("   ·   "))
                            .font(theme::regular(11.5))
                            .color(p.muted),
                    );
                    if let Some(e) = &j.error {
                        ui.label(
                            egui::RichText::new(e)
                                .font(theme::semibold(11.5))
                                .color(p.danger),
                        );
                    }
                    if !j.log.is_empty() && j.status == JobStatus::Error {
                        theme::hint(ui, &j.log.join(" | "), p);
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if j.status.active()
                            && theme::secondary_button(ui, "Cancel", 110.0, p).clicked()
                        {
                            self.yt.cancel(j.id);
                        }
                        if j.status == JobStatus::Done
                            && !j.file.is_empty()
                            && theme::secondary_button(ui, "Play / open", 130.0, p).clicked()
                        {
                            let _ = std::process::Command::new("explorer").arg(&j.file).spawn();
                        }
                        if j.status == JobStatus::Done
                            && theme::secondary_button(ui, "Folder", 110.0, p).clicked()
                        {
                            let _ = std::process::Command::new("explorer")
                                .arg(std::path::Path::new(&j.file).parent().unwrap_or(std::path::Path::new(".")))
                                .spawn();
                        }
                    });
                });
            }
        }

        ui.add_space(18.0);
        card(ui, p, |ui| {
            theme::section_title(ui, "YouTube settings", p);
            ui.add_space(8.0);
            labeled_input(
                ui,
                p,
                "Save folder",
                &mut self.yt.dir,
                "C:\\Users\\you\\Downloads\\YouTube",
                false,
            );
            ui.add_space(8.0);
            labeled_input(
                ui,
                p,
                "Proxy (SOCKS/HTTP, optional)",
                &mut self.yt.proxy,
                "http://127.0.0.1:10808  or  socks5://127.0.0.1:1080",
                false,
            );
            ui.add_space(8.0);
            labeled_input(
                ui,
                p,
                "Cookies from browser (for age/region-locked videos)",
                &mut self.yt.cookies,
                "chrome  |  firefox  |  edge   (empty = none)",
                false,
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if theme::primary_button(ui, "Save", 120.0, p).clicked() {
                    self.settings.yt_dir = self.yt.dir.clone();
                    self.settings.yt_proxy = self.yt.proxy.clone();
                    self.settings.yt_cookies = self.yt.cookies.clone();
                    self.settings.yt_quality = self.yt.quality.clone();
                    self.settings_dirty = true;
                    self.toast("YouTube settings saved".to_string(), ToastKind::Ok);
                }
                ui.add_space(8.0);
                if theme::secondary_button(ui, "Re-detect tools", 160.0, p).clicked() {
                    let exe_dir = std::env::current_exe()
                        .ok()
                        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
                    self.yt.tools = youtube::Tools::detect(exe_dir.as_deref());
                    self.toast("Tool detection re-run".to_string(), ToastKind::Info);
                }
            });
        });
    }

    fn page_downloads(&mut self, ui: &mut Ui, p: &Palette) {
        let tasks = self.mgr.snapshot();
        let active = tasks.iter().filter(|t| t.status().active()).count();
        let queued = tasks.iter().filter(|t| t.status() == Status::Queued).count();
        let done_today = self
            .mgr
            .history
            .lock()
            .unwrap()
            .iter()
            .filter(|h| util::now_secs() - h.finished < 86400)
            .count();
        let total_bytes: u64 = self
            .mgr
            .history
            .lock()
            .unwrap()
            .iter()
            .filter(|h| util::now_secs() - h.finished < 86400)
            .map(|h| h.size)
            .sum();

        let gap = 12.0;
        let w = (ui.available_width() - gap * 2.0) / 3.0;
        ui.horizontal(|ui| {
            self.stat_card(
                ui,
                p,
                w,
                "Active downloads",
                &format!("{}", active),
                &format!("{}", util::human_speed(self.smooth_total_speed as u64)),
                p.accent,
                Icon::Bolt,
            );
            ui.add_space(gap);
            self.stat_card(
                ui,
                p,
                w,
                "In queue",
                &format!("{}", queued),
                "waiting for a slot",
                p.warn,
                Icon::Clock,
            );
            ui.add_space(gap);
            self.stat_card(
                ui,
                p,
                w,
                "Completed today",
                &format!("{}", done_today),
                &util::human_size(total_bytes),
                p.success,
                Icon::Check,
            );
        });

        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("TRANSFERS")
                    .font(theme::semibold(10.5))
                    .color(p.muted),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(120.0, 24.0), Sense::hover());
                theme::text_right(
                    ui.painter(),
                    ui.ctx(),
                    Pos2::new(r.right(), r.center().y),
                    &format!("{} items", tasks.len()),
                    theme::regular(10.5),
                    p.muted,
                    120.0,
                );
            });
        });
        ui.add_space(6.0);

        let filter = self.search.trim().to_ascii_lowercase();
        let mut rows: Vec<Arc<Download>> = tasks
            .into_iter()
            .filter(|t| t.status() != Status::Completed)
            .filter(|t| {
                filter.is_empty()
                    || t.file_name().to_ascii_lowercase().contains(&filter)
                    || t.url.to_ascii_lowercase().contains(&filter)
            })
            .collect();
        rows.sort_by_key(|t| {
            let order = match t.status() {
                Status::Downloading | Status::Connecting => 0,
                Status::Queued => 1,
                Status::Paused => 2,
                Status::Error => 3,
                _ => 4,
            };
            (order, std::cmp::Reverse(t.created))
        });

        if rows.is_empty() {
            self.empty_state(ui, p);
            return;
        }

        ScrollArea::vertical()
            .id_source("downloads_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for t in rows {
                    self.draw_task_row(ui, &t, p);
                    ui.add_space(8.0);
                }
                ui.add_space(8.0);
            });
    }

    fn stat_card(
        &self,
        ui: &mut Ui,
        p: &Palette,
        w: f32,
        label: &str,
        value: &str,
        sub: &str,
        color: Color32,
        icon: Icon,
    ) {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 84.0), Sense::hover());
        let hov = ui.ctx().animate_bool_with_time(
            ui.id().with(("statcard", label)),
            resp.hovered(),
            0.18,
        );
        let rect = rect.translate(Vec2::new(0.0, -2.0 * hov));
        if hov > 0.01 {
            theme::radial_glow(
                ui.painter(),
                Pos2::new(rect.right() - 30.0, rect.top() + 20.0),
                150.0,
                color,
                0.07 * hov,
            );
        }
        ui.painter().rect_filled(rect, Rounding::same(14.0), p.card);
        ui.painter()
            .rect_stroke(
                rect,
                Rounding::same(14.0),
                Stroke::new(1.0, lerp_color(p.border, color.gamma_multiply(0.55), hov)),
            );
        let bar_w = rect.width() * 0.34 * hov;
        if bar_w > 1.0 {
            let bar = Rect::from_min_size(
                Pos2::new(rect.left() + 16.0, rect.bottom() - 1.0),
                Vec2::new(bar_w, 2.0),
            );
            theme::gradient_rect(ui.painter(), bar, Rounding::same(1.0), color, p.accent2);
        }
        let cs = 38.0 + 4.0 * hov;
        let circle = Rect::from_center_size(
            Pos2::new(rect.right() - 33.0, rect.top() + 33.0),
            Vec2::new(cs, cs),
        );
        ui.painter()
            .rect_filled(circle, Rounding::same(11.0), color.gamma_multiply(0.14));
        theme::paint_icon(
            ui.painter(),
            circle.center(),
            18.0,
            color,
            icon,
        );
        theme::text_left(
            ui.painter(),
            ui.ctx(),
            Pos2::new(rect.left() + 16.0, rect.top() + 22.0),
            label,
            theme::regular(11.5),
            p.muted,
            rect.width() - 80.0,
        );
        theme::text_left(
            ui.painter(),
            ui.ctx(),
            Pos2::new(rect.left() + 16.0, rect.top() + 47.0),
            value,
            theme::bold(26.0),
            p.text,
            rect.width() - 80.0,
        );
        theme::text_left(
            ui.painter(),
            ui.ctx(),
            Pos2::new(rect.left() + 16.0, rect.top() + 70.0),
            sub,
            theme::regular(10.5),
            color,
            rect.width() - 30.0,
        );
    }

    fn empty_state(&mut self, ui: &mut Ui, p: &Palette) {
        let h = ui.available_height().max(240.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
        let t = self.time;
        let bob = (t * 1.4).sin() * 4.0;
        let c = Pos2::new(rect.center().x, rect.center().y - 40.0 + bob);
        let outer = 74.0;
        for i in 0..3 {
            let r = outer - i as f32 * 12.0;
            ui.painter().circle_filled(
                c,
                r,
                p.accent.gamma_multiply(0.05 + 0.02 * i as f32),
            );
        }
        theme::paint_icon(ui.painter(), c, 40.0, p.accent, Icon::Download);
        theme::text_center(
            ui.painter(),
            ui.ctx(),
            Pos2::new(c.x, c.y + 100.0),
            "No downloads yet",
            theme::bold(20.0),
            p.text,
            rect.width() - 40.0,
        );
        theme::text_center(
            ui.painter(),
            ui.ctx(),
            Pos2::new(c.x, c.y + 126.0),
            "Paste a link anywhere and IDM-RS picks it up — or add one manually.",
            theme::regular(12.5),
            p.muted,
            rect.width() - 80.0,
        );
        let btn = Rect::from_center_size(Pos2::new(c.x, c.y + 168.0), Vec2::new(170.0, 38.0));
        let resp = ui.interact(btn, Id::new("empty_add"), Sense::click());
        theme::gradient_rect(
            ui.painter(),
            btn,
            Rounding::same(10.0),
            p.accent,
            p.accent2,
        );
        theme::text_center(
            ui.painter(),
            ui.ctx(),
            btn.center(),
            "+  Add download",
            theme::semibold(13.5),
            Color32::WHITE,
            btn.width() - 10.0,
        );
        if resp.clicked() {
            self.open_add_for(String::new());
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }

    fn draw_task_row(&mut self, ui: &mut Ui, dl: &Arc<Download>, p: &Palette) {
        let id = dl.id;
        let ctx = ui.ctx().clone();
        let expanded = self.expanded.contains(&id);
        let row_h = if expanded { 186.0 } else { 86.0 };
        let (rect, resp) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), row_h),
            Sense::click(),
        );
        let hover = ctx.animate_bool_with_time(Id::new(("row", id)), resp.hovered(), 0.15);
        let bg = lerp_color(p.card, p.card_hover, hover);
        if hover > 0.02 {
            theme::soft_shadow(ui.painter(), rect, Rounding::same(14.0), hover);
        }
        ui.painter().rect_filled(rect, Rounding::same(14.0), bg);
        ui.painter().rect_stroke(
            rect,
            Rounding::same(14.0),
            Stroke::new(1.0, lerp_color(p.border, p.accent.gamma_multiply(0.55), hover * 0.8)),
        );

        let st = dl.status();
        let sc = status_color(st, p);
        let name = dl.file_name();
        let cat = util::category_icon(&name);
        let cc = cat_color(cat, p);

        let badge = Rect::from_min_size(
            Pos2::new(rect.left() + 16.0, rect.top() + 20.0),
            Vec2::new(46.0, 46.0),
        );
        ui.painter()
            .rect_filled(badge, Rounding::same(12.0), cc.gamma_multiply(0.15));
        theme::text_center(
            ui.painter(),
            &ctx,
            badge.center(),
            &ext_label(&name),
            theme::semibold(10.5),
            cc,
            badge.width() - 4.0,
        );

        let right_w = 206.0;
        let name_w = (rect.width() - 74.0 - right_w).max(120.0);
        theme::text_left(
            ui.painter(),
            &ctx,
            Pos2::new(rect.left() + 74.0, rect.top() + 25.0),
            &name,
            theme::semibold(13.5),
            p.text,
            name_w,
        );
        let total = dl.total();
        let size_txt = if total > 0 {
            format!("{} / {}", util::human_size(dl.done()), util::human_size(total))
        } else {
            util::human_size(dl.done())
        };
        let eta = dl.eta.load(std::sync::atomic::Ordering::Relaxed);
        let mut meta = format!(
            "{}  ·  {}  ·  {} connections",
            util::host_of(&dl.url),
            size_txt,
            dl.conns
        );
        if st == Status::Downloading && total > 0 {
            meta.push_str(&format!("  ·  {} left", util::fmt_eta(eta)));
        } else if st == Status::Error {
            if let Some(e) = dl.error.lock().unwrap().clone() {
                meta = e;
            }
        } else if st == Status::Paused || st == Status::Queued {
            meta = format!("{}  ·  {}", util::host_of(&dl.url), size_txt);
        }
        theme::text_left(
            ui.painter(),
            &ctx,
            Pos2::new(rect.left() + 74.0, rect.top() + 45.0),
            &meta,
            theme::regular(11.0),
            if st == Status::Error { p.danger } else { p.muted },
            name_w,
        );

        let bar = Rect::from_min_size(
            Pos2::new(rect.left() + 74.0, rect.top() + 66.0),
            Vec2::new(name_w, 5.0),
        );
        let e = self.smooth.get(&id).map(|s| s.frac).unwrap_or(dl.percent());
        if total == 0 && matches!(st, Status::Downloading | Status::Connecting) {
            theme::indeterminate_bar(ui.painter(), bar, p, self.time);
        } else {
            theme::progress_bar(
                ui.painter(),
                &ctx,
                bar,
                e,
                p,
                self.time,
                matches!(st, Status::Downloading | Status::Connecting),
            );
        }

        // right side: status + speed
        let label = match st {
            Status::Downloading => format!("{:.0}%", dl.percent() * 100.0),
            Status::Connecting => "…".to_string(),
            _ => st.label().to_string(),
        };
        theme::text_right(
            ui.painter(),
            &ctx,
            Pos2::new(rect.right() - 16.0, rect.top() + 24.0),
            &label,
            theme::mono(13.0),
            sc,
            right_w - 40.0,
        );
        let speed = self.smooth.get(&id).map(|s| s.speed).unwrap_or(0.0) as u64;
        let speed_txt = if st == Status::Downloading {
            util::human_speed(speed)
        } else {
            match st {
                Status::Queued => "in queue".into(),
                Status::Paused => "paused".into(),
                Status::Error => "failed".into(),
                _ => String::new(),
            }
        };
        theme::text_right(
            ui.painter(),
            &ctx,
            Pos2::new(rect.right() - 16.0, rect.top() + 43.0),
            &speed_txt,
            theme::mono(10.5),
            p.muted,
            right_w - 40.0,
        );

        // action buttons
        let btn_size = 28.0;
        let mut bx = rect.right() - 16.0 - btn_size;
        let by = rect.top() + 54.0;
        let r = Rect::from_min_size(Pos2::new(bx, by), Vec2::splat(btn_size));
        if theme::icon_button(ui, r, Icon::Trash, true, "Remove").clicked() {
            self.delete_confirm = Some(id);
        }
        bx -= btn_size + 4.0;
        let r = Rect::from_min_size(Pos2::new(bx, by), Vec2::splat(btn_size));
        if theme::icon_button(ui, r, Icon::Folder, true, "Show in folder").clicked() {
            if std::path::Path::new(&dl.path_string()).exists() {
                util::reveal_in_explorer(&dl.path_string());
            } else {
                util::open_dir(&dl.dir);
            }
        }
        bx -= btn_size + 4.0;
        let r = Rect::from_min_size(Pos2::new(bx, by), Vec2::splat(btn_size));
        let (act_icon, act_tip) = match st {
            Status::Downloading | Status::Connecting => (Icon::Pause, "Pause"),
            Status::Paused => (Icon::Play, "Resume"),
            Status::Error => (Icon::Refresh, "Retry"),
            _ => (Icon::Play, "Start"),
        };
        if theme::icon_button(ui, r, act_icon, true, act_tip).clicked() {
            match st {
                Status::Downloading | Status::Connecting => self.mgr.pause(id),
                Status::Paused => self.mgr.resume(id),
                Status::Error => self.mgr.retry(id),
                Status::Queued => self.mgr.resume(id),
                _ => {}
            }
        }
        bx -= btn_size + 4.0;
        let r = Rect::from_min_size(Pos2::new(bx, by), Vec2::splat(btn_size));
        let chev = if expanded { Icon::Up } else { Icon::Chevron };
        if theme::icon_button(ui, r, chev, true, "Details").clicked() {
            if expanded {
                self.expanded.remove(&id);
            } else {
                self.expanded.insert(id);
            }
        }

        if resp.clicked() && !resp.hovered() {
            // no-op; kept for future selection
        }
        if resp.double_clicked() {
            if std::path::Path::new(&dl.path_string()).exists() {
                util::open_file(&dl.path_string());
            }
        }
        resp.context_menu(|ui| {
            if ui.button("Open file").clicked() {
                util::open_file(&dl.path_string());
                ui.close_menu();
            }
            if ui.button("Show in folder").clicked() {
                util::reveal_in_explorer(&dl.path_string());
                ui.close_menu();
            }
            if ui.button("Copy URL").clicked() {
                ui.ctx().copy_text(dl.url.clone());
                ui.close_menu();
            }
            if ui.button("Retry").clicked() {
                self.mgr.retry(id);
                ui.close_menu();
            }
            if ui.button("Remove…").clicked() {
                self.delete_confirm = Some(id);
                ui.close_menu();
            }
        });

        if expanded {
            self.draw_row_details(ui, dl, rect, p);
        }
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }

    fn draw_row_details(&mut self, ui: &mut Ui, dl: &Arc<Download>, row: Rect, p: &Palette) {
        let top = row.top() + 96.0;
        let left = row.left() + 74.0;
        let width = row.width() - 74.0 - 24.0;
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(row.left() + 16.0, row.top() + 86.0),
                Vec2::new(row.width() - 32.0, 1.0),
            ),
            0.0,
            p.border,
        );
        theme::text_left(
            ui.painter(),
            ui.ctx(),
            Pos2::new(left, top + 8.0),
            "CONNECTIONS",
            theme::semibold(9.5),
            p.muted,
            120.0,
        );
        let segs = dl.segments.lock().unwrap().clone();
        let total = dl.total().max(1);
        let bar = Rect::from_min_size(Pos2::new(left, top + 20.0), Vec2::new(width, 12.0));
        ui.painter().rect_filled(bar, Rounding::same(4.0), p.track);
        for (i, s) in segs.iter().enumerate() {
            let x0 = bar.left() + bar.width() * (s.start as f32 / total as f32);
            let x1 = bar.left() + bar.width() * ((s.end + 1) as f32 / total as f32);
            let seg_rect = Rect::from_min_max(
                Pos2::new(x0 + 0.5, bar.top()),
                Pos2::new((x1 - 0.5).max(x0 + 1.0), bar.bottom()),
            );
            let col = lerp_color(p.accent, p.accent2, i as f32 / segs.len().max(1) as f32);
            ui.painter().rect_filled(seg_rect, Rounding::same(4.0), p.text.gamma_multiply(0.08));
            if s.len() > 0 && s.done > 0 {
                let frac = (s.done as f32 / s.len() as f32).clamp(0.0, 1.0);
                let fill = Rect::from_min_max(
                    seg_rect.min,
                    Pos2::new(seg_rect.left() + seg_rect.width() * frac, seg_rect.bottom()),
                );
                ui.painter().rect_filled(fill, Rounding::same(4.0), col);
            }
        }
        let info = format!(
            "{}  ·  {} segments  ·  {}  ·  {}",
            dl.status().label(),
            segs.len(),
            util::human_size(dl.done()),
            if dl.retries.load(std::sync::atomic::Ordering::Relaxed) > 0 {
                format!(
                    "{} retries",
                    dl.retries.load(std::sync::atomic::Ordering::Relaxed)
                )
            } else {
                "no retries".to_string()
            }
        );
        theme::text_left(
            ui.painter(),
            ui.ctx(),
            Pos2::new(left, top + 44.0),
            &info,
            theme::regular(10.5),
            p.muted,
            width,
        );
        theme::text_left(
            ui.painter(),
            ui.ctx(),
            Pos2::new(left, top + 62.0),
            &dl.path_string(),
            theme::regular(10.0),
            p.muted.gamma_multiply(0.9),
            width,
        );
        let btn = Rect::from_min_size(Pos2::new(left, top + 74.0), Vec2::new(120.0, 28.0));
        let resp = ui.interact(btn, Id::new(("openrow", dl.id)), Sense::click());
        ui.painter()
            .rect_filled(btn, Rounding::same(8.0), p.accent.gamma_multiply(0.12));
        theme::text_center(
            ui.painter(),
            ui.ctx(),
            btn.center(),
            "Open file",
            theme::semibold(11.5),
            p.accent,
            110.0,
        );
        if resp.clicked() {
            util::open_file(&dl.path_string());
        }
    }

    // ------------------------------------------------------------- completed
    fn page_completed(&mut self, ui: &mut Ui, p: &Palette) {
        let items = self.mgr.history.lock().unwrap().clone();
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("HISTORY")
                    .font(theme::semibold(10.5))
                    .color(p.muted),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(110.0, 28.0), Sense::hover());
                if theme::secondary_button(ui, "Clear all", 100.0, p).clicked() {
                    self.mgr.history.lock().unwrap().clear();
                    self.mgr.save_history();
                }
                let _ = r;
            });
        });
        ui.add_space(6.0);
        if items.is_empty() {
            let (rect, _) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), ui.available_height().max(200.0)),
                Sense::hover(),
            );
            theme::text_center(
                ui.painter(),
                ui.ctx(),
                rect.center(),
                "Nothing finished yet",
                theme::bold(18.0),
                p.muted,
                rect.width(),
            );
            return;
        }
        ScrollArea::vertical()
            .id_source("hist_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for h in items {
                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 64.0),
                        Sense::click(),
                    );
                    let hover = ui
                        .ctx()
                        .animate_bool_with_time(Id::new(("hist", &h.path)), resp.hovered(), 0.12);
                    ui.painter().rect_filled(
                        rect,
                        Rounding::same(12.0),
                        lerp_color(p.card, p.card_hover, hover),
                    );
                    ui.painter()
                        .rect_stroke(rect, Rounding::same(12.0), Stroke::new(1.0, p.border));
                    let name = std::path::Path::new(&h.path)
                        .file_name()
                        .map(|x| x.to_string_lossy().to_string())
                        .unwrap_or_else(|| h.path.clone());
                    let cc = cat_color(util::category_icon(&name), p);
                    let badge = Rect::from_min_size(
                        Pos2::new(rect.left() + 14.0, rect.top() + 14.0),
                        Vec2::new(36.0, 36.0),
                    );
                    ui.painter()
                        .rect_filled(badge, Rounding::same(10.0), cc.gamma_multiply(0.15));
                    theme::paint_icon(
                        ui.painter(),
                        badge.center(),
                        15.0,
                        cc,
                        Icon::Check,
                    );
                    theme::text_left(
                        ui.painter(),
                        ui.ctx(),
                        Pos2::new(rect.left() + 62.0, rect.top() + 24.0),
                        &name,
                        theme::semibold(13.0),
                        p.text,
                        rect.width() - 220.0,
                    );
                    theme::text_left(
                        ui.painter(),
                        ui.ctx(),
                        Pos2::new(rect.left() + 62.0, rect.top() + 43.0),
                        &format!(
                            "{}  ·  {}  ·  {}",
                            util::human_size(h.size),
                            util::fmt_duration(h.secs),
                            util::fmt_timestamp(h.finished)
                        ),
                        theme::regular(10.5),
                        p.muted,
                        rect.width() - 220.0,
                    );
                    let opened = Rect::from_min_size(
                        Pos2::new(rect.right() - 96.0, rect.top() + 18.0),
                        Vec2::new(80.0, 28.0),
                    );
                    let r2 = ui.interact(opened, Id::new(("hopen", &h.path)), Sense::click());
                    ui.painter().rect_filled(
                        opened,
                        Rounding::same(8.0),
                        p.accent.gamma_multiply(0.12),
                    );
                    theme::text_center(
                        ui.painter(),
                        ui.ctx(),
                        opened.center(),
                        "Open",
                        theme::semibold(11.0),
                        p.accent,
                        76.0,
                    );
                    if r2.clicked() {
                        util::open_file(&h.path);
                    }
                    if resp.double_clicked() {
                        util::reveal_in_explorer(&h.path);
                    }
                    ui.add_space(8.0);
                }
            });
    }

    // ------------------------------------------------------------- scheduled
    fn page_scheduled(&mut self, ui: &mut Ui, p: &Palette) {
        ScrollArea::vertical()
            .id_source("sched_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_max_width(820.0);
                card(ui, p, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Scheduled downloads")
                                .font(theme::bold(16.0))
                                .color(p.text),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::toggle(
                                ui,
                                &mut self.settings.scheduler_enabled,
                                "sched",
                                p,
                            )
                            .changed()
                            {
                                self.settings_dirty = true;
                            }
                        });
                    });
                    theme::hint(
                        ui,
                        "IDM-RS starts the queue inside the window and pauses all transfers outside it.",
                        p,
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new("Start time")
                                    .font(theme::semibold(11.5))
                                    .color(p.muted),
                            );
                            let mut f = Frame::none()
                                .fill(p.input)
                                .rounding(Rounding::same(9.0))
                                .stroke(Stroke::new(1.0, p.border))
                                .inner_margin(Margin {
                                    left: 10.0,
                                    right: 10.0,
                                    top: 7.0,
                                    bottom: 7.0,
                                });
                            f.show(ui, |ui| {
                                ui.add(
                                    TextEdit::singleline(&mut self.settings.schedule_start)
                                        .frame(false)
                                        .hint_text("01:00")
                                        .desired_width(70.0),
                                );
                            });
                        });
                        ui.add_space(16.0);
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new("Stop time")
                                    .font(theme::semibold(11.5))
                                    .color(p.muted),
                            );
                            let mut f = Frame::none()
                                .fill(p.input)
                                .rounding(Rounding::same(9.0))
                                .stroke(Stroke::new(1.0, p.border))
                                .inner_margin(Margin {
                                    left: 10.0,
                                    right: 10.0,
                                    top: 7.0,
                                    bottom: 7.0,
                                });
                            f.show(ui, |ui| {
                                ui.add(
                                    TextEdit::singleline(&mut self.settings.schedule_stop)
                                        .frame(false)
                                        .hint_text("07:00")
                                        .desired_width(70.0),
                                );
                            });
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::secondary_button(ui, "Start queue now", 130.0, p).clicked() {
                                self.mgr.resume_all();
                                self.toast("Queue started", ToastKind::Info);
                            }
                        });
                    });
                    if util::parse_hhmm(&self.settings.schedule_start).is_none()
                        || util::parse_hhmm(&self.settings.schedule_stop).is_none()
                    {
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new("Use 24h HH:MM format, e.g. 01:30")
                                .font(theme::regular(10.5))
                                .color(p.danger),
                        );
                    }
                });
                ui.add_space(12.0);
                card(ui, p, |ui| {
                    ui.label(
                        egui::RichText::new("How the window behaves")
                            .font(theme::semibold(14.0))
                            .color(p.text),
                    );
                    ui.add_space(6.0);
                    for line in [
                        "Inside the window: queued downloads start automatically when a slot is free.",
                        "Outside the window: active transfers are paused and keep their progress on disk.",
                        "Progress is resumable, so no bytes are re-downloaded after a pause.",
                        "Windows that cross midnight are supported (e.g. 23:00 → 06:00).",
                    ] {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
                            ui.painter().circle_filled(
                                r.center(),
                                3.0,
                                p.accent,
                            );
                            ui.label(
                                egui::RichText::new(line)
                                    .font(theme::regular(11.5))
                                    .color(p.muted),
                            );
                        });
                    }
                });
            });
    }

    // -------------------------------------------------------------- settings
    fn page_settings(&mut self, ui: &mut Ui, p: &Palette) {
        ScrollArea::vertical()
            .id_source("settings_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_max_width(860.0);
                ui.add_space(2.0);

                card(ui, p, |ui| {
                    ui.label(
                        egui::RichText::new("Download engine")
                            .font(theme::bold(16.0))
                            .color(p.text),
                    );
                    theme::hint(ui, "Segmented transfer settings applied to new downloads.", p);
                    ui.add_space(12.0);

                    setting_row(ui, p, "Download folder", "Where new files are stored", |ui| {
                        let mut f = Frame::none()
                            .fill(p.input)
                            .rounding(Rounding::same(8.0))
                            .stroke(Stroke::new(1.0, p.border))
                            .inner_margin(Margin {
                                left: 8.0,
                                right: 8.0,
                                top: 6.0,
                                bottom: 6.0,
                            });
                        f.show(ui, |ui| {
                            ui.add(
                                TextEdit::singleline(&mut self.settings.download_dir)
                                    .frame(false)
                                    .desired_width(300.0),
                            );
                        });
                        if theme::secondary_button(ui, "Browse…", 84.0, p).clicked() {
                            let (tx, rx) = std::sync::mpsc::channel();
                            let start = self.settings.download_dir.clone();
                            std::thread::spawn(move || {
                                let r = rfd::FileDialog::new()
                                    .set_directory(&start)
                                    .pick_folder();
                                let _ = tx.send(r.map(|x| x.to_string_lossy().to_string()));
                            });
                            self.settings_dir_rx = Some(rx);
                        }
                    });

                    for _ in 0..1 {}
                    setting_row(ui, p, "Parallel downloads", "How many items may run at once", |ui| {
                        ui.add(
                            egui::Slider::new(&mut self.settings.max_concurrent, 1..=8)
                                .show_value(true),
                        );
                    });
                    setting_row(ui, p, "Connections per file", "Default segment count", |ui| {
                        ui.add(
                            egui::Slider::new(&mut self.settings.default_conns, 1..=32)
                                .show_value(true),
                        );
                    });
                    setting_row(ui, p, "Retries", "Attempts per segment before failing", |ui| {
                        ui.add(egui::DragValue::new(&mut self.settings.max_retries).range(0..=30));
                    });
                    setting_row(ui, p, "Speed limit", "0 means unlimited", |ui| {
                        ui.add(
                            egui::DragValue::new(&mut self.settings.speed_limit_kbps)
                                .range(0..=204800)
                                .suffix(" KB/s"),
                        );
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Start queued downloads automatically")
                                .font(theme::regular(12.0))
                                .color(p.text),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::toggle(ui, &mut self.settings.auto_start, "autostart", p)
                                .changed()
                            {
                                self.settings_dirty = true;
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Sort downloads into category folders")
                                .font(theme::regular(12.0))
                                .color(p.text),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::toggle(ui, &mut self.settings.categorize, "categorize", p)
                                .changed()
                            {
                                self.settings_dirty = true;
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Watch clipboard for links")
                                .font(theme::regular(12.0))
                                .color(p.text),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::toggle(ui, &mut self.settings.clipboard_watch, "clip", p)
                                .changed()
                            {
                                self.settings_dirty = true;
                            }
                        });
                    });
                });

                ui.add_space(12.0);
                card(ui, p, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Network lanes")
                                .font(theme::bold(16.0))
                                .color(p.text),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::secondary_button(ui, "Rescan adapters", 124.0, p).clicked() {
                                self.adapters = detect_adapters();
                                self.toast("Adapters rescanned", ToastKind::Info);
                            }
                        });
                    });
                    theme::hint(
                        ui,
                        "Each lane is an independent route: a network adapter IP or a proxy. Segments are spread across all enabled lanes, so one file can use several internet connections at once.",
                        p,
                    );
                    ui.add_space(10.0);
                    ui.label(
                        egui::RichText::new("DETECTED ADAPTERS")
                            .font(theme::semibold(9.5))
                            .color(p.muted),
                    );
                    ui.add_space(4.0);
                    if self.adapters.is_empty() {
                        theme::hint(ui, "No external IPv4 adapters detected.", p);
                    }
                    let adapters = self.adapters.clone();
                    for (name, ip) in adapters {
                        let mut enabled = self
                            .settings
                            .lanes
                            .iter()
                            .any(|l| l.bind_ip == ip && l.enabled);
                        let exists = self.settings.lanes.iter().any(|l| l.bind_ip == ip);
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(Vec2::new(8.0, 8.0), Sense::hover());
                            ui.painter().circle_filled(
                                r.center(),
                                3.5,
                                if enabled { p.success } else { p.muted },
                            );
                            ui.label(
                                egui::RichText::new(&name)
                                    .font(theme::semibold(12.0))
                                    .color(p.text),
                            );
                            ui.label(
                                egui::RichText::new(&ip).font(theme::mono(10.5)).color(p.muted),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if theme::toggle(
                                    ui,
                                    &mut enabled,
                                    &format!("lane{}", ip),
                                    p,
                                )
                                .changed()
                                {
                                    if enabled {
                                        if exists {
                                            for l in self.settings.lanes.iter_mut() {
                                                if l.bind_ip == ip {
                                                    l.enabled = true;
                                                }
                                            }
                                        } else {
                                            self.settings.lanes.push(LaneCfg {
                                                enabled: true,
                                                name: name.clone(),
                                                bind_ip: ip.clone(),
                                                proxy: String::new(),
                                            });
                                        }
                                    } else {
                                        for l in self.settings.lanes.iter_mut() {
                                            if l.bind_ip == ip {
                                                l.enabled = false;
                                            }
                                        }
                                    }
                                    self.settings_dirty = true;
                                }
                            });
                        });
                    }
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new("PROXY LANES")
                            .font(theme::semibold(9.5))
                            .color(p.muted),
                    );
                    ui.add_space(4.0);
                    let mut remove: Option<usize> = None;
                    let count = self.settings.lanes.len();
                    for i in 0..count {
                        if !self.settings.lanes[i].proxy.is_empty() {
                            ui.horizontal(|ui| {
                                let lane = &mut self.settings.lanes[i];
                                let mut f = Frame::none()
                                    .fill(p.input)
                                    .rounding(Rounding::same(8.0))
                                    .stroke(Stroke::new(1.0, p.border))
                                    .inner_margin(Margin {
                                        left: 8.0,
                                        right: 8.0,
                                        top: 5.0,
                                        bottom: 5.0,
                                    });
                                f.show(ui, |ui| {
                                    ui.add(
                                        TextEdit::singleline(&mut lane.proxy)
                                            .frame(false)
                                            .hint_text("http://host:port or socks5://host:port")
                                            .desired_width(280.0),
                                    );
                                });
                                let mut en = lane.enabled;
                                if theme::toggle(ui, &mut en, &format!("proxy{}", i), p).changed() {
                                    lane.enabled = en;
                                }
                                if theme::icon_button(
                                    ui,
                                    Rect::from_min_size(
                                        Pos2::new(ui.cursor().min.x + 4.0, ui.cursor().min.y + 4.0),
                                        Vec2::splat(24.0),
                                    ),
                                    Icon::Trash,
                                    true,
                                    "Remove lane",
                                )
                                .clicked()
                                {
                                    remove = Some(i);
                                }
                            });
                        }
                    }
                    if let Some(i) = remove {
                        self.settings.lanes.remove(i);
                        self.settings_dirty = true;
                    }
                    if theme::secondary_button(ui, "+  Add proxy lane", 140.0, p).clicked() {
                        self.settings.lanes.push(LaneCfg {
                            enabled: true,
                            name: format!("Proxy {}", self.settings.lanes.len() + 1),
                            bind_ip: String::new(),
                            proxy: "socks5://127.0.0.1:1080".into(),
                        });
                        self.settings_dirty = true;
                    }
                });

                ui.add_space(12.0);
                card(ui, p, |ui| {
                    ui.label(
                        egui::RichText::new("Data & diagnostics")
                            .font(theme::bold(16.0))
                            .color(p.text),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if theme::secondary_button(ui, "Open data folder", 150.0, p).clicked() {
                            util::open_dir(&self.mgr.paths.data.to_string_lossy());
                        }
                        if theme::secondary_button(ui, "Open log", 110.0, p).clicked() {
                            util::open_file(&self.mgr.paths.log.to_string_lossy());
                        }
                        if theme::secondary_button(ui, "Reset settings", 130.0, p).clicked() {
                            self.settings = Settings::default();
                            self.settings_dirty = true;
                            self.toast("Settings reset to defaults", ToastKind::Warn);
                        }
                    });
                    ui.add_space(6.0);
                    theme::hint(
                        ui,
                        "Queue, settings and history are stored in %APPDATA%\\IDM-RS. Partial files live next to the target file with a .idmrs.part suffix.",
                        p,
                    );
                });
                ui.add_space(12.0);
            });
        self.settings_dirty = true;
    }

    fn page_about(&mut self, ui: &mut Ui, p: &Palette) {
        ui.set_max_width(760.0);
        card(ui, p, |ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 96.0), Sense::hover());
            let mark = Rect::from_min_size(
                Pos2::new(r.left(), r.top() + 14.0),
                Vec2::new(68.0, 68.0),
            );
            theme::gradient_rect(ui.painter(), mark, Rounding::same(18.0), p.accent, p.accent2);
            theme::paint_icon(
                ui.painter(),
                mark.center(),
                32.0,
                Color32::WHITE,
                Icon::Download,
            );
            theme::text_left(
                ui.painter(),
                ui.ctx(),
                Pos2::new(mark.right() + 18.0, r.top() + 36.0),
                "IDM-RS",
                theme::bold(24.0),
                p.text,
                300.0,
            );
            theme::text_left(
                ui.painter(),
                ui.ctx(),
                Pos2::new(mark.right() + 18.0, r.top() + 62.0),
                "A fast, lightweight download manager written in Rust",
                theme::regular(12.0),
                p.muted,
                420.0,
            );
        });
        ui.add_space(12.0);
        card(ui, p, |ui| {
            ui.label(
                egui::RichText::new("Engine")
                    .font(theme::bold(15.0))
                    .color(p.text),
            );
            ui.add_space(6.0);
            for (k, v) in [
                ("Segmented transfer", "Range requests split each file across 1–32 parallel connections."),
                ("Multi-network lanes", "Bind segments to different adapter IPs or proxies to pool bandwidth."),
                ("Resume anywhere", "Per-segment offsets are persisted; PAUSE/RESUME never restarts a download."),
                ("Retry with backoff", "Flaky sockets rotate to another lane and continue from the last byte."),
                ("Speed limiter", "A lock-free token bucket caps total throughput."),
                ("Integrity", "Optional SHA-256 check after completion."),
            ] {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(k).font(theme::semibold(11.5)).color(p.accent));
                    ui.label(egui::RichText::new(v).font(theme::regular(11.5)).color(p.muted));
                });
            }
            ui.add_space(8.0);
            theme::hint(
                ui,
                "IDM-RS is an independent rewrite inspired by the workflow of classic download managers. It contains no code from Internet Download Manager.",
                p,
            );
        });
    }

    // ------------------------------------------------------------- add dialog
    fn ui_add_dialog(&mut self, ctx: &Context, p: &Palette) {
        if !self.add.open {
            return;
        }
        let t = ctx.animate_bool_with_time(Id::new("addmodal"), self.add.open, 0.15);
        let screen = ctx.screen_rect();
        egui::Area::new(Id::new("backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) =
                    ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(
                    rect,
                    0.0,
                    Color32::from_rgba_unmultiplied(0, 0, 0, (140.0 * t) as u8),
                );
                if resp.clicked() {
                    self.add.open = false;
                }
            });

        let w = 640.0;
        let pos = Pos2::new(
            screen.center().x - w / 2.0,
            screen.center().y - 250.0 + (1.0 - t) * 18.0,
        );
        egui::Window::new("add_dialog")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .fixed_pos(pos)
            .min_width(w)
            .max_width(w)
            .frame(
                Frame::none()
                    .fill(p.card)
                    .rounding(Rounding::same(16.0))
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin {
                        left: 22.0,
                        right: 22.0,
                        top: 18.0,
                        bottom: 18.0,
                    }),
            )
            .show(ctx, |ui| {
                ui.set_width(w - 44.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("New download")
                            .font(theme::bold(18.0))
                            .color(p.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(26.0, 26.0), Sense::hover());
                        if theme::icon_button(ui, r, Icon::Close, true, "Close").clicked() {
                            self.add.open = false;
                        }
                    });
                });
                theme::hint(ui, "Paste one or more links. Batch patterns like file[01-20].zip are expanded.", p);
                ui.add_space(10.0);

                labeled_input(
                    ui,
                    p,
                    "URL",
                    &mut self.add.url,
                    "https://example.com/file.zip",
                    true,
                );
                if let Some(err) = &self.add.error {
                    ui.label(
                        egui::RichText::new(err)
                            .font(theme::regular(11.0))
                            .color(p.danger),
                    );
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(360.0);
                        labeled_input(
                            ui,
                            p,
                            "File name (optional)",
                            &mut self.add.file,
                            "auto from URL",
                            false,
                        );
                    });
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.set_width(200.0);
                        ui.label(
                            egui::RichText::new("Connections")
                                .font(theme::semibold(11.5))
                                .color(p.muted),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.add.conns, 1..=32).show_value(true),
                        );
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(474.0);
                        labeled_input(
                            ui,
                            p,
                            "Save to",
                            &mut self.add.dir,
                            "download folder",
                            false,
                        );
                    });
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(17.0);
                        if theme::secondary_button(ui, "Browse…", 84.0, p).clicked() {
                            let (tx, rx) = std::sync::mpsc::channel();
                            let start = self.add.dir.clone();
                            std::thread::spawn(move || {
                                let r = rfd::FileDialog::new()
                                    .set_directory(&start)
                                    .pick_folder();
                                let _ = tx.send(r.map(|x| x.to_string_lossy().to_string()));
                            });
                            self.add.dir_rx = Some(rx);
                        }
                    });
                });

                ui.add_space(4.0);
                let adv_label = if self.add.advanced {
                    "Hide advanced"
                } else {
                    "Show advanced"
                };
                if theme::secondary_button(ui, adv_label, 130.0, p).clicked() {
                    self.add.advanced = !self.add.advanced;
                }
                if self.add.advanced {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(290.0);
                            labeled_input(ui, p, "Referer", &mut self.add.referer, "optional", false);
                        });
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.set_width(290.0);
                            labeled_input(ui, p, "Cookies", &mut self.add.cookie, "name=value; …", false);
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(290.0);
                            labeled_input(ui, p, "User-Agent", &mut self.add.ua, "optional", false);
                        });
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.set_width(290.0);
                            labeled_input(ui, p, "SHA-256 (optional)", &mut self.add.checksum, "verify after download", false);
                        });
                    });
                }

                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let count = self
                        .add
                        .url
                        .lines()
                        .filter(|l| util::is_http_url(l.trim()))
                        .map(|l| util::expand_batch(l.trim()).len())
                        .sum::<usize>();
                    let txt = if count > 1 {
                        format!("{} links will be added", count)
                    } else {
                        "1 download".to_string()
                    };
                    theme::hint(ui, &txt, p);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::primary_button(ui, "Download", 130.0, p).clicked() {
                            self.submit_add();
                        }
                        if theme::secondary_button(ui, "Cancel", 90.0, p).clicked() {
                            self.add.open = false;
                        }
                    });
                });
                if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.add.open = false;
                }
                if ctx.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.ctrl) {
                    self.submit_add();
                }
            });
    }

    fn ui_clipboard_bar(&mut self, ctx: &Context, p: &Palette) {
        if self.add.open {
            return;
        }
        let Some(url) = self.clip_pending.clone() else {
            return;
        };
        let w = 460.0;
        let screen = ctx.screen_rect();
        let pos = Pos2::new(screen.center().x - w / 2.0, screen.bottom() - 92.0);
        egui::Area::new(Id::new("clipbar"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                let rect = Rect::from_min_size(pos, Vec2::new(w, 52.0));
                theme::soft_shadow(ui.painter(), rect, Rounding::same(12.0), 1.0);
                ui.painter().rect_filled(rect, Rounding::same(12.0), p.card);
                ui.painter()
                    .rect_stroke(rect, Rounding::same(12.0), Stroke::new(1.0, p.border));
                theme::paint_icon(
                    ui.painter(),
                    Pos2::new(rect.left() + 22.0, rect.center().y),
                    16.0,
                    p.accent,
                    Icon::Link,
                );
                theme::text_left(
                    ui.painter(),
                    ui.ctx(),
                    Pos2::new(rect.left() + 38.0, rect.center().y - 8.0),
                    "Link detected in clipboard",
                    theme::regular(10.0),
                    p.muted,
                    260.0,
                );
                theme::text_left(
                    ui.painter(),
                    ui.ctx(),
                    Pos2::new(rect.left() + 38.0, rect.center().y + 8.0),
                    &url,
                    theme::regular(11.5),
                    p.text,
                    300.0,
                );
                let dl = Rect::from_min_size(
                    Pos2::new(rect.right() - 158.0, rect.center().y - 14.0),
                    Vec2::new(86.0, 28.0),
                );
                let r = ui.interact(dl, Id::new("clipdl"), Sense::click());
                ui.painter()
                    .rect_filled(dl, Rounding::same(8.0), p.accent.gamma_multiply(0.16));
                theme::text_center(
                    ui.painter(),
                    ui.ctx(),
                    dl.center(),
                    "Download",
                    theme::semibold(11.0),
                    p.accent,
                    80.0,
                );
                if r.clicked() {
                    self.open_add_for(url.clone());
                    self.clip_pending = None;
                }
                let ig = Rect::from_min_size(
                    Pos2::new(rect.right() - 66.0, rect.center().y - 14.0),
                    Vec2::new(54.0, 28.0),
                );
                let r2 = ui.interact(ig, Id::new("clipig"), Sense::click());
                ui.painter()
                    .rect_filled(ig, Rounding::same(8.0), p.text.gamma_multiply(0.04));
                theme::text_center(
                    ui.painter(),
                    ui.ctx(),
                    ig.center(),
                    "Ignore",
                    theme::regular(10.5),
                    p.muted,
                    50.0,
                );
                if r2.clicked() {
                    self.clip_pending = None;
                }
            });
    }

    fn ui_toasts(&mut self, ctx: &Context, p: &Palette) {
        self.toasts.retain(|t| self.time - t.born < 4.0);
        if self.toasts.is_empty() {
            return;
        }
        let screen = ctx.screen_rect();
        let mut y = screen.bottom() - 100.0;
        for (i, t) in self.toasts.iter().rev().enumerate() {
            let age = (self.time - t.born).clamp(0.0, 0.35);
            let slide = (1.0 - age / 0.35) * 40.0;
            let w = 340.0;
            let rect = Rect::from_min_size(
                Pos2::new(screen.right() - w - 24.0 + slide, y - i as f32 * 54.0),
                Vec2::new(w, 46.0),
            );
            let (col, icon) = match t.kind {
                ToastKind::Ok => (p.success, Icon::Check),
                ToastKind::Err => (p.danger, Icon::Close),
                ToastKind::Warn => (p.warn, Icon::Info),
                ToastKind::Info => (p.accent, Icon::Info),
            };
            egui::Area::new(Id::new(("toast", i)))
                .order(egui::Order::Tooltip)
                .fixed_pos(rect.min)
                .show(ctx, |ui| {
                    theme::soft_shadow(ui.painter(), rect, Rounding::same(10.0), 1.0);
                    ui.painter().rect_filled(rect, Rounding::same(10.0), p.card);
                    ui.painter()
                        .rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0, p.border));
                    ui.painter().rect_filled(
                        Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height())),
                        Rounding::same(2.0),
                        col,
                    );
                    theme::paint_icon(
                        ui.painter(),
                        Pos2::new(rect.left() + 24.0, rect.center().y),
                        14.0,
                        col,
                        icon,
                    );
                    theme::text_left(
                        ui.painter(),
                        ui.ctx(),
                        Pos2::new(rect.left() + 40.0, rect.center().y),
                        &t.text,
                        theme::regular(11.5),
                        p.text,
                        rect.width() - 50.0,
                    );
                });
            let _ = &y;
        }
    }

    fn ui_delete_confirm(&mut self, ctx: &Context, p: &Palette) {
        let Some(id) = self.delete_confirm else {
            return;
        };
        let screen = ctx.screen_rect();
        egui::Area::new(Id::new("delbackdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter()
                    .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 130));
                if resp.clicked() {
                    self.delete_confirm = None;
                }
            });
        let w = 380.0;
        let rect = Rect::from_center_size(screen.center(), Vec2::new(w, 148.0));
        egui::Area::new(Id::new("delbox"))
            .order(egui::Order::Tooltip)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                ui.painter().rect_filled(rect, Rounding::same(14.0), p.card);
                ui.painter()
                    .rect_stroke(rect, Rounding::same(14.0), Stroke::new(1.0, p.border));
                theme::text_left(
                    ui.painter(),
                    ui.ctx(),
                    Pos2::new(rect.left() + 18.0, rect.top() + 26.0),
                    "Remove download?",
                    theme::bold(15.0),
                    p.text,
                    w - 36.0,
                );
                theme::text_left(
                    ui.painter(),
                    ui.ctx(),
                    Pos2::new(rect.left() + 18.0, rect.top() + 50.0),
                    "The partial file can be kept for later or deleted.",
                    theme::regular(11.0),
                    p.muted,
                    w - 36.0,
                );
                let keep = Rect::from_min_size(
                    Pos2::new(rect.left() + 18.0, rect.bottom() - 46.0),
                    Vec2::new(120.0, 30.0),
                );
                let del = Rect::from_min_size(
                    Pos2::new(rect.right() - 138.0, rect.bottom() - 46.0),
                    Vec2::new(120.0, 30.0),
                );
                let r1 = ui.interact(keep, Id::new("delkeep"), Sense::click());
                ui.painter()
                    .rect_filled(keep, Rounding::same(8.0), p.text.gamma_multiply(0.05));
                theme::text_center(
                    ui.painter(),
                    ui.ctx(),
                    keep.center(),
                    "Keep file",
                    theme::semibold(11.0),
                    p.text,
                    110.0,
                );
                let r2 = ui.interact(del, Id::new("deldel"), Sense::click());
                ui.painter()
                    .rect_filled(del, Rounding::same(8.0), p.danger.gamma_multiply(0.18));
                theme::text_center(
                    ui.painter(),
                    ui.ctx(),
                    del.center(),
                    "Delete file",
                    theme::semibold(11.0),
                    p.danger,
                    110.0,
                );
                if r1.clicked() {
                    self.mgr.remove(id, false);
                    self.delete_confirm = None;
                    self.toast("Removed from list", ToastKind::Info);
                }
                if r2.clicked() {
                    self.mgr.remove(id, true);
                    self.delete_confirm = None;
                    self.toast("Download deleted", ToastKind::Warn);
                }
                if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.delete_confirm = None;
                }
            });
    }
}

fn detect_adapters() -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Ok(list) = if_addrs::get_if_addrs() {
        for it in list {
            if let if_addrs::IfAddr::V4(v4) = it.addr {
                if !v4.ip.is_loopback() {
                    out.push((it.name.clone(), v4.ip.to_string()));
                }
            }
        }
    }
    out.sort();
    out.dedup_by(|a, b| a.1 == b.1);
    out
}

fn save_png(path: &std::path::Path, img: &egui::ColorImage) -> std::io::Result<()> {
    let f = std::fs::File::create(path)?;
    let w = std::io::BufWriter::new(f);
    let mut enc = png::Encoder::new(w, img.size[0] as u32, img.size[1] as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc
        .write_header()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))?;
    let mut data = Vec::with_capacity(img.pixels.len() * 4);
    for px in &img.pixels {
        data.extend_from_slice(&[px.r(), px.g(), px.b(), px.a()]);
    }
    writer
        .write_image_data(&data)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))?;
    Ok(())
}

fn make_icon() -> egui::IconData {
    let n = 64usize;
    let mut rgba = vec![0u8; n * n * 4];
    let a = Palette::dark();
    for y in 0..n {
        for x in 0..n {
            let fx = x as f32 / n as f32;
            let fy = y as f32 / n as f32;
            let mut col = lerp_color(a.accent, a.accent2, fx);
            let mut alpha = 255u8;
            let r = 0.18;
            let dx = (fx - 0.5).abs() * 2.0 - (1.0 - r);
            let dy = (fy - 0.5).abs() * 2.0 - (1.0 - r);
            if dx > 0.0 && dy > 0.0 && (dx * dx + dy * dy).sqrt() > r * 2.0 {
                alpha = 0;
            }
            let arrow = (fx > 0.44 && fx < 0.56 && fy > 0.2 && fy < 0.58)
                || (fy > 0.5 && fy < 0.66 && (fx - 0.5).abs() < (fy - 0.5) * 1.1)
                || (fy > 0.68 && fy < 0.76 && fx > 0.32 && fx < 0.68);
            if arrow {
                col = Color32::WHITE;
            }
            let i = (y * n + x) * 4;
            rgba[i] = col.r();
            rgba[i + 1] = col.g();
            rgba[i + 2] = col.b();
            rgba[i + 3] = alpha;
        }
    }
    egui::IconData {
        rgba,
        width: n as u32,
        height: n as u32,
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.1);
        self.time = ctx.input(|i| i.time) as f32;

        self.poll_file_dialog();
        self.poll_clipboard();
        if !self.ext_installed {
            if let Some(tx) = self.ext_drop_tx.take() {
                if crate::drop_target::install(tx.clone()) {
                    self.ext_installed = true;
                } else {
                    self.ext_drop_tx = Some(tx);
                }
            }
        }
        self.poll_dropped(ctx);
        self.detect_completions();
        self.update_smooth(dt);

        // Autostart mode: the registry Run key launches us with --minimized, so the
        // window starts out minimized instead of stealing focus.
        if self.start_minimized && !self.min_done {
            self.min_done = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }

        if self.demo {
            for id in &self.demo_ids {
                if let Some(d) = self.mgr.get(*id) {
                    if d.status() == Status::Downloading {
                        let total = d.total();
                        let done = d.done();
                        if done + 200_000 < total {
                            d.done.store(done + (1_600_000.0 * dt) as u64, std::sync::atomic::Ordering::Relaxed);
                        } else {
                            d.done.store(total, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                }
            }
        }

        let target = if self.settings.dark { 0.0 } else { 1.0 };
        self.theme_t += (target - self.theme_t) * (1.0 - (-dt * 12.0).exp());
        if (self.theme_t - self.applied_theme).abs() > 0.002 {
            theme::apply_visuals(ctx, &Palette::at(self.theme_t));
            self.applied_theme = self.theme_t;
        }
        let p = Palette::at(self.theme_t);
        theme::set_palette_temp(ctx, p);

        self.ui_sidebar(ctx, &p);
        self.ui_top(ctx, &p);
        self.ui_status(ctx, &p);
        self.ui_central(ctx, &p);
        self.ui_add_dialog(ctx, &p);
        self.ui_drop_dialog(ctx, &p);
        self.ui_drop_overlay(ctx, &p);
        self.ui_clipboard_bar(ctx, &p);
        self.ui_toasts(ctx, &p);
        self.ui_delete_confirm(ctx, &p);

        self.apply_pending_settings();

        if let Some(until) = self.smoke_until {
            if Instant::now() >= until && self.shot.is_none() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        self.handle_shot(ctx);

        let busy = self
            .mgr
            .snapshot()
            .iter()
            .any(|t| t.status().active() || t.status() == Status::Queued);
        let animated = busy
            || self.add.open
            || self.drop.open
            || self.drop.hover
            || !self.toasts.is_empty()
            || self.clip_pending.is_some();
        ctx.request_repaint_after(Duration::from_millis(if animated { 16 } else { 220 }));
    }
}

pub fn run(args: Vec<String>) {
    let mut shot: Option<PathBuf> = None;
    let mut smoke: Option<u64> = None;
    let mut demo = false;
    let mut dialog = false;
    let mut page: Option<String> = None;
    let mut adds: Vec<String> = Vec::new();
    let mut add_files: Vec<String> = Vec::new();
    let mut start_minimized = false;
    let mut drop_files: Vec<String> = Vec::new();
    let mut yt_cmd: Option<(String, String)> = None;
    let mut yt_dir = String::new();
    let mut yt_quality = String::new();
    let mut yt_proxy = String::new();
    let mut yt_cookies = String::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--yt-check" | "--yt-get" => {
                let mode = if args[i] == "--yt-check" { "check" } else { "get" };
                i += 1;
                let u = args.get(i).cloned().unwrap_or_default();
                yt_cmd = Some((mode.to_string(), u));
            }
            "--yt-dir" => {
                i += 1;
                yt_dir = args.get(i).cloned().unwrap_or_default();
            }
            "--yt-quality" => {
                i += 1;
                yt_quality = args.get(i).cloned().unwrap_or_default();
            }
            "--yt-proxy" => {
                i += 1;
                yt_proxy = args.get(i).cloned().unwrap_or_default();
            }
            "--yt-cookies" => {
                i += 1;
                yt_cookies = args.get(i).cloned().unwrap_or_default();
            }
            "--shot" => {
                i += 1;
                shot = args.get(i).map(PathBuf::from);
            }
            "--smoke" => {
                i += 1;
                smoke = args.get(i).and_then(|s| s.parse().ok());
            }
            "--demo" => demo = true,
            "--minimized" | "--min" => start_minimized = true,
            "--dialog" => dialog = true,
            "--page" => {
                i += 1;
                page = args.get(i).cloned();
            }
            "--add" | "--url" => {
                i += 1;
                if let Some(u) = args.get(i) {
                    adds.push(u.clone());
                }
            }
            "--add-file" => {
                i += 1;
                if let Some(f) = args.get(i) {
                    add_files.push(f.clone());
                }
            }
            "--drop-file" | "--drop" => {
                i += 1;
                if let Some(f) = args.get(i) {
                    drop_files.push(f.clone());
                }
            }
            _ => {}
        }
        i += 1;
    }

    if let Some((mode, url)) = yt_cmd {
        std::process::exit(youtube::cli_run(
            &mode,
            &url,
            &yt_dir,
            &yt_quality,
            &yt_proxy,
            &yt_cookies,
        ));
    }

    let mut payloads: Vec<native::AddPayload> = Vec::new();
    for u in adds {
        payloads.push(native::AddPayload {
            url: u,
            ..Default::default()
        });
    }
    for f in add_files {
        payloads.extend(native::read_add_file(&f));
    }
    for a in &args {
        if a.starts_with("idmrs://") {
            if let Some(p) = native::payload_from_protocol(a) {
                payloads.push(p);
            }
        }
    }

    let listener = if demo {
        None
    } else {
        std::net::TcpListener::bind(("127.0.0.1", native::PORT)).ok()
    };
    if listener.is_none() && !demo && native::forward(&payloads) {
        return;
    }

    let mgr = if demo {
        let mut s = Settings::default();
        s.auto_start = false;
        s.clipboard_watch = false;
        let dir = std::env::temp_dir().join("idm-rs-demo-appdata");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("idm-rs-demo"));
        let _ = std::fs::create_dir_all(&dir);
        Manager::new_with(Some(s), Some(dir))
    } else {
        Manager::new()
    };

    if let Some(l) = listener {
        native::spawn_listener(mgr.clone(), l);
    }
    if !payloads.is_empty() {
        native::apply_payloads(&mgr, &payloads);
    }

    let icon = std::sync::Arc::new(make_icon());
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1220.0, 800.0])
            .with_min_inner_size([980.0, 640.0])
            .with_title("IDM-RS — Download Manager")
            .with_icon(icon)
            .with_drag_and_drop(true),
        ..Default::default()
    };
    let (drop_tx, drop_rx) = std::sync::mpsc::channel();
    let res = eframe::run_native(
        "IDM-RS",
        opts,
        Box::new(move |cc| {
            Ok(Box::new(App::new(
                cc,
                mgr,
                shot,
                smoke,
                demo,
                page,
                dialog,
                start_minimized,
                drop_files,
                (drop_tx, drop_rx),
            )))
        }),
    );
    if let Err(e) = res {
        let _ = std::fs::write("crash.log", format!("{:?}", e));
    }
}
