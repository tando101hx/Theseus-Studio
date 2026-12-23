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
        "Windows budget" => "系统预算",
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
        "Geometry" => "几何",
        "Copies" => "拷贝",
        "Bindings" => "绑定",
        "Sharpening" => "锐化",
        "Upload" => "上传",
        "Readback" => "回读",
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
            "Checking the shader cache" => "正在检查着色器缓存",
            "Finishing up" => "即将完成",
            "Compiling shaders" => "正在编译着色器",
            "Loading shaders from the cache" => "正在从缓存加载着色器",
            "Compiling missing shaders" => "正在编译缺失的着色器",
            "Ready" => "就绪",
            "Missing Frame Warp library" => "缺少帧变换库",
            "NVIDIA feature failed" => "NVIDIA 功能失败",
            "Off with frame generation" => "帧生成开启时关闭",
            "Incompatible frame generation" => "帧生成不兼容",
            "Warp rejected" => "帧变换被拒绝",
            "Off while stretched" => "画面拉伸时关闭",
            "Calibrating mouse" => "正在校准鼠标",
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
            return format!("{zh}{}", zh_measure(rest));
        }
        if let Some(rest) = text.strip_suffix(en) {
            return format!("{}{zh}", zh_measure(rest));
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
    // "5,607 of 18,204 pipelines ready"
    if let Some((a, b)) = text.split_once(" of ")
        && let Some(b) = b.strip_suffix(" pipelines ready")
    {
        return format!("{a} / {b} 条管线已就绪");
    }
    // "Low on virtual memory, up to 2 workers"
    if let Some(rest) = text.strip_prefix("Low on ")
        && let Some((resource, tail)) = rest.split_once(", up to ")
    {
        let resource = match resource {
            "virtual memory" => "虚拟内存",
            "free RAM" => "可用内存",
            other => other,
        };
        let tail = tail.trim_end_matches(" workers").trim_end_matches(" worker");
        return format!("{resource}不足，最多 {tail} 个工作线程");
    }
    text.to_owned()
}


/// Theseus 2.2: Simplified Chinese for F10/F9 status lines, values, tags and
/// composite messages (generated by the engine). `None` when not covered.
pub fn zh_ui(text: &str) -> Option<String> {
    if let Some(t) = zh_fixed(text) {
        return Some(t.to_owned());
    }
    zh_pattern(text)
}

