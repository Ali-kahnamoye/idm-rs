use egui::{
    epaint::Mesh, Align2, Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Id,
    Painter, Pos2, Rect, Response, Rounding, Sense, Stroke, Ui, Vec2,
};
use egui::text::{LayoutJob, TextWrapping};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent2: Color32,
    pub success: Color32,
    pub warn: Color32,
    pub danger: Color32,
    pub track: Color32,
    pub input: Color32,
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        f(a.r(), b.r()),
        f(a.g(), b.g()),
        f(a.b(), b.b()),
        f(a.a(), b.a()),
    )
}

impl Palette {
    pub fn dark() -> Palette {
        Palette {
            bg: Color32::from_rgb(10, 12, 17),
            sidebar: Color32::from_rgb(13, 16, 23),
            card: Color32::from_rgb(19, 23, 34),
            card_hover: Color32::from_rgb(24, 31, 46),
            border: Color32::from_rgb(35, 43, 58),
            text: Color32::from_rgb(232, 237, 247),
            muted: Color32::from_rgb(138, 148, 168),
            accent: Color32::from_rgb(79, 140, 255),
            accent2: Color32::from_rgb(139, 92, 246),
            success: Color32::from_rgb(52, 211, 153),
            warn: Color32::from_rgb(251, 191, 36),
            danger: Color32::from_rgb(248, 113, 113),
            track: Color32::from_rgb(27, 34, 48),
            input: Color32::from_rgb(15, 20, 30),
        }
    }
    pub fn light() -> Palette {
        Palette {
            bg: Color32::from_rgb(244, 246, 251),
            sidebar: Color32::from_rgb(255, 255, 255),
            card: Color32::from_rgb(255, 255, 255),
            card_hover: Color32::from_rgb(247, 249, 254),
            border: Color32::from_rgb(226, 232, 242),
            text: Color32::from_rgb(15, 23, 42),
            muted: Color32::from_rgb(107, 114, 128),
            accent: Color32::from_rgb(37, 99, 235),
            accent2: Color32::from_rgb(124, 58, 237),
            success: Color32::from_rgb(5, 150, 105),
            warn: Color32::from_rgb(217, 119, 6),
            danger: Color32::from_rgb(220, 38, 38),
            track: Color32::from_rgb(232, 238, 248),
            input: Color32::from_rgb(241, 245, 252),
        }
    }
    pub fn at(t: f32) -> Palette {
        let a = Palette::dark();
        let b = Palette::light();
        Palette {
            bg: lerp_color(a.bg, b.bg, t),
            sidebar: lerp_color(a.sidebar, b.sidebar, t),
            card: lerp_color(a.card, b.card, t),
            card_hover: lerp_color(a.card_hover, b.card_hover, t),
            border: lerp_color(a.border, b.border, t),
            text: lerp_color(a.text, b.text, t),
            muted: lerp_color(a.muted, b.muted, t),
            accent: lerp_color(a.accent, b.accent, t),
            accent2: lerp_color(a.accent2, b.accent2, t),
            success: lerp_color(a.success, b.success, t),
            warn: lerp_color(a.warn, b.warn, t),
            danger: lerp_color(a.danger, b.danger, t),
            track: lerp_color(a.track, b.track, t),
            input: lerp_color(a.input, b.input, t),
        }
    }
}

pub fn semibold_family() -> FontFamily {
    FontFamily::Name("semibold".into())
}
pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, semibold_family())
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, bold_family())
}
pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

fn load_font(fonts: &mut FontDefinitions, file: &str, key: &str) -> bool {
    let dir = std::path::Path::new("C:/Windows/Fonts");
    if let Ok(bytes) = std::fs::read(dir.join(file)) {
        fonts
            .font_data
            .insert(key.to_owned(), FontData::from_owned(bytes).into());
        true
    } else {
        false
    }
}

pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let has_reg = load_font(&mut fonts, "segoeui.ttf", "segoe");
    let has_sb = load_font(&mut fonts, "seguisb.ttf", "segoe-sb");
    let has_b = load_font(&mut fonts, "segoeuib.ttf", "segoe-b");
    let has_mono = load_font(&mut fonts, "consola.ttf", "consolas");

    let prop = fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .expect("proportional family");
    if has_reg {
        prop.insert(0, "segoe".into());
    }
    let mono_fam = fonts
        .families
        .get_mut(&FontFamily::Monospace)
        .expect("monospace family");
    if has_mono {
        mono_fam.insert(0, "consolas".into());
    }
    let mut sb_list: Vec<String> = Vec::new();
    if has_sb {
        sb_list.push("segoe-sb".into());
    }
    if has_reg {
        sb_list.push("segoe".into());
    }
    sb_list.push("Ubuntu-Light".into());
    fonts
        .families
        .insert(FontFamily::Name("semibold".into()), sb_list);

    let mut b_list: Vec<String> = Vec::new();
    if has_b {
        b_list.push("segoe-b".into());
    }
    if has_reg {
        b_list.push("segoe".into());
    }
    b_list.push("Ubuntu-Light".into());
    fonts.families.insert(FontFamily::Name("bold".into()), b_list);

    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (egui::TextStyle::Heading, semibold(22.0)),
        (egui::TextStyle::Body, regular(14.0)),
        (egui::TextStyle::Button, semibold(14.0)),
        (egui::TextStyle::Small, regular(12.0)),
        (egui::TextStyle::Monospace, mono(13.0)),
    ]
    .into();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 8.0);
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.scroll.floating = true;
    style.animation_time = 0.18;
    ctx.set_style(style);
}

pub fn apply_visuals(ctx: &Context, p: &Palette) {
    let mut v = if p.bg.r() as u32 + p.bg.g() as u32 + p.bg.b() as u32 > 380 {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.extreme_bg_color = p.input;
    v.faint_bg_color = p.card;
    v.override_text_color = Some(p.text);
    v.hyperlink_color = p.accent;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_rounding = Rounding::same(16.0);
    v.menu_rounding = Rounding::same(10.0);
    v.widgets.noninteractive.bg_fill = p.card;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    v.widgets.inactive.bg_fill = p.input;
    v.widgets.inactive.weak_bg_fill = p.input;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text);
    v.widgets.hovered.bg_fill = p.card_hover;
    v.widgets.hovered.weak_bg_fill = p.card_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent.gamma_multiply(0.6));
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text);
    v.widgets.active.bg_fill = p.accent.gamma_multiply(0.35);
    v.widgets.active.weak_bg_fill = p.accent.gamma_multiply(0.35);
    v.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0, p.text);
    v.selection.bg_fill = p.accent.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    ctx.set_visuals(v);
}

/// Horizontal gradient inside a rounded rect (solid caps, mesh center).
/// Smooth radial glow rendered as a single triangle fan (no banding).
pub fn radial_glow(painter: &Painter, center: Pos2, radius: f32, color: Color32, strength: f32) {
    let mut mesh = egui::Mesh::default();
    let inner = Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (strength.clamp(0.0, 1.0) * 255.0) as u8,
    );
    let outer = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0);
    mesh.colored_vertex(center, inner);
    let n = 40usize;
    for i in 0..n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(center + Vec2::new(a.cos(), a.sin()) * radius, outer);
    }
    for i in 0..n {
        let i1 = 1 + i as u32;
        let i2 = 1 + ((i + 1) % n) as u32;
        mesh.add_triangle(0, i1, i2);
    }
    painter.add(egui::Shape::mesh(mesh));
}

