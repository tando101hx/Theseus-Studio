//! Maintainer-requested visible identity. Upstream notices stay unchanged.

pub const WINDOW_TITLE: &str = "Theseus | GTA VI";

/// The product name shown to the player (overlay headers, message boxes).
pub const PRODUCT_NAME: &str = "Theseus Studio";

pub fn window_title_wide() -> &'static [u16] {
    static WORDS: std::sync::OnceLock<Vec<u16>> = std::sync::OnceLock::new();
    WORDS.get_or_init(|| WINDOW_TITLE.encode_utf16().chain([0]).collect())
}

pub const ICON_SIZE: usize = 32;

/// Theseus 2.2: the T mark (white rounded tile, black italic T), packed in
/// BGRA rows top to bottom, ready for a 32-bit DIB section. The T is a set
/// of slanted strokes so no font or bitmap file is needed at runtime.
pub fn icon_bgra() -> Vec<u8> {
    let n = ICON_SIZE;
    let mut pixels = vec![0u8; n * n * 4];
    // Tile: rounded square filling the icon, radius 22% of the side.
    let r = n as f32 * 0.22;
    let inside_tile = |x: f32, y: f32| -> bool {
        let (cx, cy) = (x + 0.5, y + 0.5);
        let dx = (cx - r).max(0.0).min(cx - (n as f32 - r)).max(0.0);
        let dy = (cy - r).max(0.0).min(cy - (n as f32 - r)).max(0.0);
        if cx < r || cx > n as f32 - r {
            return dx * dx + dy * dy <= r * r * 1.0 && !(cx < r && dy == 0.0) || dy == 0.0;
        }
        if cy < r || cy > n as f32 - r {
            return dx * dx + dy * dy <= r * r || dx == 0.0;
        }
        true
    };
    let _ = inside_tile;
    for y in 0..n {
        for x in 0..n {
            let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
            // Rounded square coverage: distance to the rounded-rect boundary.
            let half = n as f32 / 2.0;
            let qx = (cx - half).abs() - (half - r);
            let qy = (cy - half).abs() - (half - r);
            let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
            let tile = (0.5 - d).clamp(0.0, 1.0);
            // Slanted T: top bar and stem, leaning right, like the F9 mark.
            // Coordinates in units of the icon side.
            let u = cx / n as f32;
            let v = cy / n as f32;
            let lean = |v: f32| -> f32 { 0.5 - (v - 0.5) * 0.17 };
            let t_cover = {
                // top bar: v in [0.24, 0.38], u within centre ± 0.315 (slanted edges)
                let bar = if (0.24..0.38).contains(&v) {
                    let c = lean(v);
                    ((c + 0.315) - u).min(u - (c - 0.315)) * n as f32
                } else {
                    -1.0
                };
                // stem: v in [0.38, 0.78], half width 0.095
                let stem = if (0.38..0.78).contains(&v) {
                    let c = lean(v) - 0.315 + 0.095 + 0.0;
                    ((c + 0.095) - u).min(u - (c - 0.095)) * n as f32
                } else {
                    -1.0
                };
                bar.max(stem).clamp(0.0, 1.0)
            };
            let at = (y * n + x) * 4;
            // BGRA: white tile with black T; outside transparent.
            let ink = 1.0 - t_cover;
            let value = (11.0 + ink * (255.0 - 11.0)).round() as u8;
            pixels[at] = value;
            pixels[at + 1] = value;
            pixels[at + 2] = value;
            pixels[at + 3] = (tile * 255.0).round() as u8;
            let _ = t_cover;
        }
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

/// Theseus 2.2: sets the T mark as the window's icon (taskbar and Alt+Tab).
/// Safe to call on any thread and window; does nothing off Windows.
pub fn set_window_icon(hwnd: *mut std::ffi::c_void) {
    #[cfg(windows)]
    if !hwnd.is_null() {
        use windows::Win32::Graphics::Gdi::{CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS};
        use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, SendMessageW, ICONINFO, ICON_BIG, ICON_SMALL, WM_SETICON};
        use windows::Win32::Foundation::HWND;
        let n = ICON_SIZE;
        let pixels = icon_bgra();
        // SAFETY: a top-down 32-bit DIB section we own, plus a zeroed mask bitmap.
        unsafe {
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: n as i32,
                biHeight: -(n as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let Ok(colour) = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                return;
            };
            if bits.is_null() {
                let _ = DeleteObject(colour.into());
                return;
            }
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, pixels.len());
            let mask = CreateBitmap(n as i32, n as i32, 1, 1, None);
            if mask.0.is_null() {
                let _ = DeleteObject(colour.into());
                return;
            }
            let info = ICONINFO {
                fIcon: true.into(),
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: mask,
                hbmColor: colour,
            };
            if let Ok(icon) = CreateIconIndirect(&info) {
                let window = HWND(hwnd);
                SendMessageW(window, WM_SETICON, Some(windows::Win32::Foundation::WPARAM(ICON_BIG as usize)), Some(windows::Win32::Foundation::LPARAM(icon.0 as isize)));
                SendMessageW(window, WM_SETICON, Some(windows::Win32::Foundation::WPARAM(ICON_SMALL as usize)), Some(windows::Win32::Foundation::LPARAM(icon.0 as isize)));
            }
            let _ = DeleteObject(colour.into());
            let _ = DeleteObject(mask.into());
        }
    }
    #[cfg(not(windows))]
    let _ = hwnd;
}
