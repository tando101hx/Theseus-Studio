//! Maintainer-requested visible identity. Upstream notices stay unchanged.

pub const WINDOW_TITLE: &str = "Theseus | GTA VI";

/// The product name shown to the player (overlay headers, message boxes).
pub const PRODUCT_NAME: &str = "Theseus Studio";

pub fn window_title_wide() -> &'static [u16] {
    static WORDS: std::sync::OnceLock<Vec<u16>> = std::sync::OnceLock::new();
    WORDS.get_or_init(|| WINDOW_TITLE.encode_utf16().chain([0]).collect())
}

pub const ICON_SIZE: usize = 32;

/// Original VI monogram, drawn from geometric pixel strokes and a sunset
/// gradient. No title/company artwork or external bitmap is embedded.
pub const fn icon_bgra() -> [u8; ICON_SIZE * ICON_SIZE * 4] {
    let mut pixels = [0; ICON_SIZE * ICON_SIZE * 4];
    let v = [
        0b10001u8, 0b10001, 0b10001, 0b10001, 0b01010, 0b01010, 0b00100,
    ];
    let i = [0b111u8, 0b010, 0b010, 0b010, 0b010, 0b010, 0b111];
    let mut y = 0;
    while y < ICON_SIZE {
        let mut x = 0;
        while x < ICON_SIZE {
            let at = (y * ICON_SIZE + x) * 4;
            pixels[at] = (110 - y * 2) as u8;
            pixels[at + 1] = (40 + y * 2) as u8;
            pixels[at + 2] = (83 + y * 4) as u8;
            pixels[at + 3] = 255;
            let row = y.saturating_sub(7) / 2;
            let in_v =
                y >= 7 && y < 21 && x >= 5 && x < 15 && v[row] & (1 << (4 - (x - 5) / 2)) != 0;
            let in_i =
                y >= 7 && y < 21 && x >= 21 && x < 27 && i[row] & (1 << (2 - (x - 21) / 2)) != 0;
            if in_v || in_i {
                pixels[at] = 255;
                pixels[at + 1] = 255;
                pixels[at + 2] = 255;
            }
            if y == 25 && x >= 5 && x < 27 {
                pixels[at] = 230;
                pixels[at + 1] = 220;
                pixels[at + 2] = 70;
            }
            x += 1;
        }
        y += 1;
    }
    pixels
}

/// A single 32-bit ICO image. Rows in its DIB run from bottom to top.
pub fn icon_file() -> Vec<u8> {
    let pixels = icon_bgra();
    let image_bytes = 40 + pixels.len() + ICON_SIZE * ICON_SIZE / 8;
    let mut out = vec![0, 0, 1, 0, 1, 0, 32, 32, 0, 0, 1, 0, 32, 0];
    out.extend_from_slice(&(image_bytes as u32).to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(ICON_SIZE as i32).to_le_bytes());
    out.extend_from_slice(&(ICON_SIZE as i32 * 2).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(pixels.len() as u32).to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    for row in pixels.chunks_exact(ICON_SIZE * 4).rev() {
        out.extend_from_slice(row);
    }
    out.resize(22 + image_bytes, 0);
    out
}