fn zh_fixed(text: &str) -> Option<&'static str> {
    Some(match text {
        "Off" => "关",
        "On" => "开",
        "Auto" => "自动",
        "None" => "无",
        "Active" => "运行中",
        "Runs" => "将在",
        "Always" => "总是",
        "Boost" => "增强",
        "Full" => "完整",
        "Native" => "原生",
        "Borderless" => "无边框",
        "Windowed" => "窗口",
        "Linear" => "线性",
        "Quadratic" => "二次",
        "Low" => "低",
        "Lite" => "轻量",
        "Hardware" => "硬件",
        "Strong" => "强",
        "Medium" => "中",
        "Weak" => "弱",
        "Blue" => "蓝",
        "Red" => "红",
        "Amber" => "琥珀",
        "Magenta" => "品红",
        "White" => "白",
        "High" => "高",
        "Ultra" => "超高",
        "Quality" => "质量",
        "Balanced" => "平衡",
        "Performance" => "性能",
        "Ultra quality" => "超高质量",
        "Ultra performance" => "超级性能",
        "Top left" => "左上",
        "Top right" => "右上",
        "Bottom left" => "左下",
        "Bottom right" => "右下",
        "Half" => "一半",
        "Quarter" => "四分之一",
        "TAAU" => "TAAU",
        "Original" => "原版",
        "Tap" => "轻点",
        "Hold" => "按住",
        "Hold A" => "按住 A",
        "Click" => "按键切换",
        "Keys" => "键盘",
        "Xbox" => "Xbox",
        "PlayStation" => "PlayStation",
        "Game default" => "游戏默认",
        "Game" => "游戏默认",
        "Max (~40%)" => "最大（约 40%）",
        "Series S" => "Series S",
        "Series X" => "Series X",
        "Series S + FSR" => "Series S + FSR",
        "Native 1440p" => "原生 1440p",
        "1080p FSR, 1440p out" => "1080p FSR，输出 1440p",
        "1080p -> 1440p" => "1080p → 1440p",
        "(unbound)" => "（未绑定）",
        "Restart required" => "需要重启",
        "After a restart" => "重启后生效",
        "Not installed" => "未安装",
        "NVIDIA only" => "仅限 NVIDIA",
        "Unavailable" => "不可用",
        "Not running" => "未运行",
        "With upscaling on" => "开启超分后生效",
        "Not in this session" => "本次运行无法生效",
        "Generating now" => "当前生成器",
        "Ready now" => "可用生成器",
        "Key binding" => "按键绑定",
        "This action is unavailable." => "此操作不可用。",
        "Keyboard and mouse controls are off." => "键盘鼠标控制已关闭。",
        "The environment fixes this value." => "此值由环境变量固定。",
        "Could not save the change to bindings.ini." => "无法保存到 bindings.ini。",
        "Could not save settings.ini. Check file access and try again." => "无法保存 settings.ini，请检查文件访问权限后重试。",
        "Mouse and keyboard reset." => "鼠标与键盘设置已重置。",
        "unknown key binding" => "未知按键绑定",
        "This game build cannot apply this setting." => "当前游戏版本无法应用此设置。",
        "Frame generation is not running." => "帧生成未运行。",
        "No effect while HDR10 is inactive." => "HDR10 未启用时无效。",
        "Stick response inactive on this build. Your choices are saved." => "当前版本摇杆响应未生效，你的选择已保存。",
        "Rain Fix unavailable. Requires the weather hook for build 1.0.2.1." => "降雨修复不可用，需要 1.0.2.1 版本的天气挂钩。",
        "Paused while XeSS frame generation uses Intel XeLL." => "XeSS 帧生成占用 Intel XeLL 时已暂停。",
        "Given to the driver at the title's next frame." => "将在游戏下一帧提交给驱动。",
        "The driver refused the mode." => "驱动拒绝了此模式。",
        "nvngx_latewarp.dll missing (Launcher -> Get Runtimes or copy to dlss/)" => "缺少 nvngx_latewarp.dll（请复制到 dlss/ 目录）",
        "NVIDIA Reflex 2 unavailable: NGX feature 15 failed (see log)" => "NVIDIA Reflex 2 不可用：NGX 功能 15 失败（见日志）",
        "Paused: frame generation is on and BOGDY_FRAME_WARP_WITH_FG=0" => "已暂停：帧生成已开启且 BOGDY_FRAME_WARP_WITH_FG=0",
        "Paused: FSR/XeSS frame generation (use DLSS or turn it off)" => "已暂停：FSR/XeSS 帧生成（请用 DLSS 或关闭帧生成）",
        "Paused: DLSS-G refused the distortion field (until resize)" => "已暂停：DLSS-G 拒绝了畸变场（调整分辨率后恢复）",
        "Paused: picture stretched to the window" => "已暂停：画面被拉伸到窗口",
        "NVIDIA Reflex 2 (calibrating mouse...)" => "NVIDIA Reflex 2（正在校准鼠标…）",
        "NVIDIA Reflex 2 ready (warps while the camera turns)" => "NVIDIA Reflex 2 就绪（镜头转动时变换）",
        "NVIDIA Reflex 2 (NGX)" => "NVIDIA Reflex 2（NGX）",
        "FSR's own sharpening (RCAS)." => "使用 FSR 自带锐化（RCAS）。",
        "The title's own upscaler is not sharpened." => "游戏自带超分不支持锐化。",
        "Unavailable (NGX SuperSamplingDenoising missing; check bin/dlss/nvngx_dlssd.dll)." => "不可用（缺少 NGX SuperSamplingDenoising；请检查 bin/dlss/nvngx_dlssd.dll）。",
        "Fell back to DLSS SR after driver refusals." => "驱动多次拒绝后已回退到 DLSS 超分。",
        "Off (DLSS Super Resolution active)." => "已关闭（DLSS 超分运行中）。",
        "On (waiting for G-buffer pass)." => "已开启（等待 G-buffer 阶段）。",
        "Requested, but Windows HDR is off on this display (running SDR)." => "已请求，但此显示器未开启 Windows HDR（当前为 SDR）。",
        "This game build has no tick to wait at; left off." => "当前游戏版本没有可等待的 tick，已保持关闭。",
        "enabled (awaiting GPU probe)" => "已启用（等待 GPU 探测）",
        "off (default)" => "关闭（默认）",
        "not in effect: the title's band choice is not the layer's on this build" => "未生效：当前版本未接管游戏的纹理分级选择",
        "Crowd density hooks are unavailable for this build." => "当前版本无法挂钩人群密度。",
        "Traffic density hooks are unavailable for this build." => "当前版本无法挂钩车流密度。",
        "Performance alerts dismissed until you restart the game." => "性能警报已关闭，重启游戏后恢复。",
        "DLSS is active." => "DLSS 运行中。",
        "FSR is active." => "FSR 运行中。",
        "XeSS is active." => "XeSS 运行中。",
        "Waits for the title's frame reset." => "等待游戏帧重置。",
        "Taken at the next start." => "将在下次启动时生效。",
        "Series S native mode unavailable. Using Quality." => "Series S 原生模式不可用，改用质量档。",
        "Needs the layer's upscaler (DLSS or FSR) on." => "需要先开启图层超分（DLSS 或 FSR）。",
        "XeSS frame generation is unavailable. Enable it at startup with libxess_fg.dll and libxell.dll installed." => "XeSS 帧生成不可用，请在启动时启用并安装 libxess_fg.dll 与 libxell.dll。",
        "DLSS: taken at the title's next present." => "DLSS：将在游戏下一次呈像时生效。",
        "FSR frame generation is not supported on this GPU." => "此显卡不支持 FSR 帧生成。",
        "Frame generation does not support this game build." => "帧生成不支持当前游戏版本。",
        "Turn on DLSS, FSR or XeSS upscaling, then restart the game." => "请开启 DLSS、FSR 或 XeSS 超分，然后重启游戏。",
        "Turn on DLSS, FSR or XeSS upscaling. Frame generation needs it." => "请开启 DLSS、FSR 或 XeSS 超分，帧生成需要它。",
        "Enable DLSS, FSR or XeSS upscaling to use Neural Rendering." => "启用 DLSS、FSR 或 XeSS 超分后才能使用神经渲染。",
        "Paused for GPU memory. Waiting for 300 stable frames." => "显存不足已暂停，等待 300 帧稳定后恢复。",
        "Waiting for depth and motion vectors from DLSS, FSR or XeSS." => "正在等待 DLSS、FSR 或 XeSS 的深度与运动向量。",
        "Unavailable. See local log for details. Restart to retry." => "不可用，详见本地日志；重启后重试。",
        "not readied" => "尚未就绪",
        "XeSS stays on until you restart the game. Auto then picks DLSS or FSR." => "XeSS 会一直生效到重启游戏；之后自动会选择 DLSS 或 FSR。",
        "On RTX 40, 3x and 4x need Unlock frame generation in the launcher and a restart." => "在 RTX 40 上，3x/4x 需要在启动器中开启解锁帧生成并重启游戏。",
        "Unlock frame generation" => "解锁帧生成",
        "not readied yet" => "尚未就绪",
        "the title's own renderer refused" => "游戏自带渲染器拒绝",
        "Reset to default" => "恢复默认",
        "Applies" => "生效时间",
        "Default" => "默认",
        "Now" => "立即",
        "Now, the picture resets once" => "立即（画面会重置一次）",
        "Next start" => "下次启动",
        "Environment" => "环境变量",
        "Press again to reset" => "再按一次确认重置",
        "Cancel" => "取消",
        "Clear" => "清除",
        "Hide" => "隐藏",
        "Move" => "移动",
        "Change" => "修改",
        "Next tab" => "切换标签",
        "Reset" => "重置",
        "Press a key" => "请按键……",
        "Press a key or Mouse1 to Mouse5." => "请按键盘按键或鼠标 1-5。",
        "Rebind cancelled." => "已取消改键。",
        "Key bound." => "已绑定按键。",
        "Binding cleared." => "已清除绑定。",
        "Graphics" => "图形",
        "Display" => "显示",
        "Controls" => "操作设置",
        "Key bindings" => "键位设置",
        "Advanced" => "高级",
        "Ray tracing and look" => "光追与画面",
        "Performance and system" => "性能与系统",
        "Interface" => "界面",
        "Launcher readouts" => "启动器只读项",
        "Mouse" => "鼠标",
        "Keyboard" => "键盘",
        "Controller" => "手柄",
        "On foot" => "步行",
        "Driving" => "驾驶",
        "Aircraft" => "飞行器",
        "Combat" => "战斗",
        "Phone and menus" => "手机与菜单",
        "Image quality" => "画质",
        "Smoothness and response" => "流畅度与响应",
        "Detail" => "细节",
        "Effects" => "特效",
        "Experimental" => "实验性",
        "Screen" => "屏幕",
        "Brightness and HDR" => "亮度与 HDR",
        "Camera" => "镜头",
        "Overlays" => "覆盖层",
        "Rendering" => "渲染",
        "Shadows and ray tracing" => "阴影与光追",
        "Water and reflections" => "水面与反射",
        "Textures and distance" => "纹理与视距",
        "World, vehicles and people" => "世界、载具与人物",
        "Lighting" => "光照",
        "Water" => "水体",
        "Shadows" => "阴影",
        "Settings" => "设置",
        "Defaults" => "默认",
        "default" => "默认",
        "quality" => "质量",
        "ultra quality" => "超高质量",
        "balanced" => "平衡",
        "performance" => "性能",
        "ultra performance" => "超级性能",
        "off" => "关",
        "on" => "开",
        "hardware" => "硬件",
        "full" => "完整",
        "lite" => "轻量",
        "low" => "低",
        "medium" => "中",
        "high" => "高",
        "ultra" => "超高",
        "auto" => "自动",
        "Active. DLSS and Ray Reconstruction stay on while they run." => "运行中。原始反射运行期间会保持开启 DLSS 与光线重建。",
        "A part of them failed and they could not be switched off. Restart the game." => "部分原始反射处理失败且无法关闭，请重启游戏。",
        "A part of them failed. Switching to the game's own filters." => "部分原始反射处理失败，正在切回游戏自带的滤波。",
        "Stopped for this run, the game's own filters are back. The next start tries again." => "本次运行已停用，已恢复游戏自带的滤波；下次启动会再次尝试。",
        "Not active. Needs DLSS with Ray Reconstruction at the start." => "未生效。需要在启动时启用 DLSS 与光线重建。",
        _ => return None,
    })
}

