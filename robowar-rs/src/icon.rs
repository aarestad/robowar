//! Decoding the Windows `.ico` images RoboWar 5 robots carry (32 × 32,
//! usually 8- or 24-bit, with a 1-bit transparency mask).

use std::io::{Error, ErrorKind};

/// A decoded icon: `width` × `height` pixels, top row first, as
/// non-premultiplied `0xAARRGGBB`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Icon {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

impl Icon {
    pub fn pixel(&self, x: usize, y: usize) -> u32 {
        self.pixels[y * self.width + x]
    }
}

fn invalid(msg: &str) -> Error {
    Error::new(ErrorKind::InvalidData, format!("Bad icon: {msg}"))
}

fn u16_at(b: &[u8], at: usize) -> Result<u16, Error> {
    b.get(at..at + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| invalid("truncated"))
}

fn u32_at(b: &[u8], at: usize) -> Result<u32, Error> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| invalid("truncated"))
}

/// Bytes in one bitmap row of `width` pixels at `bpp` bits, padded to 4.
fn row_len(width: usize, bpp: usize) -> usize {
    (width * bpp).div_ceil(32) * 4
}

/// Decodes the largest, deepest image in an `.ico` file.
pub fn decode_ico(bytes: &[u8]) -> Result<Icon, Error> {
    if u16_at(bytes, 0)? != 0 || u16_at(bytes, 2)? != 1 {
        return Err(invalid("not an icon file"));
    }
    let count = usize::from(u16_at(bytes, 4)?);
    let mut best: Option<(usize, usize, usize)> = None; // (area, bpp, offset)
    for e in 0..count {
        let entry = 6 + 16 * e;
        let side = |b: u8| if b == 0 { 256 } else { usize::from(b) };
        let w = side(*bytes.get(entry).ok_or_else(|| invalid("truncated"))?);
        let h = side(*bytes.get(entry + 1).ok_or_else(|| invalid("truncated"))?);
        let bpp = usize::from(u16_at(bytes, entry + 6)?);
        let offset = u32_at(bytes, entry + 12)? as usize;
        if best.is_none_or(|(a, b, _)| (w * h, bpp) > (a, b)) {
            best = Some((w * h, bpp, offset));
        }
    }
    let (_, _, offset) = best.ok_or_else(|| invalid("no images"))?;
    decode_dib(bytes.get(offset..).ok_or_else(|| invalid("bad offset"))?)
}

/// Decodes an icon image stored as a BMP (DIB) with an AND mask: the
/// header's height counts both bitmaps.
fn decode_dib(b: &[u8]) -> Result<Icon, Error> {
    if b.starts_with(b"\x89PNG") {
        return Err(invalid("PNG icons are not supported"));
    }
    let header_len = u32_at(b, 0)? as usize;
    let width = u32_at(b, 4)? as i32;
    let height = u32_at(b, 8)? as i32 / 2;
    let bpp = usize::from(u16_at(b, 14)?);
    let compression = u32_at(b, 16)?;
    let colours_used = u32_at(b, 32)? as usize;
    if width <= 0 || height <= 0 || width > 256 || height > 256 {
        return Err(invalid("bad size"));
    }
    if compression != 0 {
        return Err(invalid("compressed bitmaps are not supported"));
    }
    let (width, height) = (width as usize, height as usize);

    // A colour table may follow the header even at 24 and 32 bits (many
    // RoboWar icons have a one-entry table there), so `colours_used` counts
    // at every depth.
    let palette_len = match bpp {
        1 | 4 | 8 if colours_used == 0 => 1 << bpp,
        1 | 4 | 8 | 24 | 32 => colours_used,
        _ => return Err(invalid("unsupported colour depth")),
    };
    let palette_at = header_len;
    let palette: Vec<u32> = (0..palette_len)
        .map(|i| u32_at(b, palette_at + 4 * i).map(|bgrx| bgrx & 0x00FF_FFFF))
        .collect::<Result<_, _>>()?;

    let xor_at = palette_at + 4 * palette_len;
    let xor_row = row_len(width, bpp);
    let and_at = xor_at + xor_row * height;
    let and_row = row_len(width, 1);
    // Some icons leave the AND mask out; treat them as opaque.
    let has_mask = b.len() >= and_at + and_row * height;
    if b.len() < and_at {
        return Err(invalid("truncated"));
    }

    let mut pixels = vec![0u32; width * height];
    let mut any_alpha = false;
    for y in 0..height {
        // Rows are stored bottom-up.
        let row = &b[xor_at + (height - 1 - y) * xor_row..][..xor_row];
        for x in 0..width {
            let (rgb, alpha) = match bpp {
                24 => {
                    let p = &row[3 * x..3 * x + 3];
                    (u32::from_le_bytes([p[0], p[1], p[2], 0]), 0xFF)
                }
                32 => {
                    let p = &row[4 * x..4 * x + 4];
                    any_alpha |= p[3] != 0;
                    (u32::from_le_bytes([p[0], p[1], p[2], 0]), u32::from(p[3]))
                }
                _ => {
                    let bit = x * bpp;
                    let byte = row[bit / 8];
                    let shift = 8 - bpp - bit % 8;
                    let index = usize::from((byte >> shift) & ((1 << bpp) - 1) as u8);
                    (*palette.get(index).unwrap_or(&0), 0xFF)
                }
            };
            pixels[y * width + x] = (alpha << 24) | rgb;
        }
    }
    // A 32-bit icon whose alpha is all zero relies on the mask instead.
    if bpp == 32 && !any_alpha {
        for p in &mut pixels {
            *p |= 0xFF00_0000;
        }
    }
    if has_mask && !(bpp == 32 && any_alpha) {
        for y in 0..height {
            let row = &b[and_at + (height - 1 - y) * and_row..][..and_row];
            for x in 0..width {
                if row[x / 8] & (0x80 >> (x % 8)) != 0 {
                    pixels[y * width + x] = 0;
                }
            }
        }
    }
    Ok(Icon {
        width,
        height,
        pixels,
    })
}

