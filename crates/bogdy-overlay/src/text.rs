//! Archivo, the launcher's typeface: measuring, wrapping and drawing.

use crate::canvas::Canvas;
use crate::geometry::Point;
use crate::theme::Rgb;
use ab_glyph::{Font, FontRef, GlyphId, point};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::LazyLock;

/// The instances of Archivo the overlays use (weight, width).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    /// 500, 100%: running text.
    Regular,
    /// 600, 100%: values.
    SemiBold,
    /// 700, 100%: group titles.
    Bold,
    /// 800, 108%: headings.
    Heading,
    /// Italic 800, 112%: tabs and units.
    ItalicBold,
    /// Italic 900, 118%: the mark and the large figures.
    ItalicBlack,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    pub face: Face,
    /// The em size, in design units.
    pub size: f32,
}

impl TextStyle {
    pub const fn new(face: Face, size: f32) -> Self {
        Self { face, size }
    }
}

// Verified against every instance by make-fonts.py.
const EM: f32 = 1000.0;
const CAP_HEIGHT: f32 = 686.0;

impl Face {
    fn font(self) -> &'static FontRef<'static> {
        static FONTS: LazyLock<[FontRef<'static>; 6]> = LazyLock::new(|| {
            let files: [&[u8]; 6] = [
                include_bytes!("../assets/Regular.ttf"),
                include_bytes!("../assets/SemiBold.ttf"),
                include_bytes!("../assets/Bold.ttf"),
                include_bytes!("../assets/Heading.ttf"),
                include_bytes!("../assets/ItalicBold.ttf"),
                include_bytes!("../assets/ItalicBlack.ttf"),
            ];
            files.map(|bytes| FontRef::try_from_slice(bytes).expect("embedded overlay font"))
        });
        &FONTS[self as usize]
    }
}

/// A system CJK typeface for the translated (zh-CN) in-game menus. Read once
/// from the Windows font folder; when none is found, those glyphs show `?`.
fn cjk_font() -> Option<&'static FontRef<'static>> {
    static FONT: LazyLock<Option<FontRef<'static>>> = LazyLock::new(|| {
        let root = std::path::PathBuf::from(std::env::var_os("WINDIR")?);
        for name in ["simhei.ttf", "Deng.ttf", "msyh.ttc", "simsun.ttc"] {
            let path = root.join("Fonts").join(name);
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let leaked: &'static [u8] = Box::leak(bytes.into_boxed_slice());
            if let Ok(font) = FontRef::try_from_slice(leaked) {
                return Some(font);
            }
        }
        None
    });
    FONT.as_ref()
}

enum Mark {
    Glyph { glyph: GlyphId, cjk: bool },
    Arrow { left: bool },
}

// Accumulate advances in font units. Rounding to output pixels only happens
// at paint time, so changing the output scale cannot change a line break.
#[derive(Clone, Copy)]
struct Pen {
    style: TextStyle,
    tracking: f32,
    previous: Option<(GlyphId, bool)>,
    advance: f32,
}

impl Pen {
    fn new(style: TextStyle) -> Self {
        Self {
            style,
            tracking: if style.face == Face::ItalicBlack { -0.01 } else { 0.0 },
            previous: None,
            advance: 0.0,
        }
    }

    fn width(&self) -> f32 {
        self.advance
    }

    fn scale(font: &FontRef<'static>, style: TextStyle) -> f32 {
        let em = font.units_per_em().unwrap_or(EM);
        style.size.max(0.0) / em
    }

    fn push(&mut self, c: char) -> (Mark, f32) {
        let latin = self.style.face.font();
        if matches!(c, '←' | '→') {
            let x = self.advance;
            self.previous = None;
            self.advance += self.style.size.max(0.0);
            return (Mark::Arrow { left: c == '←' }, x);
        }
        let mut id = latin.glyph_id(c);
        let mut cjk = false;
        let mut font = latin;
        if id.0 == 0
            && let Some(f) = cjk_font()
        {
            let other = f.glyph_id(c);
            if other.0 != 0 {
                id = other;
                cjk = true;
                font = f;
            }
        }
        if id.0 == 0 {
            id = latin.glyph_id('?');
            cjk = false;
            font = latin;
        }
        let scale = Self::scale(font, self.style);
        if let Some((previous, was_cjk)) = self.previous.replace((id, cjk))
            && was_cjk == cjk
        {
            self.advance += font.kern_unscaled(previous, id) * scale;
        }
        // The glyph's left edge, then its advance.
        let x = self.advance;
        self.advance += font.h_advance_unscaled(id) * scale;
        // Tracking is a fraction of the em, in design units.
        if !cjk {
            self.advance += self.tracking * self.style.size.max(0.0);
        }
        (Mark::Glyph { glyph: id, cjk }, x)
    }
}

