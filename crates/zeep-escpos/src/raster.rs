//! 1-bit monochrome raster bitmap packing for ESC/POS `GS v 0` (logos, QR fallback, non-ASCII text).

/// Pack a monochrome image (`pixels.len() >= width_px * height_px`, `true` = black dot)
/// into ESC/POS `GS v 0 m xL xH yL yH d1...dk` bytes.
pub fn encode_gs_v0(width_px: usize, height_px: usize, pixels: &[bool], mode: u8) -> Vec<u8> {
    if width_px == 0 || height_px == 0 {
        return Vec::new();
    }
    let width_bytes = (width_px + 7) / 8;
    let x_l = (width_bytes & 0xFF) as u8;
    let x_h = ((width_bytes >> 8) & 0xFF) as u8;
    let y_l = (height_px & 0xFF) as u8;
    let y_h = ((height_px >> 8) & 0xFF) as u8;

    let mut out = Vec::with_capacity(8 + width_bytes * height_px);
    out.extend_from_slice(&[0x1D, 0x76, 0x30, mode.min(3), x_l, x_h, y_l, y_h]);

    for y in 0..height_px {
        for bx in 0..width_bytes {
            let mut byte = 0u8;
            for bit in 0..8 {
                let x = bx * 8 + bit;
                if x < width_px {
                    let idx = y * width_px + x;
                    if pixels.get(idx).copied().unwrap_or(false) {
                        byte |= 1 << (7 - bit);
                    }
                }
            }
            out.push(byte);
        }
    }
    out
}

/// Generate a crisp test checkerboard bitmap (useful for validating raster print head alignment).
pub fn test_checkerboard(width_px: usize, height_px: usize, cell_px: usize) -> Vec<bool> {
    let cell = cell_px.max(1);
    let mut pixels = Vec::with_capacity(width_px * height_px);
    for y in 0..height_px {
        for x in 0..width_px {
            let dark = ((x / cell) + (y / cell)) % 2 == 0;
            pixels.push(dark);
        }
    }
    pixels
}
