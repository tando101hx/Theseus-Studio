//! VIctory Bogdy V2.3: free-positioned panels (rounded cards, gradients,
//! neon glows, proportional system type), for the F10 settings menu and the
//! F9 performance panel. A [`Scene`] is laid out in logical units (pixels at
//! 1080p / 100%) and rasterized on the processor at the scale the output asks
//! for; the result is copied over the frame like any other panel.

use super::{Picture, font};

pub type Rgb = [u8; 3];

/// A rectangle in logical units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Paint {
    Solid(Rgb),
    /// Top to bottom.
    Vertical(Rgb, Rgb),
    /// Left to right.
    Horizontal(Rgb, Rgb),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    Semibold,
    Bold,
    /// Display type (the wordmark, the frame rate).
    Display,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// One piece of a [`Item::Flow`], laid left to right by its measured width.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Text { text: String, size: f32, weight: Weight, colour: Rgb, spacing: f32 },
    /// A pill around a short text: tinted ground, a border, the text.
    Chip { text: String, size: f32, colour: Rgb },
    Gap(f32),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Rect { area: Area, radius: f32, paint: Paint, alpha: f32 },
    Border { area: Area, radius: f32, width: f32, colour: Rgb, alpha: f32 },
    /// Light spilling `spread` units out of a rounded rectangle.
    Glow { area: Area, radius: f32, spread: f32, colour: Rgb, alpha: f32 },
    /// A line of text whose anchor is `(x, y)`: `y` is the line's middle and
    /// `x` its start, middle or end by `align`. Cut with "..." past `max`
    /// (0: never).
    Text { x: f32, y: f32, text: String, size: f32, weight: Weight, colour: Rgb, align: Align, max: f32 },
    /// Text wrapped to `width`, at most `lines` lines, `pitch` apart; `y` is
    /// the first line's middle.
    Paragraph { x: f32, y: f32, width: f32, pitch: f32, lines: usize, text: String, size: f32, colour: Rgb },
    /// Parts in a row, centred on `y`; `align` says what `x` is.
    Flow { x: f32, y: f32, align: Align, gap: f32, parts: Vec<Part> },
}

/// A panel of items, `width` x `height` logical units, opaque.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub width: f32,
    pub height: f32,
    pub items: Vec<Item>,
}

impl Scene {
    pub fn new(width: f32, height: f32) -> Scene {
        Scene { width, height, items: Vec::new() }
    }

    pub fn rect(&mut self, area: Area, radius: f32, paint: Paint) {
        self.items.push(Item::Rect { area, radius, paint, alpha: 1.0 });
    }

    pub fn tint(&mut self, area: Area, radius: f32, colour: Rgb, alpha: f32) {
        self.items.push(Item::Rect { area, radius, paint: Paint::Solid(colour), alpha });
    }

    pub fn border(&mut self, area: Area, radius: f32, colour: Rgb, alpha: f32) {
        self.items.push(Item::Border { area, radius, width: 1.0, colour, alpha });
    }