/// The width `text` takes, in design units. Digits are all equally wide,
/// so a changing figure does not move what stands beside it.
pub fn measure(text: &str, style: TextStyle) -> f32 {
    let mut pen = Pen::new(style);
    for c in text.chars() {
        pen.push(c);
    }
    pen.width()
}

/// `text` in lines no wider than `width`, broken at spaces. At most
/// `most` lines; the last ends in an ellipsis when text is left over.
pub fn wrap(text: &str, style: TextStyle, width: f32, most: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() && lines.len() < most && width > 0.0 {
        if lines.len() + 1 == most {
            let line = fit(rest, style, width);
            if !line.is_empty() {
                lines.push(line);
            }
            break;
        }

        let mut pen = Pen::new(style);
        let mut end = rest.len();
        let mut space = None;
        for (i, c) in rest.char_indices() {
            if c.is_whitespace() {
                space = Some(i);
            }
            pen.push(c);
            if pen.width() > width {
                // A single long word can span lines. Never split a UTF-8 character.
                end = space.unwrap_or(i);
                break;
            }
        }
        if end == 0 {
            if measure("…", style) <= width {
                lines.push("…".to_owned());
            }
            break;
        }
        lines.push(rest[..end].trim_end().to_owned());
        rest = rest[end..].trim_start();
    }
    lines
}

/// `text`, cut with an ellipsis to fit `width`.
pub fn fit(text: &str, style: TextStyle, width: f32) -> String {
    if measure(text, style) <= width {
        return text.to_owned();
    }
    let mut pen = Pen::new(style);
    let mut cut = None;
    for (i, c) in text.char_indices() {
        let mut ending = pen;
        ending.push('…');
        if ending.width() > width {
            break;
        }
        cut = Some(i);
        pen.push(c);
    }
    cut.map(|end| format!("{}…", text[..end].trim_end())).unwrap_or_default()
}

/// The baseline that centres capitals and digits of `style` on `middle`.
pub fn baseline(middle: f32, style: TextStyle) -> f32 {
    middle + style.size * (CAP_HEIGHT / EM * 0.5)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    face: Face,
    cjk: bool,
    size_bits: u32,
    glyph: GlyphId,
    quarter: u8,
}

#[derive(Default)]
struct Mask {
    left: i32,
    top: i32,
    width: usize,
    coverage: Vec<u8>,
}

impl Mask {
    fn rasterize(key: Key) -> Self {
        let font = if key.cjk { cjk_font().unwrap_or_else(|| key.face.font()) } else { key.face.font() };
        // ab_glyph's scale is ascent minus descent, not the em size.
        let scale = f32::from_bits(key.size_bits) * font.height_unscaled()
            / font.units_per_em().unwrap_or(EM);
        let glyph = key.glyph.with_scale_and_position(scale, point(f32::from(key.quarter) * 0.25, 0.0));
        let Some(outline) = font.outline_glyph(glyph) else {
            return Self::default(); // Spaces.
        };
        let bounds = outline.px_bounds();
        let width = bounds.width() as usize;
        let mut coverage = vec![0; width * bounds.height() as usize];
        outline.draw(|x, y, alpha| {
            coverage[y as usize * width + x as usize] = (alpha * 255.0).round() as u8;
        });
        Self { left: bounds.min.x as i32, top: bounds.min.y as i32, width, coverage }
    }

    fn paint(&self, canvas: &mut Canvas, x: i32, y: i32, colour: Rgb) {
        if self.width == 0 {
            return;
        }
        if canvas.translucent() {
            for (dy, row) in self.coverage.chunks_exact(self.width).enumerate() {
                let row_y = y.saturating_add(self.top + dy as i32);
                for (dx, &alpha) in row.iter().enumerate() {
                    if alpha != 0 {
                        canvas.back_glyph(x + self.left + dx as i32, row_y, alpha);
                    }
                }
            }
        }
        for (dy, row) in self.coverage.chunks_exact(self.width).enumerate() {
            let row_y = y.saturating_add(self.top + dy as i32);
            for (dx, &alpha) in row.iter().enumerate() {
                if alpha != 0 {
                    canvas.blend(x + self.left + dx as i32, row_y, colour, f32::from(alpha) / 255.0);
                }
            }
        }
    }
}