fn zh_pattern(text: &str) -> Option<String> {
    // Order matters: longer prefixes first.
    for (en, zh) in [
        ("Not there: ", "不可用："),
        ("This run: ", "本次运行："),
        ("DLSS error ", "DLSS 错误 "),
        ("HDR10 display peak used by the game is ", "游戏使用的 HDR10 显示器峰值亮度为 "),
    ] {
        if let Some(rest) = text.strip_prefix(en) {
            let tail = zh_tail(rest);
            if en.starts_with("Not there") && tail.chars().any(|c| c.is_ascii_alphabetic()) {
                return Some("不可用（详见本地日志）".to_owned());
            }
            return Some(format!("{zh}{tail}"));
        }
    }
    if let Some(rest) = text.strip_prefix("Limiter bar hidden. Press ")
        && let Some(key) = rest.strip_suffix(" to show it again.")
    {
        return Some(format!("限制条已隐藏，按 {key} 重新显示。"));
    }
    if let Some(rest) = text.strip_prefix("Active: HDR10 (paper white ")
        && let Some(n) = rest.strip_suffix(" nits).")
    {
        return Some(format!("运行中：HDR10（纸白 {n} 尼特）。"));
    }
    if let Some(rest) = text.strip_prefix("Active at ")
        && let Some(pct) = rest.strip_suffix("% resolution.")
    {
        return Some(format!("运行中：{pct}% 分辨率。"));
    }
    if let Some(rest) = text.strip_prefix("Active (")
        && let Some(inner) = rest.strip_suffix(").")
    {
        if let Some((used, fell)) = inner.split_once(" upscalings, ")
            && let Some(fell) = fell.strip_suffix(" SR fallbacks")
        {
            return Some(format!("运行中（{used} 次超分，{fell} 次回退超分）。"));
        }
        return Some(format!("运行中（{inner}）。"));
    }
    if let Some(rest) = text.strip_prefix("Pending ")
        && let Some(pct) = rest.strip_suffix("% resolution.")
    {
        return Some(format!("切换中：{pct}% 分辨率。"));
    }
    if let Some(rest) = text.strip_prefix("Off (filter: ")
        && let Some(label) = rest.strip_suffix(").")
    {
        return Some(format!("已关闭（滤镜：{label}）。"));
    }
    if let Some(rest) = text.strip_prefix("Off (")
        && let Some(inner) = rest.strip_suffix(").")
    {
        return Some(format!("已关闭（{inner}）。"));
    }
    if let Some(rest) = text.strip_prefix("On (")
        && let Some(inner) = rest.strip_suffix(").")
    {
        return Some(format!("已开启（{inner}）。"));
    }
    // "DLSS 4x configured, waiting for samples." / "recent average 3.9x."
    if let Some(rest) = text.strip_prefix("DLSS ")
        && let Some((cfg, tail)) = rest.split_once("x configured, ")
    {
        if tail == "waiting for samples." {
            return Some(format!("DLSS {cfg}x 已配置，等待采样。"));
        }
        if let Some(avg) = tail.strip_prefix("recent average ") {
            let (avg, extra) = avg.split_once("x.").unwrap_or((avg, ""));
            let extra = zh_requested_cap(extra).unwrap_or_default();
            return Some(format!("DLSS {cfg}x 已配置，近期平均 {avg}x。{extra}"));
        }
    }
    // "Intel XeSS 1.3.1 4x generates (<cap>); the count applies at once.[ Restart the game to change the generator.]"
    if let Some(rest) = text.strip_prefix("Intel XeSS ")
        && let Some((ver_mult, tail)) = rest.split_once("x generates")
    {
        let cap_note = tail
            .split_once(';')
            .map(|(note, _)| note)
            .unwrap_or("")
            .trim();
        let cap_zh = if let Some(inner) = cap_note.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
            if let Some((req, after)) = inner.split_once("x requested; Intel caps XeSS FG at ") {
                let cap = after.split_once('x').map_or(after, |(c, _)| c);
                format!("（已请求 {req}x；此显卡上 Intel 将 XeSS 帧生成限制为 {cap}x）")
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        let restart = if text.ends_with("Restart the game to change the generator.") {
            " 重启游戏后可切换生成器。"
        } else {
            ""
        };
        return Some(format!("Intel XeSS {ver_mult}x 正在生成{cap_zh}；倍数即时生效。{restart}"));
    }
    if let Some(rest) = text.strip_prefix("Intel XeSS frame generation is on") {
        let cap_note = rest
            .split_once(", waiting")
            .map(|(note, _)| note)
            .unwrap_or("")
            .trim();
        let cap_zh = if let Some(inner) = cap_note.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
            if let Some((req, after)) = inner.split_once("x requested; Intel caps XeSS FG at ") {
                let cap = after.split_once('x').map_or(after, |(c, _)| c);
                format!("（已请求 {req}x；此显卡上 Intel 将 XeSS 帧生成限制为 {cap}x）")
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        let restart = if text.ends_with("Restart the game to change the generator.") {
            " 重启游戏后可切换生成器。"
        } else {
            ""
        };
        return Some(format!("Intel XeSS 帧生成已开启{cap_zh}，等待超分画面；倍数即时生效。{restart}"));
    }
    if let Some(rest) = text.strip_prefix("FSR generates ")
        && let Some((count, tail)) = rest.split_once(" to each frame (")
        && let Some((ratio, tail)) = tail.split_once("x), by ")
    {
        let (ver, extra) = match tail.split_once(". Its most is ") {
            Some((ver, most)) => (ver, most.trim_end_matches('.').to_owned()),
            None => (tail.trim_end_matches('.'), String::new()),
        };
        let extra = if extra.is_empty() { String::new() } else { format!(" 最高支持 {extra}。") };
        return Some(format!("FSR 每帧生成 {count} 帧（{ratio}x），版本 {ver}。{extra}"));
    }
    if let Some((name, _)) = text.split_once(": taken at the title's next present.") {
        return Some(format!("{name}：将在游戏下一次呈像时生效。"));
    }
    if let Some(rest) = text.strip_prefix("FSR ")
        && let Some(v) = rest.strip_suffix(" is active.")
    {
        return Some(format!("FSR {v} 运行中。"));
    }
    if let Some(rest) = text.strip_prefix("XeSS ")
        && let Some(v) = rest.strip_suffix(" is active.")
    {
        return Some(format!("XeSS {v} 运行中。"));
    }
    if let Some((name, why)) = text.split_once(" not there: ")
        && let Some(why) = why.strip_suffix('.')
    {
        let why = zh_ui(why).unwrap_or_else(|| "详见本地日志".to_owned());
        return Some(format!("{name} 不可用：{why}。"));
    }
    if let Some(rest) = text.strip_prefix("Needs the layer's upscaler (")
        && let Some(inner) = rest.strip_suffix(") on.")
    {
        return Some(format!("需要先开启图层超分（{inner}）。"));
    }
    if let Some(rest) = text.strip_prefix("Its most is ")
        && let Some(x) = rest.strip_suffix('x')
    {
        return Some(format!("最高支持 {x}x。"));
    }
    if let Some(x) = zh_requested_cap(text) {
        return Some(x);
    }
    // "NVIDIA Reflex 2 (NGX) | 123 us GPU | input age 1.2 ms | 4.56 deg"
    if let Some(rest) = text.strip_prefix("NVIDIA Reflex 2 (NGX) | ")
        && let Some((gpu, tail)) = rest.split_once(" us GPU | input age ")
        && let Some((age, deg)) = tail.split_once(" ms | ")
        && let Some(deg) = deg.strip_suffix(" deg")
    {
        return Some(format!("NVIDIA Reflex 2（NGX）| GPU {gpu} 微秒 | 输入延迟 {age} 毫秒 | {deg} 度"));
    }
    if let Some(rest) = text.strip_prefix("NR ")
        && let Some((code, _)) = rest.split_once(". Check driver")
    {
        return Some(format!("NR {code}。请检查驱动与随附文件"));
    }
    if let Some(rest) = text.strip_prefix("Unavailable (NGX ")
        && let Some(what) = rest.strip_suffix(").")
    {
        return Some(format!("不可用（缺少 NGX {what}）。"));
    }
    if let Some(rest) = text.strip_suffix(". Restart to retry.") {
        let inner = zh_ui(rest).unwrap_or_else(|| "不可用（详见本地日志）".to_owned());
        return Some(format!("{inner}。重启后重试。"));
    }
    if let Some(rest) = text.strip_prefix("Low on ")
        && let Some((resource, tail)) = rest.split_once(", up to ")
        && let Some(slots) = tail
            .strip_suffix(" workers")
            .or_else(|| tail.strip_suffix(" worker"))
    {
        let resource = match resource {
            "virtual memory" => "虚拟内存",
            "free RAM" => "可用内存",
            other => other,
        };
        return Some(format!("{resource}不足，最多 {slots} 个工作线程"));
    }
    // "15% busy" and "GPU 97% busy"
    if let Some(pct) = text.strip_suffix("% busy") {
        let pct = pct.strip_prefix("GPU ").unwrap_or(pct);
        if let Ok(n) = pct.trim().parse::<f32>() {
            return Some(if text.starts_with("GPU ") {
                format!("GPU {n:.0}% 占用")
            } else {
                format!("{n:.0}% 占用")
            });
        }
    }
    if let Some(pct) = text.strip_suffix("% resolution")
        && let Ok(n) = pct.trim().parse::<f32>()
    {
        return Some(format!("{n:.0}% 分辨率"));
    }
    if let Some(v) = text.strip_suffix(" nits")
        && let Ok(n) = v.trim().parse::<f32>()
    {
        return Some(format!("{n:.0} 尼特"));
    }
    // Frame generation report lines.
    if let Some(name) = text.strip_prefix("Auto (") .and_then(|x| x.strip_suffix(')')) {
        let name = if name == "none" { "无" } else { name };
        return Some(format!("自动（{name}）"));
    }
    if let Some(rest) = text.strip_suffix("x maximum")
        && rest.trim().parse::<f32>().is_ok()
    {
        return Some(format!("上限 {}x", rest.trim()));
    }
    if let Some((runs, why)) = text.split_once(" at ")
        && let Some((rate, why)) = why.split_once('x')
        && let Some(why) = why.strip_prefix(". ")
    {
        if let Some(why) = zh_ui(why) {
            let runs = match runs {
                "Active" => "当前运行".to_owned(),
                "Runs" => "将运行".to_owned(),
                other => other.to_owned(),
            };
            return Some(format!("{runs} {rate}x。{why}"));
        }
    }
    if let Some((name, rest)) = text.split_once(" supports up to ")
        && let Some(most) = rest.strip_suffix("x.")
    {
        return Some(format!("{name} 最高支持 {most}x。"));
    }
    if let Some((name, rest)) = text.split_once(" supports up to ")
        && let Some((most, _)) = rest.split_once("x on this GPU")
    {
        return Some(format!("{name} 在此显卡上最高支持 {most}x。"));
    }
    if let Some(rest) = text.strip_prefix("DLSS INT8 supports up to ")
        && let Some(most) = rest.strip_suffix("x on this GPU.")
    {
        return Some(format!("DLSS INT8 在此显卡上最高支持 {most}x。"));
    }
    if let Some(rest) = text.strip_prefix("DLSS supports up to ")
        && let Some(most) = rest.strip_suffix("x on this GPU and driver.")
    {
        return Some(format!("DLSS 在此显卡与驱动下最高支持 {most}x。"));
    }
    if let Some(name) = text.strip_suffix(" loads only when the game starts. Restart the game to use it.") {
        return Some(format!("{name} 仅在游戏启动时加载，请重启游戏后使用。"));
    }
    if let Some(rest) = text.strip_prefix("XeSS was chosen when the game started. Restart the game to use ")
        && let Some(name) = rest.strip_suffix('.')
    {
        return Some(format!("启动时已选择 XeSS，请重启游戏以使用 {name}。"));
    }
    if let Some(name) = text.strip_suffix(" was not loaded when the game started. On RTX 20 and 30, turn on Unlock frame generation or DLSS INT8 in the launcher, then restart the game.") {
        return Some(format!("{name} 启动时未加载。在 RTX 20/30 上，请在启动器开启解锁帧生成或 DLSS INT8，然后重启游戏。"));
    }
    if let Some((name, _)) = text
        .split_once(" frame generation is not installed. Install it under System in the launcher, then restart the game.")
        .or_else(|| text.split_once(" frame generation files are missing. Place the matching DLLs beside the executable, then restart the game."))
    {
        return Some(format!("{name} 帧生成文件缺失，请将对应 DLL 放入程序目录后重启游戏。"));
    }
    if let Some(name) = text.strip_suffix(" needs an NVIDIA RTX GPU.") {
        return Some(format!("{name} 需要 NVIDIA RTX 显卡。"));
    }
    if let Some(name) = text.strip_suffix(" stopped after repeated errors. Restart the game to try it again.") {
        return Some(format!("{name} 多次出错后已停止，重启游戏后可重试。"));
    }
    if let Some(rest) = text.strip_prefix("Until then, ")
        && let Some(name) = rest.strip_suffix(" keeps running.")
    {
        return Some(format!("在此之前 {name} 继续运行。"));
    }
    if let Some(rest) = text.strip_prefix("To use frame generation now, pick ")
        && let Some(name) = rest.strip_suffix('.')
    {
        return Some(format!("要立即使用帧生成，请选择 {name}。"));
    }
    // "{name} then takes over." / "{name} is used until you restart the game. ..."
    if let Some(name) = text.strip_suffix(" then takes over.") {
        return Some(format!("之后由 {name} 接管。"));
    }
    if let Some(rest) = text.strip_prefix("")
        && let Some((name, tail)) = rest.split_once(" is used until you restart the game. ")
        && let Some(then) = zh_ui(tail)
    {
        return Some(format!("重启游戏前继续使用 {name}。{then}"));
    }
    if let Some(rest) = text.strip_prefix("The environment variable ")
        && let Some((var, _)) = rest.split_once(" fixes this value.")
    {
        return Some(format!("此值由环境变量 {var} 固定。"));
    }
    if let Some(rest) = text.strip_prefix("Auto (")
        && let Some(inner) = rest.strip_suffix(')')
    {
        return Some(format!("自动（{}）", zh_ui(inner).unwrap_or_else(|| inner.to_owned())));
    }
    if let Some(rest) = text.strip_prefix("Default (")
        && let Some(inner) = rest.strip_suffix(')')
    {
        return Some(format!("默认（{}）", zh_ui(inner).unwrap_or_else(|| inner.to_owned())));
    }
    if let Some(rest) = text.strip_prefix("XeSS was chosen when the game started. Restart the game to use ")
        && let Some(name) = rest.strip_suffix('.')
    {
        return Some(format!("启动时已选定 XeSS，重启游戏后可切换至 {name}。"));
    }
    if let Some(rest) = text.strip_prefix("FSR supports up to ")
        && let Some(x) = rest.strip_suffix("x.")
    {
        return Some(format!("FSR 最高支持 {x}x。"));
    }
    if let Some(rest) = text.strip_prefix("XeSS supports up to ")
        && let Some(x) = rest.strip_suffix("x on this GPU.")
    {
        return Some(format!("XeSS 在此显卡上最高支持 {x}x。"));
    }
    if let Some(rest) = text.strip_prefix("DLSS INT8 supports up to ")
        && let Some(x) = rest.strip_suffix("x on this GPU.")
    {
        return Some(format!("DLSS INT8 在此显卡上最高支持 {x}x。"));
    }
    if let Some(rest) = text.strip_prefix("DLSS supports up to ")
        && let Some(x) = rest.strip_suffix("x on this GPU and driver.")
    {
        return Some(format!("DLSS 在此显卡与驱动上最高支持 {x}x。"));
    }
    // "1,234 ready"
    if let Some(n) = text.strip_suffix(" ready")
        && n.chars().all(|c| c.is_ascii_digit() || c == ',')
    {
        return Some(format!("{n} 已就绪"));
    }
    // "12 building, 3 queued"
    if let Some((building, queued)) = text.split_once(" building, ")
        && let Some(queued) = queued.strip_suffix(" queued")
        && building.chars().all(|c| c.is_ascii_digit() || c == ',')
        && queued.chars().all(|c| c.is_ascii_digit() || c == ',')
    {
        return Some(format!("正在构建 {building}，排队 {queued}"));
    }
    // "1.4 GB left"
    if let Some(amount) = text.strip_suffix(" GB left")
        && amount.trim().parse::<f32>().is_ok()
    {
        return Some(format!("剩余 {amount} GB"));
    }
    // "9.0 of 15.0 GB" (the VRAM figure in warnings and the F10 lead)
    if let Some((a, b)) = text.split_once(" of ")
        && let Some(b) = b.strip_suffix(" GB")
        && a.trim().parse::<f32>().is_ok()
        && b.trim().parse::<f32>().is_ok()
    {
        return Some(format!("{} / {} GB", a.trim(), b.trim()));
    }
    // Remaining generic "{n}x" values stay as written (DLSS 2x, FSR 3x).
    None
}

/// " 4x requested, cap 2x." -> " 请求 4x，上限 2x。"
fn zh_requested_cap(text: &str) -> Option<String> {
    let t = text.trim().strip_suffix('.').unwrap_or(text.trim());
    let rest = t.strip_prefix("").unwrap_or(t);
    let (req, cap) = rest.split_once("x requested, cap ")?;
    let cap = cap.strip_suffix('x')?;
    if req.chars().all(|c| c.is_ascii_digit() || c == '.') && cap.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return Some(format!(" 请求 {req}x，上限 {cap}x。"));
    }
    None
}

/// Figures that follow a translated prefix: "1,234 left" -> "1,234 剩余",
/// "9.0 of 15.0 GB" -> "9.0 / 15.0 GB".
fn zh_measure(rest: &str) -> String {
    if let Some(n) = rest.strip_suffix(" left")
        && n.trim().parse::<f32>().is_ok()
    {
        return format!("{n} 剩余");
    }
    if let Some((a, b)) = rest.split_once(" of ") {
        let b = b.trim();
        if a.trim().parse::<f32>().is_ok()
            && b.strip_suffix(" GB").is_some_and(|v| v.trim().parse::<f32>().is_ok())
        {
            return format!("{} / {b}", a.trim());
        }
    }
    rest.to_owned()
}

fn zh_tail(rest: &str) -> String {
    // Translate the inner part when it is a known phrase, keep punctuation.
    let (body, dot) = match rest.strip_suffix('.') {
        Some(b) => (b, "."),
        None => (rest, ""),
    };
    let body = zh_ui(body).unwrap_or_else(|| body.to_owned());
    format!("{body}{dot}")
}

/// Theseus 2.2: translate one UI string if a Chinese rendering is known.
pub fn localize_ui(text: &str) -> String {
    if !crate::chinese() {
        return text.to_owned();
    }
    if let Some(t) = zh_ui(text) {
        return t;
    }
    let l = localize(text);
    if l != text {
        return l;
    }
    localize_advisor(text)
}

#[cfg(test)]
mod zh_tests {
    use super::*;

    #[test]
    fn ui_phrases_translate_without_leftover_english() {
        crate::set_locale(Some("zh-CN"));
        let cases = [
            "Not there: not readied.", "This run: 2x", "DLSS 4x configured, waiting for samples.",
            "DLSS 4x configured, recent average 3.9x. 4x requested, cap 2x.",
            "FSR generates 1 to each frame (2x), by 3.1. Its most is 2x.",
            "DLSS: taken at the title's next present.",
            "Intel XeSS 2.1.0 2x generates (chosen at startup); these entries count in a run without it.",
            "Active at 67% resolution.", "Active: HDR10 (paper white 150 nits).",
            "Active (3 upscalings, 0 SR fallbacks).", "Off (filter: AMD RCAS).",
            "Paused for GPU memory. Waiting for 300 stable frames.",
            "NR 0xbad00001. Check driver and Get Runtimes. Restart to retry.",
            "Terminated. Restart to retry.", "Crowd density hooks are unavailable for this build.",
            "1,234 ready", "12 building, 3 queued", "1.4 GB left", "97% busy", "GPU 97% busy",
            "Limiter bar hidden. Press F11 to show it again.",
            "Performance alerts dismissed until you restart the game.",
            "Frame generation is not running.", "This game build cannot apply this setting.",
            "Could not save settings.ini. Check file access and try again.",
            "Reset to default", "Hardware", "Applies", "Default", "Next start", "Press again to reset",
            "Auto (FSR)", "The environment variable BOGDY_RAY_TRACING fixes this value.",
        ];
        for text in cases {
            let out = localize_ui(text);
            assert!(
                out.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
                "not translated: {text} -> {out}"
            );
            // Brand and unit tokens that may stay in English.
            let leftover: Vec<&str> = out
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '%' && c != '.' && c != '/' && c != '-' && c != '_')
                .filter(|w| w.chars().any(|c| c.is_ascii_alphabetic()))
                .filter(|w| !w.starts_with(|c: char| c.is_ascii_digit()))
                .filter(|w| !["DLSS", "FSR", "XeSS", "GPU", "CPU", "NR", "HDR", "HDR10", "SDR", "NGX", "RCAS", "CAS", "NIS", "GB", "ms", "F11", "F10", "Esc", "Intel", "AMD", "NVIDIA", "x", "settings.ini", "bindings.ini", "dll", "DLSS-G", "FSR/XeSS", "BOGDY_RAY_TRACING"].contains(w))
                .collect();
            assert!(leftover.is_empty(), "english left in {out:?}: {leftover:?} (from {text})");
        }
    }

    #[test]
    fn unknown_text_is_left_alone_and_english_mode_is_untouched() {
        crate::set_locale(Some("en"));
        assert_eq!(localize_ui("Not there: no hooks."), "Not there: no hooks.");
        crate::set_locale(Some("zh-CN"));
        assert_eq!(localize_ui("A very long name"), "A very long name");
    }
}