    pub fn glow(&mut self, area: Area, radius: f32, spread: f32, colour: Rgb, alpha: f32) {
        self.items.push(Item::Glow { area, radius, spread, colour, alpha });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, x: f32, y: f32, text: impl Into<String>, size: f32, weight: Weight, colour: Rgb, align: Align) {
        self.items.push(Item::Text { x, y, text: text.into(), size, weight, colour, align, max: 0.0 });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text_max(&mut self, x: f32, y: f32, text: impl Into<String>, size: f32, weight: Weight, colour: Rgb, max: f32) {
        self.items.push(Item::Text { x, y, text: text.into(), size, weight, colour, align: Align::Left, max });
    }

    pub fn flow(&mut self, x: f32, y: f32, align: Align, gap: f32, parts: Vec<Part>) {
        self.items.push(Item::Flow { x, y, align, gap, parts });
    }

    /// Every text the scene shows, joined by newlines (tests read it).
    pub fn texts(&self) -> String {
        let mut out = Vec::new();
        for item in &self.items {
            match item {
                Item::Text { text, .. } | Item::Paragraph { text, .. } => out.push(text.clone()),
                Item::Flow { parts, .. } => out.extend(parts.iter().filter_map(|p| match p {
                    Part::Text { text, .. } | Part::Chip { text, .. } => Some(text.clone()),
                    Part::Gap(_) => None,
                })),
                Item::Rect { .. } | Item::Border { .. } | Item::Glow { .. } => {}
            }
        }
        out.join("\n")
    }
}

/// The scale a scene in the middle of a `width` x `height` output is drawn
/// at: 1 at 1080p, 2 at 4K, never under 0.72 unless it would not fit.
pub(super) fn middle_scale(scene: &Scene, width: u32, height: u32) -> f32 {
    let (w, h) = (width as f32, height as f32);
    let fit = (w * 0.98 / scene.width).min(h * 0.96 / scene.height);
    fit.min((h / 1080.0).max(0.72))
}

struct Canvas {
    width: u32,
    height: u32,
    pixels: Vec<Rgb>,
}

/// The signed distance of `(px, py)` from a rounded rectangle (negative inside).
fn distance(px: f32, py: f32, (x0, y0, x1, y1): (f32, f32, f32, f32), radius: f32) -> f32 {
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (hx, hy) = ((x1 - x0) / 2.0, (y1 - y0) / 2.0);
    let r = radius.min(hx).min(hy);
    let (qx, qy) = ((px - cx).abs() - (hx - r), (py - cy).abs() - (hy - r));
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

fn lerp(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round().clamp(0.0, 255.0) as u8)
}

impl Canvas {
    fn blend(&mut self, x: u32, y: u32, colour: Rgb, cover: f32) {
        if cover <= 0.001 {
            return;
        }
        let at = (y * self.width + x) as usize;
        self.pixels[at] = if cover >= 0.999 { colour } else { lerp(self.pixels[at], colour, cover) };
    }

    fn span(&self, lo: f32, hi: f32, extent: u32) -> std::ops::Range<u32> {
        (lo.floor().max(0.0) as u32)..(hi.ceil().max(0.0) as u32).min(extent)
    }

    /// Fills the rounded rectangle `b` with `cover(distance) * alpha`, only
    /// over the pixels within `reach` outside it.
    fn shade(&mut self, b: (f32, f32, f32, f32), radius: f32, reach: f32, paint: Paint, alpha: f32, cover: impl Fn(f32) -> f32) {
        let rows = self.span(b.1 - reach, b.3 + reach, self.height);
        let cols = self.span(b.0 - reach, b.2 + reach, self.width);
        for y in rows {
            let py = y as f32 + 0.5;
            let vertical = ((py - b.1) / (b.3 - b.1).max(1.0)).clamp(0.0, 1.0);
            for x in cols.clone() {
                let px = x as f32 + 0.5;
                let c = cover(distance(px, py, b, radius));
                if c <= 0.0 {
                    continue;
                }
                let colour = match paint {
                    Paint::Solid(c) => c,
                    Paint::Vertical(a, z) => lerp(a, z, vertical),
                    Paint::Horizontal(a, z) => lerp(a, z, ((px - b.0) / (b.2 - b.0).max(1.0)).clamp(0.0, 1.0)),
                };
                self.blend(x, y, colour, c * alpha);
            }
        }
    }

