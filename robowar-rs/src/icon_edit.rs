//! Editing a robot icon pixel by pixel (the Icon Factory's pixel editor,
//! which the tutorial describes but RoboWar 5 never had). Pixels are
//! `0xAARRGGBB`; fully transparent is 0.

use crate::icon::{ICON_SIZE, Icon, decode_ico, encode_ico};

/// See-through.
pub const TRANSPARENT: u32 = 0;

/// The quick colours offered beside the colour chooser: the 16 colours of
/// the Windows palette RoboWar 5's icons were drawn in.
pub const PALETTE: [u32; 16] = [
    0xFF000000, 0xFF800000, 0xFF008000, 0xFF808000, 0xFF000080, 0xFF800080, 0xFF008080, 0xFFC0C0C0,
    0xFF808080, 0xFFFF0000, 0xFF00FF00, 0xFFFFFF00, 0xFF0000FF, 0xFFFF00FF, 0xFF00FFFF, 0xFFFFFFFF,
];

/// A 32 × 32 icon being edited, with its undo history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canvas {
    pixels: Vec<u32>,
    undo: Vec<Vec<u32>>,
    /// Whether a stroke is going on (its changes undo together).
    stroking: bool,
}

impl Default for Canvas {
    fn default() -> Self {
        Self::new()
    }
}

impl Canvas {
    /// An empty (transparent) canvas.
    pub fn new() -> Self {
        Self {
            pixels: vec![TRANSPARENT; ICON_SIZE * ICON_SIZE],
            undo: Vec::new(),
            stroking: false,
        }
    }

    /// A canvas holding the `.ico` in `bytes`, or an empty one if there is
    /// none or it won't decode. Icons that aren't 32 × 32 are fitted.
    pub fn from_ico(bytes: Option<&[u8]>) -> Self {
        let mut canvas = Self::new();
        if let Some(icon) = bytes.and_then(|b| decode_ico(b).ok()) {
            let icon = if (icon.width, icon.height) == (ICON_SIZE, ICON_SIZE) {
                icon
            } else {
                crate::icon::icon_from_image(icon.width, icon.height, &icon.pixels)
            };
            canvas.pixels = icon
                .pixels
                .iter()
                .map(|&p| {
                    if p >> 24 < 0x80 {
                        TRANSPARENT
                    } else {
                        p | 0xFF00_0000
                    }
                })
                .collect();
        }
        canvas
    }

    /// The icon, as the `.ico` bytes robots carry.
    pub fn to_ico(&self) -> Vec<u8> {
        encode_ico(&self.icon())
    }

    pub fn icon(&self) -> Icon {
        Icon {
            width: ICON_SIZE,
            height: ICON_SIZE,
            pixels: self.pixels.clone(),
        }
    }

    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    pub fn is_empty(&self) -> bool {
        self.pixels.iter().all(|&p| p == TRANSPARENT)
    }

    fn inside(x: i32, y: i32) -> bool {
        (0..ICON_SIZE as i32).contains(&x) && (0..ICON_SIZE as i32).contains(&y)
    }

    /// The colour at (`x`, `y`), or `None` outside the icon.
    pub fn pick(&self, x: i32, y: i32) -> Option<u32> {
        Self::inside(x, y).then(|| self.pixels[y as usize * ICON_SIZE + x as usize])
    }

    /// Remembers the icon for Undo (once per stroke).
    fn save(&mut self) {
        if !self.stroking {
            self.undo.push(self.pixels.clone());
        }
    }

    fn set(&mut self, x: i32, y: i32, colour: u32) -> bool {
        if !Self::inside(x, y) {
            return false;
        }
        let p = &mut self.pixels[y as usize * ICON_SIZE + x as usize];
        let changed = *p != colour;
        *p = colour;
        changed
    }

    /// Starts a stroke: the pixels painted until `end_stroke` undo as one.
    pub fn begin_stroke(&mut self) {
        self.save();
        self.stroking = true;
    }

    pub fn end_stroke(&mut self) {
        self.stroking = false;
        // A stroke that changed nothing leaves nothing to undo.
        if self.undo.last() == Some(&self.pixels) {
            self.undo.pop();
        }
    }

    /// Paints one pixel.
    pub fn paint(&mut self, x: i32, y: i32, colour: u32) -> bool {
        if self.pick(x, y).is_none_or(|p| p == colour) {
            return false;
        }
        self.save();
        self.set(x, y, colour)
    }