// The drawing worker reuses masks across panels and colours. Bound both
// memory at high resolutions and the number of tiny masks after resizes.
#[derive(Default)]
struct Cache {
    masks: HashMap<Key, Mask>,
    order: VecDeque<Key>,
    bytes: usize,
}

impl Cache {
    fn paint(&mut self, key: Key, canvas: &mut Canvas, x: i32, y: i32, colour: Rgb) {
        if let Some(mask) = self.masks.get(&key) {
            mask.paint(canvas, x, y, colour);
            return;
        }
        let mask = Mask::rasterize(key);
        mask.paint(canvas, x, y, colour);
        while self.order.len() >= 4096 || self.bytes + mask.coverage.len() > 4 * 1024 * 1024 {
            let Some(old) = self.order.pop_front() else { return };
            self.bytes -= self.masks.remove(&old).unwrap().coverage.len();
        }
        self.bytes += mask.coverage.len();
        self.order.push_back(key);
        self.masks.insert(key, mask);
    }
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::default();
}

// Archivo Latin has ↑ and ↓ only. Match their shaft and flared tip.
fn arrow(canvas: &mut Canvas, at: Point, size: f32, left: bool, colour: Rgb) {
    let shape = [(0.04, -0.04), (0.77, -0.04), (0.71, -0.18), (0.76, -0.18),
                 (0.96, 0.0), (0.76, 0.18), (0.71, 0.18), (0.77, 0.04), (0.04, 0.04)];
    let points = shape.map(|(x, y)| {
        let x = if left { 1.0 - x } else { x };
        Point::new(at.x + x * size, at.y + (y - CAP_HEIGHT / EM * 0.5) * size)
    });
    canvas.polygon(&points, colour);
}

/// Simplified Chinese for the F9 performance panel phrases, active when the
/// overlay language is Chinese. Unknown phrases are left unchanged.
pub fn localize(text: &str) -> String {
    if !crate::chinese() {
        return text.to_owned();
    }
    let t = match text {
        "FPS" => "帧率",
        "Close" => "关闭",
        "VRAM in use" => "已用显存",
        "ms" => "毫秒",
        "of" => "/",
        "GB" => "GB",
        "to" => "→",
        "real FPS" => "实际帧率",
        "Frame time" => "帧时间",
        "Real frame time" => "实际帧时间",
        "1% low" => "1% 最低",
        "0.1% low" => "0.1% 最低",
        "Longest, last minute" => "近 1 分钟最长帧",
        "VRAM" => "显存",
        "GPU" => "GPU",
        "CPU" => "CPU",
        "Whole PC" => "整机",
        "Busiest thread" => "最忙线程",
        "RAM" => "内存",
        "Copied per frame" => "每帧拷贝",
        "Windows budget" => "Windows 预算",
        "Shared memory" => "共享内存",
        "Reflex Frame Warp" => "Reflex 帧变换",
        "Input age" => "输入延迟",
        "Warp GPU time" => "变换 GPU 耗时",
        "Pipelines" => "管线",
        "In progress" => "进行中",
        "Frame gen" => "帧生成",
        "Streamed" => "流式纹理",
        "Textures" => "纹理",
        "Ray Reconstruction" => "光线重建",
        "Frame generation" => "帧生成",
        "Ray tracing" => "光追",
        "Other" => "其他",
        _ => text,
    };
    if t != text {
        return t.to_owned();
    }
    // Advisor lines with numbers: translate the fixed prefix, keep the figure.
    for (en, zh) in [
        ("GPU is the limit", "GPU 是瓶颈"),
        ("CPU is the limit", "CPU 是瓶颈"),
        ("VRAM is full", "显存已满"),
        ("VRAM nearly full", "显存接近满载"),
        ("Preparing shaders", "正在准备着色器"),
        ("System memory is low", "内存不足"),
        ("Shared GPU memory is low", "共享显存不足"),
        ("Shared GPU memory nearly full", "共享显存接近满载"),
        ("Turn off Neural Rendering", "关闭神经渲染"),
        ("Turn on frame generation", "开启帧生成"),
        ("Turn on upscaling", "开启超分辨率"),
        ("Lower the upscaling mode", "降低超分辨率模式"),
        ("Lower the texture quality", "降低纹理质量"),
        ("Raise the frame rate limit in F10", "在 F10 中提高帧率上限"),
        ("Close background apps", "关闭后台程序"),
        ("busy", "占用"),
        ("Lower graphics won't help", "降低画质无效"),
    ] {
        if let Some(rest) = text.strip_prefix(en) {
            return format!("{zh}{rest}");
        }
    }
    text.to_owned()
}