    fn mask(&mut self, left: i32, top: i32, mask: &font::Mask, colour: Rgb) {
        for my in 0..mask.height {
            let y = top + my as i32;
            if y < 0 || y >= self.height as i32 {
                continue;
            }
            for mx in 0..mask.width {
                let x = left + mx as i32;
                if x >= 0 && x < self.width as i32 {
                    let cover = f32::from(mask.alpha[(my * mask.width + mx) as usize]) / 255.0;
                    self.blend(x as u32, y as u32, colour, cover);
                }
            }
        }
    }
}

/// A line's mask at `size` logical units times `s`.
fn line(text: &str, size: f32, weight: Weight, spacing: f32, s: f32) -> Option<font::Mask> {
    if text.is_empty() {
        return None;
    }
    let px = (size * s).round().max(8.0) as u32;
    font::rasterize_line(text, px, weight, (spacing * s).round() as i32)
}

fn width_of(text: &str, size: f32, weight: Weight, spacing: f32, s: f32) -> f32 {
    line(text, size, weight, spacing, s).map_or_else(
        // Without a system font nothing is drawn; keep the layout sane.
        || text.chars().count() as f32 * size * s * 0.52,
        |m| m.width as f32,
    )
}

/// `text` cut to `max` pixels, with "..." where cut.
fn cut(text: &str, size: f32, weight: Weight, max: f32, s: f32) -> String {
    if max <= 0.0 || width_of(text, size, weight, 0.0, s) <= max {
        return text.to_owned();
    }
    let mut out: String = text.to_owned();
    while out.pop().is_some() {
        let candidate = format!("{}...", out.trim_end());
        if width_of(&candidate, size, weight, 0.0, s) <= max {
            return candidate;
        }
    }
    String::new()
}

/// `text` wrapped to `max` pixels, at most `lines` lines (the last cut).
fn wrap(text: &str, size: f32, max: f32, lines: usize, s: f32) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    for (i, word) in words.iter().enumerate() {
        let candidate = if current.is_empty() { (*word).to_owned() } else { format!("{current} {word}") };
        if current.is_empty() || width_of(&candidate, size, Weight::Regular, 0.0, s) <= max {
            current = candidate;
            continue;
        }
        if out.len() + 1 == lines {
            current = cut(&format!("{current} {}", words[i..].join(" ")), size, Weight::Regular, max, s);
            break;
        }
        out.push(std::mem::replace(&mut current, (*word).to_owned()));
    }
    if !current.is_empty() && out.len() < lines {
        out.push(current);
    }
    out
}

fn anchor(x: f32, width: f32, align: Align) -> f32 {
    match align {
        Align::Left => x,
        Align::Center => x - width / 2.0,
        Align::Right => x - width,
    }
}

/// Draws `scene` at `s` pixels to a unit.
pub(super) fn raster(scene: &Scene, s: f32) -> Picture {
    let width = ((scene.width * s).round() as u32).max(1);
    let height = ((scene.height * s).round() as u32).max(1);
    let mut canvas = Canvas { width, height, pixels: vec![super::theme::neon::GROUND; (width * height) as usize] };
    let bounds = |a: Area| (a.x * s, a.y * s, (a.x + a.w) * s, (a.y + a.h) * s);
    for item in &scene.items {
        match item {
            Item::Rect { area, radius, paint, alpha } => {
                canvas.shade(bounds(*area), radius * s, 1.0, *paint, *alpha, |d| (0.5 - d).clamp(0.0, 1.0));
            }
            Item::Border { area, radius, width, colour, alpha } => {
                let w = (width * s).max(1.0);
                canvas.shade(bounds(*area), radius * s, 1.0, Paint::Solid(*colour), *alpha, |d| {
                    (0.5 - d).clamp(0.0, 1.0) * (d + w + 0.5).clamp(0.0, 1.0)
                });
            }
            Item::Glow { area, radius, spread, colour, alpha } => {
                let reach = (spread * s).max(1.0);
                canvas.shade(bounds(*area), radius * s, reach, Paint::Solid(*colour), *alpha, |d| {
                    if d <= 0.0 { 0.0 } else { (1.0 - d / reach).max(0.0).powi(2) }
                });
            }
            Item::Text { x, y, text, size, weight, colour, align, max } => {
                let text = cut(text, *size, *weight, max * s, s);
                if let Some(m) = line(&text, *size, *weight, 0.0, s) {
                    let left = anchor(x * s, m.width as f32, *align);
                    canvas.mask(left.round() as i32, (y * s - m.height as f32 / 2.0).round() as i32, &m, *colour);
                }
            }
            Item::Paragraph { x, y, width, pitch, lines, text, size, colour } => {
                for (i, l) in wrap(text, *size, width * s, *lines, s).iter().enumerate() {
                    if let Some(m) = line(l, *size, Weight::Regular, 0.0, s) {
                        let middle = (y + pitch * i as f32) * s;
                        canvas.mask((x * s).round() as i32, (middle - m.height as f32 / 2.0).round() as i32, &m, *colour);
                    }
                }
            }
            Item::Flow { x, y, align, gap, parts } => {
                let pad = |size: f32| (size * 0.55 * s).round();
                let widths: Vec<f32> = parts
                    .iter()
                    .map(|p| match p {
                        Part::Text { text, size, weight, spacing, .. } => width_of(text, *size, *weight, *spacing, s),
                        Part::Chip { text, size, .. } => width_of(text, *size, Weight::Semibold, 0.0, s) + 2.0 * pad(*size),
                        Part::Gap(g) => g * s,
                    })
                    .collect();
                let total: f32 = widths.iter().sum::<f32>() + gap * s * parts.len().saturating_sub(1) as f32;
                let mut at = anchor(x * s, total, *align);
                for (part, w) in parts.iter().zip(&widths) {
                    match part {
                        Part::Text { text, size, weight, colour, spacing } => {
                            if let Some(m) = line(text, *size, *weight, *spacing, s) {
                                canvas.mask(at.round() as i32, (y * s - m.height as f32 / 2.0).round() as i32, &m, *colour);
                            }
                        }
                        Part::Chip { text, size, colour } => {
                            let half = (size * 0.85 * s).round();
                            let b = (at.round(), (y * s - half).round(), (at + w).round(), (y * s + half).round());
                            canvas.shade(b, half, 1.0, Paint::Solid(*colour), 0.14, |d| (0.5 - d).clamp(0.0, 1.0));
                            let edge = s.max(1.0);
                            canvas.shade(b, half, 1.0, Paint::Solid(*colour), 0.75, |d| {
                                (0.5 - d).clamp(0.0, 1.0) * (d + edge + 0.5).clamp(0.0, 1.0)
                            });
                            if let Some(m) = line(text, *size, Weight::Semibold, 0.0, s) {
                                canvas.mask((at + pad(*size)).round() as i32, (y * s - m.height as f32 / 2.0).round() as i32, &m, *colour);
                            }
                        }
                        Part::Gap(_) => {}
                    }
                    at += w + gap * s;
                }
            }
        }
    }
    Picture { width, height, pixels: canvas.pixels }
}