pub fn gradient_rect(
    painter: &Painter,
    rect: Rect,
    rounding: Rounding,
    c1: Color32,
    c2: Color32,
) {
    if rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let r = rounding.nw.min(rect.width() / 2.0).max(0.0);
    painter.rect_filled(rect, rounding, c1);
    if rect.width() > r * 2.0 + 2.0 {
        let inner = Rect::from_min_max(
            Pos2::new(rect.left() + r, rect.top()),
            Pos2::new(rect.right() - r, rect.bottom()),
        );
        let mut mesh = Mesh::default();
        mesh.colored_vertex(inner.left_top(), c1);
        mesh.colored_vertex(inner.right_top(), c2);
        mesh.colored_vertex(inner.right_bottom(), c2);
        mesh.colored_vertex(inner.left_bottom(), c1);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(egui::Shape::mesh(mesh));
    }
    if r > 0.5 {
        let right = Rect::from_min_max(
            Pos2::new(rect.right() - r, rect.top()),
            Pos2::new(rect.right(), rect.bottom()),
        );
        painter.rect_filled(
            right,
            Rounding {
                nw: 0.0,
                sw: 0.0,
                ne: rounding.ne,
                se: rounding.se,
            },
            c2,
        );
    }
}

pub fn soft_shadow(painter: &Painter, rect: Rect, rounding: Rounding, strength: f32) {
    let a = (26.0 * strength).clamp(0.0, 40.0) as u8;
    if a == 0 {
        return;
    }
    let col = Color32::from_rgba_unmultiplied(0, 0, 0, a);
    painter.rect_filled(rect.expand(1.0), rounding, col);
    painter.rect_filled(rect.expand(3.0), rounding, Color32::from_rgba_unmultiplied(0, 0, 0, a / 2));
}