/// Draws `text` with its baseline's left end at `at`; its width.
pub(crate) fn draw(canvas: &mut Canvas, at: Point, text: &str, style: TextStyle, colour: Rgb) -> f32 {
    let scale = canvas.scale();
    let pixels = style.size * scale;
    // Reject invalid sizes before allocating raster buffers.
    if !(pixels > 0.0 && pixels <= 1024.0 && at.x.is_finite() && at.y.is_finite()) {
        return measure(text, style);
    }
    let y = (at.y * scale).round() as i32;
    let mut pen = Pen::new(style);
    CACHE.with_borrow_mut(|cache| {
        for c in text.chars() {
            let (mark, offset) = pen.push(c);
            let x = at.x + offset;
            match mark {
                Mark::Glyph { glyph, cjk } => {
                    let quarters = (x * scale * 4.0).round() as i32;
                    let key = Key {
                        face: style.face,
                        cjk,
                        size_bits: pixels.to_bits(),
                        glyph,
                        quarter: quarters.rem_euclid(4) as u8,
                    };
                    cache.paint(key, canvas, quarters.div_euclid(4), y, colour);
                }
                Mark::Arrow { left } => arrow(canvas, Point::new(x, at.y), style.size, left, colour),
            }
        }
    });
    pen.width()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Size;
    use Face::*;

    const FACES: [Face; 6] = [Regular, SemiBold, Bold, Heading, ItalicBold, ItalicBlack];
    const BODY: TextStyle = TextStyle::new(Regular, 14.5);
    const WHITE: Rgb = Rgb([255; 3]);

    #[test]
    fn numbers_stay_put_and_letters_kern() {
        for face in FACES {
            let style = TextStyle::new(face, 15.5);
            for digit in 0..=9 {
                assert_eq!(measure(&format!("1{digit}.7 ms"), style), measure("10.7 ms", style));
            }
            assert!(measure("To", style) < measure("T", style) + measure("o", style));
            for c in "×°…’“”–↑↓".chars() {
                assert_ne!(face.font().glyph_id(c).0, 0);
            }
        }
    }

    #[test]
    fn draw_keeps_design_advances_at_every_scale() {
        let sample = "AV 61 FPS ↑↓←→ 1280×720 65° café…";
        for scale in [0.82, 1.0, 1.375, 3.0] {
            let mut canvas = Canvas::new(Size::new(320.0, 64.0), scale, Rgb::default());
            for face in FACES {
                for size in [0.25, 13.5, 50.0, 128.0] {
                    let style = TextStyle::new(face, size);
                    let at = Point::new(-0.25, baseline(24.0, style));
                    assert_eq!(canvas.text(at, sample, style, WHITE), measure(sample, style));
                }
            }
        }
    }

    #[test]
    fn capitals_and_digits_centre_on_the_requested_row() {
        for face in FACES {
            let style = TextStyle::new(face, 32.0);
            let mut canvas = Canvas::new(Size::new(80.0, 48.0), 1.0, Rgb::default());
            canvas.text(Point::new(5.0, baseline(24.0, style)), "H0", style, WHITE);
            let picture = canvas.finish(0.0);
            let mut ink = picture.pixels.chunks_exact(80).enumerate()
                .filter(|(_, row)| row.iter().any(|p| p[0] > 127));
            let top = ink.next().unwrap().0;
            let bottom = ink.next_back().unwrap().0 + 1;
            assert!((top + bottom).abs_diff(48) <= 2);
        }
    }

    #[test]
    fn wrap_and_fit_respect_both_limits() {
        let width = measure("GPU in use", BODY);
        assert_eq!(wrap("GPU in use now", BODY, width, 2), ["GPU in use", "now"]);
        let lines = wrap("GPU in use with frame generation enabled", BODY, width, 2);
        assert_eq!(lines.len(), 2);
        assert!(lines[1].ends_with('…'));
        assert!(lines.iter().all(|line| measure(line, BODY) <= width));
        let word = "résolution×résolution";
        let lines = wrap(word, BODY, width, 10);
        assert_eq!(lines.concat(), word);
        assert!(lines.iter().all(|line| measure(line, BODY) <= width));
        assert_eq!(fit("café now", BODY, measure("café…", BODY)), "café…");
        assert_eq!(fit(word, BODY, measure("…", BODY)), "…");
        assert_eq!(fit("GPU", BODY, 0.5), "");
        assert!(wrap("GPU", BODY, width, 0).is_empty());
    }

    #[test]
    fn empty_text_and_visible_fallbacks() {
        assert_eq!(measure("", BODY), 0.0);
        assert!(fit("", BODY, 20.0).is_empty());
        assert!(wrap("", BODY, 20.0, 1).is_empty());
        let render = |text| {
            let mut canvas = Canvas::new(Size::new(30.0, 30.0), 1.0, Rgb::default());
            canvas.text(Point::new(5.0, 20.0), text, BODY, WHITE);
            canvas.finish(0.0).pixels
        };
        assert_eq!(render("🐈"), render("?"));
        assert_ne!(render("🐈"), render(""));
        assert_ne!(render("←"), render("→"));
        assert_ne!(render("→"), render("?"));
    }
}