/// `scene` drawn at `s` pixels to a unit, as a PNG: the tests' snapshots.
pub fn snapshot(scene: &Scene, s: f32) -> Vec<u8> {
    png(&raster(scene, s))
}

/// A PNG of `picture` (stored, not compressed).
fn png(picture: &Picture) -> Vec<u8> {
    fn crc(bytes: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in bytes {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    let chunk = |out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]| {
        out.extend((data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend(data);
        out.extend(&body);
        out.extend(crc(&body).to_be_bytes());
    };
    let mut raw = Vec::new();
    for row in picture.pixels.chunks(picture.width as usize) {
        raw.push(0);
        raw.extend(row.iter().flatten());
    }
    let mut z = vec![0x78, 0x01];
    let blocks = raw.chunks(65535).count();
    for (i, block) in raw.chunks(65535).enumerate() {
        z.push(u8::from(i + 1 == blocks));
        z.extend((block.len() as u16).to_le_bytes());
        z.extend((!(block.len() as u16)).to_le_bytes());
        z.extend(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    z.extend(((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut header = picture.width.to_be_bytes().to_vec();
    header.extend(picture.height.to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenes_scale_with_the_output_and_always_fit() {
        let scene = Scene::new(1240.0, 800.0);
        assert_eq!(middle_scale(&scene, 1920, 1080), 1.0);
        assert_eq!(middle_scale(&scene, 3840, 2160), 2.0);
        for (w, h) in [(1280, 720), (1280, 800), (640, 360), (3440, 1440)] {
            let s = middle_scale(&scene, w, h);
            assert!(scene.width * s <= w as f32 && scene.height * s <= h as f32, "{w}x{h}: {s}");
        }
    }

    #[test]
    fn rounded_rects_cut_their_corners_and_glows_stay_outside() {
        let mut scene = Scene::new(40.0, 40.0);
        scene.rect(area(10.0, 10.0, 20.0, 20.0), 8.0, Paint::Solid([255, 0, 0]));
        let p = raster(&scene, 1.0);
        let at = |x: u32, y: u32| p.pixels[(y * p.width + x) as usize];
        assert_eq!(at(20, 20), [255, 0, 0]);
        assert_eq!(at(10, 10), super::super::theme::neon::GROUND);
        let mut scene = Scene::new(40.0, 40.0);
        scene.glow(area(10.0, 10.0, 20.0, 20.0), 4.0, 6.0, [255, 0, 0], 1.0);
        let p = raster(&scene, 1.0);
        assert_eq!(p.pixels[20 * 40 + 20], super::super::theme::neon::GROUND);
        assert_ne!(p.pixels[20 * 40 + 8], super::super::theme::neon::GROUND);
    }
}