    /// Paints a line from `from` to `to`, so a quick drag leaves no gaps.
    pub fn line(&mut self, from: (i32, i32), to: (i32, i32), colour: u32) -> bool {
        self.save();
        let (mut x, mut y) = from;
        let (dx, dy) = ((to.0 - x).abs(), -(to.1 - y).abs());
        let (sx, sy) = ((to.0 - x).signum(), (to.1 - y).signum());
        let mut err = dx + dy;
        let mut changed = false;
        loop {
            changed |= self.set(x, y, colour);
            if (x, y) == to {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
        if !changed && !self.stroking {
            self.undo.pop();
        }
        changed
    }

    /// Fills the area of one colour around (`x`, `y`) with `colour`
    /// (pixels touching side by side, not corner to corner).
    pub fn fill(&mut self, x: i32, y: i32, colour: u32) -> bool {
        let Some(target) = self.pick(x, y) else {
            return false;
        };
        if target == colour {
            return false;
        }
        self.save();
        let mut stack = vec![(x, y)];
        while let Some((x, y)) = stack.pop() {
            if self.pick(x, y) != Some(target) {
                continue;
            }
            self.set(x, y, colour);
            stack.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
        }
        true
    }

    /// Mirrors the icon left to right.
    pub fn flip_horizontal(&mut self) {
        self.save();
        for row in self.pixels.chunks_mut(ICON_SIZE) {
            row.reverse();
        }
    }

    /// Mirrors the icon top to bottom.
    pub fn flip_vertical(&mut self) {
        self.save();
        let rows: Vec<Vec<u32>> = self
            .pixels
            .chunks(ICON_SIZE)
            .rev()
            .map(<[u32]>::to_vec)
            .collect();
        self.pixels = rows.concat();
    }

    /// Makes every pixel transparent.
    pub fn clear(&mut self) {
        if !self.is_empty() {
            self.save();
            self.pixels.fill(TRANSPARENT);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(pixels) => {
                self.pixels = pixels;
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: u32 = 0xFFFF0000;
    const BLUE: u32 = 0xFF0000FF;

    #[test]
    fn painting_and_undoing_pixels() {
        let mut c = Canvas::new();
        assert!(c.is_empty() && !c.can_undo());
        assert!(c.paint(3, 4, RED));
        assert_eq!(c.pick(3, 4), Some(RED));
        // Painting the same colour again changes nothing to undo.
        assert!(!c.paint(3, 4, RED));
        assert!(!c.paint(40, 4, RED));
        assert_eq!(c.pick(-1, 0), None);
        assert!(c.undo());
        assert!(c.is_empty() && !c.undo());
    }

    #[test]
    fn a_stroke_undoes_as_one() {
        let mut c = Canvas::new();
        c.begin_stroke();
        c.line((0, 0), (5, 0), RED);
        c.line((5, 0), (5, 5), RED);
        c.end_stroke();
        assert_eq!(c.pick(5, 5), Some(RED));
        assert!(c.undo());
        assert!(c.is_empty() && !c.can_undo());
        // A stroke that changes nothing leaves no undo step.
        c.begin_stroke();
        c.end_stroke();
        assert!(!c.can_undo());
    }

    #[test]
    fn lines_leave_no_gaps() {
        let mut c = Canvas::new();
        c.line((0, 0), (31, 10), RED);
        // Every column from 0 to 31 has a pixel of the line.
        for x in 0..32 {
            assert!((0..32).any(|y| c.pick(x, y) == Some(RED)), "column {x}");
        }
        assert_eq!(c.pick(0, 0), Some(RED));
        assert_eq!(c.pick(31, 10), Some(RED));
    }

    #[test]
    fn fill_stays_inside_lines() {
        let mut c = Canvas::new();
        // A box from (2, 2) to (6, 6); fill inside it.
        c.line((2, 2), (6, 2), RED);
        c.line((6, 2), (6, 6), RED);
        c.line((6, 6), (2, 6), RED);
        c.line((2, 6), (2, 2), RED);
        assert!(c.fill(4, 4, BLUE));
        assert_eq!(c.pick(4, 4), Some(BLUE));
        assert_eq!(c.pick(3, 5), Some(BLUE));
        assert_eq!(c.pick(2, 4), Some(RED));
        assert_eq!(c.pick(0, 0), Some(TRANSPARENT));
        assert_eq!(c.pixels().iter().filter(|&&p| p == BLUE).count(), 9);
        // Filling with the colour already there does nothing.
        assert!(!c.fill(4, 4, BLUE));
        // Undo takes the whole fill back.
        c.undo();
        assert_eq!(c.pick(4, 4), Some(TRANSPARENT));
    }

    #[test]
    fn flips_and_clear() {
        let mut c = Canvas::new();
        c.paint(0, 0, RED);
        c.flip_horizontal();
        assert_eq!(
            (c.pick(31, 0), c.pick(0, 0)),
            (Some(RED), Some(TRANSPARENT))
        );
        c.flip_vertical();
        assert_eq!(c.pick(31, 31), Some(RED));
        c.clear();
        assert!(c.is_empty());
        c.undo();
        assert_eq!(c.pick(31, 31), Some(RED));
    }

    #[test]
    fn icons_round_trip_through_ico() {
        let mut c = Canvas::new();
        c.paint(1, 2, RED);
        c.paint(30, 29, 0xFF123456);
        let again = Canvas::from_ico(Some(&c.to_ico()));
        assert_eq!(again.pixels(), c.pixels());
        // Nothing (or something that isn't an icon) gives an empty canvas.
        assert!(Canvas::from_ico(None).is_empty());
        assert!(Canvas::from_ico(Some(b"not an icon")).is_empty());
    }

    #[test]
    fn a_real_robot_icon_opens_as_it_looks() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/robots/Carne.RWR");
        let robot = crate::arena::read_robot_file(&path).unwrap();
        let bytes = robot.icons[0]
            .as_deref()
            .expect("Carne has a standard icon");
        let icon = decode_ico(bytes).unwrap();
        let c = Canvas::from_ico(Some(bytes));
        for (i, (&p, &q)) in icon.pixels.iter().zip(c.pixels()).enumerate() {
            let shown = if p >> 24 < 0x80 {
                TRANSPARENT
            } else {
                p | 0xFF00_0000
            };
            assert_eq!(q, shown, "pixel {i}");
        }
        assert!(!c.is_empty());
    }
}