/// Simplified Chinese for the advisor's limiter headlines, tips and warning
/// banners (see [`crate::zh_phrase`]).
pub fn localize_advisor(text: &str) -> String {
    if !crate::chinese() {
        return text.to_owned();
    }
    let fixed = |s: &str| -> Option<&'static str> {
        Some(match s {
            "VRAM is full" => "显存已满",
            "VRAM nearly full" => "显存接近满载",
            "System memory is low" => "内存不足",
            "Shared GPU memory is low" => "共享显存不足",
            "Preparing shaders" => "正在准备着色器",
            "Stutters should ease when this finishes" => "完成后卡顿应会缓解",
            "GPU is the limit" => "GPU 是瓶颈",
            "CPU is the limit" => "CPU 是瓶颈",
            "Raise the frame rate limit in F10" => "在 F10 中提高帧率上限",
            "F10 has no higher frame rate limit" => "F10 没有更高的帧率上限",
            "Close background apps" => "关闭后台程序",
            "Close background apps. Lower graphics won't help" => "关闭后台程序，降低画质也帮不上忙",
            "Turn on upscaling" => "开启超分辨率",
            "Turn on upscaling, then frame generation" => "开启超分辨率，然后再开启帧生成",
            "Turn on frame generation" => "开启帧生成",
            "Turn on frame generation. Lower graphics won't help" => "开启帧生成，降低画质也帮不上忙",
            "Turn on frame generation or lower the upscaling mode" => "开启帧生成或降低超分辨率模式",
            "Turn off Neural Rendering or lower the upscaling mode" => "关闭神经渲染或降低超分辨率模式",
            "Lower the upscaling mode" => "降低超分辨率模式",
            "Turn off Neural Rendering or lower the texture quality" => "关闭神经渲染或降低纹理质量",
            "Turn off Ray Reconstruction or lower the texture quality" => "关闭光线重建或降低纹理质量",
            "Turn on upscaling or lower the texture quality" => "开启超分辨率或降低纹理质量",
            "Lower the texture quality or upscaling mode" => "降低纹理质量或超分辨率模式",
            "The game may stutter or crash. Close background apps or free up disk space." => "游戏可能卡顿或崩溃，请关闭后台程序或腾出磁盘空间。",
            "The game may stutter or crash. Close background apps." => "游戏可能卡顿或崩溃，请关闭后台程序。",
            "The game may stutter or show objects late until the shaders are ready." => "着色器就绪前，游戏可能卡顿或物体延迟出现。",
            "Settings" => "设置",
            "Dismiss" => "关闭提示",
            _ => return None,
        })
    };
    if let Some(t) = fixed(text) {
        return t.to_owned();
    }
    for (en, zh) in [
        ("Capped at ", "帧率上限 "),
        ("VRAM nearly full, ", "显存接近满载，"),
        ("Shared GPU memory nearly full, ", "共享显存接近满载，"),
        ("System memory is low, ", "内存不足，"),
        ("Preparing shaders, ", "正在准备着色器，"),
        ("% busy", "% 占用"),
        ("GB left", "GB 剩余"),
        (" left", " 剩余"),
    ] {
        if let Some(rest) = text.strip_prefix(en) {
            return format!("{zh}{rest}");
        }
        if let Some(rest) = text.strip_suffix(en) {
            return format!("{rest}{zh}");
        }
    }
    if let Some(idx) = text.find("% busy") {
        return format!("{}% 占用", &text[..idx]);
    }
    if let Some(rest) = text.strip_prefix("GPU ") {
        if let Some(percent) = rest.strip_suffix("% busy") {
            return format!("GPU {percent}% 占用");
        }
    }
    if let Some(rest) = text.strip_prefix("FPS drops, stutters and blurry textures are likely. ") {
        let tip = rest.strip_suffix('.').unwrap_or(rest);
        return format!("可能出现掉帧、卡顿和纹理模糊。{}。", localize_advisor(tip));
    }
    text.to_owned()
}