pub fn text_left(
    painter: &Painter,
    ctx: &Context,
    pos: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping {
        max_width: max_w.max(8.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let g = ctx.fonts(|f| f.layout_job(job));
    painter.galley(Pos2::new(pos.x, pos.y - g.size().y / 2.0), g, color);
}

pub fn text_right(
    painter: &Painter,
    ctx: &Context,
    pos: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping {
        max_width: max_w.max(8.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let g = ctx.fonts(|f| f.layout_job(job));
    let w = g.size().x;
    painter.galley(Pos2::new(pos.x - w, pos.y - g.size().y / 2.0), g, color);
}

pub fn text_center(
    painter: &Painter,
    ctx: &Context,
    pos: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping {
        max_width: max_w.max(8.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let g = ctx.fonts(|f| f.layout_job(job));
    let w = g.size().x;
    painter.galley(
        Pos2::new(pos.x - w / 2.0, pos.y - g.size().y / 2.0),
        g,
        color,
    );
}

pub fn measure(ctx: &Context, text: &str, font: FontId) -> f32 {
    let job = LayoutJob::simple_singleline(text.to_owned(), font, Color32::WHITE);
    ctx.fonts(|f| f.layout_job(job)).size().x
}

pub fn sparkline(painter: &Painter, rect: Rect, values: &[f32], color: Color32) {
    if values.len() < 2 || rect.width() < 4.0 {
        return;
    }
    let max = values.iter().cloned().fold(1.0f32, f32::max);
    let n = values.len();
    let pts: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            Pos2::new(
                rect.left() + rect.width() * (i as f32 / (n - 1) as f32),
                rect.bottom() - rect.height() * (v / max).clamp(0.0, 1.0),
            )
        })
        .collect();
    let mut mesh = Mesh::default();
    for (i, p) in pts.iter().enumerate() {
        mesh.colored_vertex(*p, color.gamma_multiply(0.30));
        mesh.colored_vertex(Pos2::new(p.x, rect.bottom()), color.gamma_multiply(0.02));
        if i + 1 < n {
            let b = (i * 2) as u32;
            mesh.add_triangle(b, b + 1, b + 2);
            mesh.add_triangle(b + 1, b + 3, b + 2);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.add(egui::Shape::line(pts, Stroke::new(1.5, color)));
}

pub fn progress_bar(
    painter: &Painter,
    ctx: &Context,
    rect: Rect,
    frac: f32,
    p: &Palette,
    time: f32,
    active: bool,
) {
    let rounding = Rounding::same(rect.height() / 2.0);
    painter.rect_filled(rect, rounding, p.track);
    let frac = frac.clamp(0.0, 1.0);
    if frac > 0.001 {
        let fill = Rect::from_min_max(
            rect.min,
            Pos2::new(rect.left() + rect.width() * frac, rect.bottom()),
        );
        gradient_rect(painter, fill, rounding, p.accent, p.accent2);
        if active {
            let clipped = painter.with_clip_rect(fill.intersect(rect));
            let band_w = (rect.width() * 0.12).max(24.0);
            let travel = rect.width() + band_w * 2.0;
            let x = rect.left() - band_w + (time * 140.0) % travel;
            let band = Rect::from_min_size(
                Pos2::new(x, rect.top()),
                Vec2::new(band_w, rect.height()),
            );
            clipped.rect_filled(
                band,
                rounding,
                Color32::from_rgba_unmultiplied(255, 255, 255, 38),
            );
            let _ = ctx;
        }
    }
}

pub fn indeterminate_bar(painter: &Painter, rect: Rect, p: &Palette, time: f32) {
    let rounding = Rounding::same(rect.height() / 2.0);
    painter.rect_filled(rect, rounding, p.track);
    let w = rect.width() * 0.32;
    let travel = rect.width() + w;
    let t = (time * 0.55) % 1.0;
    let x = rect.left() - w + travel * t;
    let bar = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(w, rect.height()));
    let clipped = painter.with_clip_rect(rect);
    gradient_rect(&clipped, bar, rounding, p.accent, p.accent2);
}

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Download,
    Pause,
    Play,
    Close,
    Folder,
    Gear,
    Clock,
    Check,
    Search,
    Plus,
    Chevron,
    Link,
    Trash,
    Refresh,
    Sun,
    Moon,
    Copy,
    Bolt,
    Wifi,
    Minus,
    Up,
    Info,
}

pub fn paint_icon(painter: &Painter, center: Pos2, size: f32, color: Color32, icon: Icon) {
    let s = size / 2.0;
    let w = (size / 11.0).clamp(1.4, 2.2);
    let st = Stroke::new(w, color);
    let p = |x: f32, y: f32| Pos2::new(center.x + x * s, center.y + y * s);
    let line = |a: Pos2, b: Pos2| painter.line_segment([a, b], st);
    match icon {
        Icon::Download => {
            line(p(0.0, -0.75), p(0.0, 0.2));
            line(p(0.0, 0.25), p(-0.32, -0.05));
            line(p(0.0, 0.25), p(0.32, -0.05));
            line(p(-0.55, 0.62), p(0.55, 0.62));
        }
        Icon::Pause => {
            painter.rect_filled(
                Rect::from_center_size(p(-0.26, 0.0), Vec2::new(size * 0.16, size * 0.8)),
                2.0,
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(p(0.26, 0.0), Vec2::new(size * 0.16, size * 0.8)),
                2.0,
                color,
            );
        }
        Icon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![p(-0.28, -0.48), p(0.5, 0.0), p(-0.28, 0.48)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Close => {
            line(p(-0.42, -0.42), p(0.42, 0.42));
            line(p(0.42, -0.42), p(-0.42, 0.42));
        }
        Icon::Folder => {
            line(p(-0.6, 0.45), p(-0.6, -0.4));
            line(p(-0.6, -0.4), p(-0.12, -0.4));
            line(p(-0.12, -0.4), p(0.02, -0.22));
            line(p(0.02, -0.22), p(0.6, -0.22));
            line(p(0.6, -0.22), p(0.6, 0.45));
            line(p(0.6, 0.45), p(-0.6, 0.45));
        }
        Icon::Gear => {
            painter.circle_stroke(center, s * 0.26, st);
            for i in 0..6 {
                let a = i as f32 * std::f32::consts::TAU / 6.0;
                line(
                    Pos2::new(center.x + a.cos() * s * 0.48, center.y + a.sin() * s * 0.48),
                    Pos2::new(center.x + a.cos() * s * 0.7, center.y + a.sin() * s * 0.7),
                );
            }
        }
        Icon::Clock => {
            painter.circle_stroke(center, s * 0.62, st);
            line(center, p(0.0, -0.36));
            line(center, p(0.24, 0.08));
        }
        Icon::Check => {
            line(p(-0.5, 0.02), p(-0.12, 0.4));
            line(p(-0.12, 0.4), p(0.52, -0.38));
        }
        Icon::Search => {
            painter.circle_stroke(p(-0.15, -0.15), s * 0.4, st);
            line(p(0.18, 0.18), p(0.58, 0.58));
        }
        Icon::Plus => {
            line(p(-0.5, 0.0), p(0.5, 0.0));
            line(p(0.0, -0.5), p(0.0, 0.5));
        }
        Icon::Chevron => {
            line(p(-0.42, -0.2), p(0.0, 0.22));
            line(p(0.0, 0.22), p(0.42, -0.2));
        }
        Icon::Up => {
            line(p(-0.42, 0.2), p(0.0, -0.22));
            line(p(0.0, -0.22), p(0.42, 0.2));
        }
        Icon::Link => {
            line(p(-0.55, 0.3), p(-0.15, 0.3));
            line(p(-0.15, 0.3), p(-0.02, 0.02));
            line(p(-0.02, 0.02), p(0.14, 0.02));
            line(p(0.14, 0.02), p(0.2, -0.28));
            line(p(0.2, -0.28), p(0.55, -0.28));
        }
        Icon::Trash => {
            line(p(-0.5, -0.35), p(0.5, -0.35));
            line(p(-0.15, -0.5), p(0.15, -0.5));
            line(p(-0.38, -0.35), p(-0.3, 0.5));
            line(p(0.38, -0.35), p(0.3, 0.5));
            line(p(-0.3, 0.5), p(0.3, 0.5));
            line(p(-0.15, -0.15), p(-0.12, 0.3));
            line(p(0.15, -0.15), p(0.12, 0.3));
        }
        Icon::Refresh => {
            let r = s * 0.52;
            let pts: Vec<Pos2> = (0..24)
                .map(|i| {
                    let a = 0.6 + i as f32 / 23.0 * 4.9;
                    Pos2::new(center.x + a.cos() * r, center.y + a.sin() * r)
                })
                .collect();
            painter.add(egui::Shape::line(pts, st));
            let a = 0.6f32;
            let tip = Pos2::new(center.x + a.cos() * r, center.y + a.sin() * r);
            line(tip, Pos2::new(tip.x + s * 0.3, tip.y - s * 0.12));
            line(tip, Pos2::new(tip.x - s * 0.02, tip.y + s * 0.3));
        }
        Icon::Sun => {
            painter.circle_stroke(center, s * 0.3, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                line(
                    Pos2::new(center.x + a.cos() * s * 0.48, center.y + a.sin() * s * 0.48),
                    Pos2::new(center.x + a.cos() * s * 0.68, center.y + a.sin() * s * 0.68),
                );
            }
        }
        Icon::Moon => {
            let pts: Vec<Pos2> = (0..30)
                .map(|i| {
                    let a = 0.7 + i as f32 / 29.0 * 4.8;
                    Pos2::new(center.x + a.cos() * s * 0.62, center.y + a.sin() * s * 0.62)
                })
                .collect();
            painter.add(egui::Shape::line(pts, st));
            let pts2: Vec<Pos2> = (0..20)
                .map(|i| {
                    let a = 4.9 - i as f32 / 19.0 * 4.0;
                    Pos2::new(
                        center.x + s * 0.26 + a.cos() * s * 0.5,
                        center.y + a.sin() * s * 0.5,
                    )
                })
                .collect();
            painter.add(egui::Shape::line(pts2, st));
        }
        Icon::Copy => {
            painter.rect_stroke(
                Rect::from_center_size(p(0.12, 0.12), Vec2::new(size * 0.62, size * 0.62)),
                3.0,
                st,
            );
            line(p(-0.45, -0.2), p(-0.45, -0.45));
            line(p(-0.45, -0.45), p(-0.2, -0.45));
        }
        Icon::Bolt => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    p(-0.1, -0.65),
                    p(0.45, -0.05),
                    p(0.08, -0.05),
                    p(0.22, 0.62),
                    p(-0.42, 0.0),
                    p(-0.05, 0.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Wifi => {
            for (i, r) in [0.24f32, 0.46, 0.68].iter().enumerate() {
                let pts: Vec<Pos2> = (0..16)
                    .map(|k| {
                        let a = 3.6 + k as f32 / 15.0 * 2.2;
                        Pos2::new(
                            center.x + a.cos() * s * r,
                            center.y + s * 0.32 + a.sin() * s * r,
                        )
                    })
                    .collect();
                painter.add(egui::Shape::line(pts, Stroke::new(w * (0.8 + 0.1 * i as f32), color)));
            }
            painter.circle_filled(Pos2::new(center.x, center.y + s * 0.32), w * 1.3, color);
        }
        Icon::Minus => {
            line(p(-0.5, 0.0), p(0.5, 0.0));
        }
        Icon::Info => {
            painter.circle_stroke(center, s * 0.62, st);
            painter.circle_filled(Pos2::new(center.x, center.y - s * 0.3), w * 0.8, color);
            line(p(0.0, -0.02), p(0.0, 0.4));
        }
    }
}

pub fn icon_button(
    ui: &mut Ui,
    rect: Rect,
    icon: Icon,
    enabled: bool,
    tip: &str,
) -> Response {
    let id = Id::new(("icon", rect.left().to_bits(), rect.top().to_bits(), tip));
    let resp = ui.interact(rect, id, Sense::click());
    let p = ui
        .data(|d| d.get_temp::<Palette>(Id::new("palette")))
        .unwrap_or_else(Palette::dark);
    let hov = ui
        .ctx()
        .animate_bool_with_time(id.with("h"), resp.hovered() && enabled, 0.12);
    if hov > 0.01 {
        ui.painter().circle_filled(
            rect.center(),
            rect.width() * 0.52,
            p.accent.gamma_multiply(0.16 * hov),
        );
    }
    let col = if !enabled {
        p.muted.gamma_multiply(0.5)
    } else {
        lerp_color(p.muted, p.text, hov)
    };
    paint_icon(ui.painter(), rect.center(), rect.width() * 0.56, col, icon);
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

pub fn toggle(ui: &mut Ui, on: &mut bool, id_src: &str, p: &Palette) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(40.0, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    let t = ui
        .ctx()
        .animate_bool_with_time(Id::new(("toggle", id_src)), *on, 0.18);
    let bg = lerp_color(p.track, p.accent, t);
    ui.painter().rect_filled(rect, Rounding::same(11.0), bg);
    let r = 8.0;
    let x = rect.left() + r + 1.0 + t * (rect.width() - 2.0 * r - 2.0);
    ui.painter()
        .circle_filled(Pos2::new(x, rect.center().y), r, Color32::WHITE);
    resp
}

pub fn primary_button(ui: &mut Ui, text: &str, width: f32, p: &Palette) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::click());
    let hov = ui
        .ctx()
        .animate_bool_with_time(ui.id().with(("pbtn", text)), resp.hovered(), 0.14);
    let press = if resp.is_pointer_button_down_on() { 0.985 } else { 1.0 };
    let r = rect.shrink((1.0 - press) * 3.0);
    let glow = Color32::from_rgba_unmultiplied(
        p.accent.r(),
        p.accent.g(),
        p.accent.b(),
        (46.0 * hov) as u8,
    );
    ui.painter().rect_filled(r.expand(3.0), Rounding::same(11.0), glow);
    gradient_rect(
        ui.painter(),
        r,
        Rounding::same(10.0),
        lerp_color(p.accent, p.accent2, 0.1),
        p.accent2,
    );
    let lum = p.accent.r() as u32 + p.accent.g() as u32 + p.accent.b() as u32;
    let fg = if lum > 380 {
        Color32::WHITE
    } else {
        Color32::WHITE
    };
    text_center(
        ui.painter(),
        ui.ctx(),
        r.center(),
        text,
        semibold(14.0),
        fg,
        r.width() - 12.0,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            r.expand(3.5),
            Rounding::same(13.0),
            Stroke::new(2.0, p.accent.gamma_multiply(0.85)),
        );
    }
    resp
}

pub fn secondary_button(ui: &mut Ui, text: &str, width: f32, p: &Palette) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::click());
    let hov = ui
        .ctx()
        .animate_bool_with_time(ui.id().with(("sbtn", text)), resp.hovered(), 0.14);
    let press = if resp.is_pointer_button_down_on() { 0.985 } else { 1.0 };
    let r = rect.shrink((1.0 - press) * 2.2);
    let bg = lerp_color(p.card, p.card_hover, hov);
    let border = lerp_color(p.border, p.accent.gamma_multiply(0.5), hov);
    ui.painter()
        .rect_filled(r, Rounding::same(10.0), bg);
    ui.painter()
        .rect_stroke(r, Rounding::same(10.0), Stroke::new(1.0, border));
    text_center(
        ui.painter(),
        ui.ctx(),
        rect.center(),
        text,
        semibold(13.5),
        lerp_color(p.muted, p.text, hov),
        rect.width() - 10.0,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn line(ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    let p = ui
        .data(|d| d.get_temp::<Palette>(Id::new("palette")))
        .unwrap_or_else(Palette::dark);
    ui.painter().rect_filled(rect, 0.0, p.border);
}

pub fn section_title(ui: &mut Ui, text: &str, p: &Palette) {
    ui.label(egui::RichText::new(text).font(semibold(15.0)).color(p.text));
}

pub fn hint(ui: &mut Ui, text: &str, p: &Palette) {
    ui.label(egui::RichText::new(text).font(regular(12.0)).color(p.muted));
}

pub fn set_palette_temp(ctx: &Context, p: Palette) {
    ctx.data_mut(|d| d.insert_temp(Id::new("palette"), p));
}

pub fn chip(ui: &mut Ui, text: &str, p: &Palette) {
    let font = regular(11.0);
    let w = measure(ui.ctx(), text, font.clone()) + 16.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(6.0), p.accent.gamma_multiply(0.12));
    text_center(
        ui.painter(),
        ui.ctx(),
        rect.center(),
        text,
        font,
        p.accent,
        w,
    );
}

pub fn badge(painter: &Painter, ctx: &Context, rect: Rect, text: &str, color: Color32) {
    painter.rect_filled(rect, Rounding::same(7.0), color.gamma_multiply(0.16));
    text_center(
        painter,
        ctx,
        rect.center(),
        text,
        semibold(11.0),
        color,
        rect.width() - 6.0,
    );
}

pub fn page_title(painter: &Painter, ctx: &Context, rect: Rect, title: &str, sub: &str, p: &Palette) {
    text_left(
        painter,
        ctx,
        Pos2::new(rect.left(), rect.top() + 26.0),
        title,
        semibold(21.0),
        p.text,
        rect.width(),
    );
    if !sub.is_empty() {
        text_left(
            painter,
            ctx,
            Pos2::new(rect.left(), rect.top() + 48.0),
            sub,
            regular(12.0),
            p.muted,
            rect.width(),
        );
    }
}

pub fn untitled(painter: &Painter, ctx: &Context, rect: Rect, text: &str, p: &Palette) {
    let _ = ctx;
    let _ = rect;
    let _ = text;
    let _ = p;
}

pub fn justify_icon(painter: &Painter, ctx: &Context, rect: Rect, icon: Icon, text: &str, p: &Palette) {
    let icon_c = Pos2::new(rect.left() + 10.0, rect.center().y);
    paint_icon(painter, icon_c, 16.0, p.muted, icon);
    text_left(
        painter,
        ctx,
        Pos2::new(rect.left() + 26.0, rect.center().y),
        text,
        regular(13.0),
        p.muted,
        rect.width() - 30.0,
    );
}

pub type Align = Align2;