/// The size of a robot icon.
pub const ICON_SIZE: usize = 32;

/// Encodes an icon as a 24-bit `.ico` file with a transparency mask (as
/// RoboWar 5's Icon Factory writes them). Pixels less than half opaque
/// become transparent.
pub fn encode_ico(icon: &Icon) -> Vec<u8> {
    let (w, h) = (icon.width, icon.height);
    let xor_row = row_len(w, 24);
    let and_row = row_len(w, 1);
    let image_len = 40 + (xor_row + and_row) * h;
    let mut b = Vec::with_capacity(22 + image_len);
    b.extend([0, 0, 1, 0, 1, 0]);
    // 256 is stored as 0 in the directory.
    b.extend([w as u8, h as u8, 0, 0, 1, 0, 24, 0]);
    b.extend((image_len as u32).to_le_bytes());
    b.extend(22u32.to_le_bytes());
    b.extend(40u32.to_le_bytes());
    b.extend((w as i32).to_le_bytes());
    b.extend((2 * h as i32).to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(24u16.to_le_bytes());
    b.extend(0u32.to_le_bytes());
    b.extend((((xor_row + and_row) * h) as u32).to_le_bytes());
    b.extend([0u8; 16]);
    let opaque = |p: u32| p >> 24 >= 0x80;
    for y in (0..h).rev() {
        let start = b.len();
        for x in 0..w {
            let p = icon.pixel(x, y);
            // Transparent pixels are black in the image, as Windows expects.
            let p = if opaque(p) { p } else { 0 };
            b.extend([p as u8, (p >> 8) as u8, (p >> 16) as u8]);
        }
        b.resize(start + xor_row, 0);
    }
    for y in (0..h).rev() {
        let mut row = vec![0u8; and_row];
        for x in 0..w {
            if !opaque(icon.pixel(x, y)) {
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        b.extend(row);
    }
    b
}

/// Makes a robot icon from an image (`0xAARRGGBB` pixels, top row first):
/// scaled down to fit 32 × 32 if it is bigger, centred, the rest
/// transparent. An image with no transparency gets RoboWar 5's: white
/// reaching in from the edges is see-through.
pub fn icon_from_image(width: usize, height: usize, pixels: &[u32]) -> Icon {
    let scale = (width.max(height) as f64 / ICON_SIZE as f64).max(1.0);
    let (sw, sh) = (
        ((width as f64 / scale).round() as usize).clamp(1, ICON_SIZE),
        ((height as f64 / scale).round() as usize).clamp(1, ICON_SIZE),
    );
    let (ox, oy) = ((ICON_SIZE - sw) / 2, (ICON_SIZE - sh) / 2);
    let mut out = vec![0u32; ICON_SIZE * ICON_SIZE];
    for y in 0..sh {
        for x in 0..sw {
            let src_x = ((x as f64 + 0.5) * scale) as usize;
            let src_y = ((y as f64 + 0.5) * scale) as usize;
            let p = pixels[src_y.min(height - 1) * width + src_x.min(width - 1)];
            out[(y + oy) * ICON_SIZE + x + ox] = p;
        }
    }
    let mut icon = Icon {
        width: ICON_SIZE,
        height: ICON_SIZE,
        pixels: out,
    };
    if pixels.iter().all(|p| p >> 24 == 0xFF) {
        clear_white_edges(&mut icon);
    }
    icon
}

/// VB's `WriteIco`: in each row, white pixels in from the left and right
/// edges become transparent; then in each column, white or already
/// transparent pixels in from the top and bottom do. (The padding round a
/// small image counts as white.)
fn clear_white_edges(icon: &mut Icon) {
    const WHITE: u32 = 0xFFFF_FFFF;
    let (w, h) = (icon.width, icon.height);
    let mut clear = vec![false; w * h];
    let white = |icon: &Icon, x: usize, y: usize| matches!(icon.pixel(x, y), WHITE | 0);
    for y in 0..h {
        for x in 0..w {
            if !white(icon, x, y) {
                break;
            }
            clear[y * w + x] = true;
        }
        for x in (0..w).rev() {
            if !white(icon, x, y) {
                break;
            }
            clear[y * w + x] = true;
        }
    }
    for x in 0..w {
        for y in 0..h {
            if !(white(icon, x, y) || clear[y * w + x]) {
                break;
            }
            clear[y * w + x] = true;
        }
        for y in (0..h).rev() {
            if !(white(icon, x, y) || clear[y * w + x]) {
                break;
            }
            clear[y * w + x] = true;
        }
    }
    for (p, c) in icon.pixels.iter_mut().zip(clear) {
        if c {
            *p = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::robot::read_robot_file;
    use std::path::PathBuf;

    fn resources() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources")
    }

    /// A 2 × 2, 8-bit icon: palette red, green; the top-right pixel masked.
    fn tiny_icon() -> Vec<u8> {
        let mut b = vec![0, 0, 1, 0, 1, 0];
        b.extend([2, 2, 0, 0, 1, 0, 8, 0]);
        let image_len: u32 = 40 + 256 * 4 + 2 * 4 + 2 * 4;
        b.extend(image_len.to_le_bytes());
        b.extend(22u32.to_le_bytes());
        b.extend(40u32.to_le_bytes());
        b.extend(2i32.to_le_bytes());
        b.extend(4i32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(8u16.to_le_bytes());
        b.extend([0u8; 24]);
        let mut palette = vec![0u8; 256 * 4];
        palette[..4].copy_from_slice(&[0, 0, 255, 0]); // 0: red (BGRX)
        palette[4..8].copy_from_slice(&[0, 255, 0, 0]); // 1: green
        b.extend(palette);
        // XOR, bottom row first: bottom = [1, 1], top = [0, 1].
        b.extend([1, 1, 0, 0, 0, 1, 0, 0]);
        // AND, bottom row first: bottom clear, top-right set.
        b.extend([0, 0, 0, 0, 0x40, 0, 0, 0]);
        b
    }

    #[test]
    fn decodes_palette_rows_bottom_up_with_the_mask() {
        let icon = decode_ico(&tiny_icon()).unwrap();
        assert_eq!((icon.width, icon.height), (2, 2));
        assert_eq!(icon.pixel(0, 0), 0xFFFF_0000);
        assert_eq!(icon.pixel(1, 0), 0);
        assert_eq!(icon.pixel(0, 1), 0xFF00_FF00);
        assert_eq!(icon.pixel(1, 1), 0xFF00_FF00);
    }

    #[test]
    fn rejects_garbage() {
        assert!(decode_ico(b"not an icon").is_err());
        assert!(decode_ico(&[0, 0, 1, 0, 0, 0]).is_err());
        let mut short = tiny_icon();
        short.truncate(100);
        assert!(decode_ico(&short).is_err());
    }

    #[test]
    fn every_bundled_and_sample_icon_decodes() {
        let mut count = 0;
        for entry in std::fs::read_dir(resources().join("icons")).unwrap() {
            let path = entry.unwrap().path();
            let icon = decode_ico(&std::fs::read(&path).unwrap())
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert_eq!((icon.width, icon.height), (32, 32), "{}", path.display());
            count += 1;
        }
        for entry in std::fs::read_dir(resources().join("robots")).unwrap() {
            let robot = read_robot_file(&entry.unwrap().path()).unwrap();
            for bytes in robot.icons.iter().flatten() {
                let icon = decode_ico(bytes).unwrap_or_else(|e| panic!("{}: {e}", robot.name));
                assert_eq!((icon.width, icon.height), (32, 32), "{}", robot.name);
                count += 1;
            }
        }
        assert!(count > 100);
    }

    #[test]
    fn a_colour_table_before_24_bit_pixels_is_skipped() {
        // Dialectix's icons are 24-bit with a one-entry colour table: the
        // mask must end exactly at the end of the image, and the corners are
        // transparent.
        let robot = read_robot_file(&resources().join("robots/Dialectix.RWR")).unwrap();
        let icon = decode_ico(robot.icons[0].as_ref().unwrap()).unwrap();
        for (x, y) in [(0, 0), (31, 0), (0, 31), (31, 31)] {
            assert_eq!(icon.pixel(x, y) >> 24, 0, "({x}, {y})");
        }
        assert!(icon.pixels.iter().any(|p| p >> 24 == 0xFF));
    }

    #[test]
    fn encoded_icons_decode_to_the_same_pixels() {
        let mut pixels = vec![0u32; 32 * 32];
        for (i, p) in pixels.iter_mut().enumerate() {
            *p = if i % 7 == 0 {
                0
            } else {
                0xFF00_0000 | ((i as u32).wrapping_mul(2654435761) & 0xFF_FFFF)
            };
        }
        let icon = Icon {
            width: 32,
            height: 32,
            pixels,
        };
        let bytes = encode_ico(&icon);
        assert_eq!(bytes.len(), 22 + 40 + 32 * 32 * 3 + 32 * 4);
        assert_eq!(decode_ico(&bytes).unwrap(), icon);
    }

    #[test]
    fn sample_icons_survive_a_round_trip() {
        let robot = read_robot_file(&resources().join("robots/Vortex v2.2.RWR")).unwrap();
        for bytes in robot.icons.iter().flatten() {
            let icon = decode_ico(bytes).unwrap();
            let opaque_or_clear: Vec<u32> = icon
                .pixels
                .iter()
                .map(|&p| if p >> 24 >= 0x80 { p | 0xFF00_0000 } else { 0 })
                .collect();
            let again = decode_ico(&encode_ico(&icon)).unwrap();
            assert_eq!(again.pixels, opaque_or_clear);
        }
    }

    #[test]
    fn images_become_32_by_32_with_white_edges_cleared() {
        const W: u32 = 0xFFFF_FFFF;
        const R: u32 = 0xFFFF_0000;
        // 4 × 2: white, red, white, white / white, white, red, white.
        let icon = icon_from_image(4, 2, &[W, R, W, W, W, W, R, W]);
        assert_eq!((icon.width, icon.height), (32, 32));
        // Centred at (14, 15); everything else transparent.
        let row = |y: usize| -> Vec<u32> { (14..18).map(|x| icon.pixel(x, y)).collect() };
        assert_eq!(row(15), [0, R, 0, 0]);
        assert_eq!(row(16), [0, 0, R, 0]);
        assert_eq!(icon.pixels.iter().filter(|&&p| p != 0).count(), 2);
        // White enclosed by colour stays.
        let mut ring = vec![R; 9];
        ring[4] = W;
        let icon = icon_from_image(3, 3, &ring);
        assert_eq!(icon.pixel(15, 15), W);
        // A big image is scaled down to fit.
        let big = vec![R; 64 * 48];
        let icon = icon_from_image(64, 48, &big);
        assert_eq!(icon.pixels.iter().filter(|&&p| p == R).count(), 32 * 24);
        // An image with its own transparency keeps its white.
        let icon = icon_from_image(2, 1, &[W, 0]);
        assert_eq!(icon.pixels.iter().filter(|&&p| p == W).count(), 1);
    }
}
