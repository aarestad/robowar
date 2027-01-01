//! Drawing the arena with cairo, the way RoboWar 5's battle loop paints it
//! (`MainWindow.frm`, the shot manager and robot painting in `Combat()`).

use std::path::Path;

use gtk::cairo;
use gtk4 as gtk;

use crate::arena::engine::Arena;
use crate::arena::robot::{Robot, SLOTS};
use crate::arena::shots::{Hit, ShotKind};
use crate::icon::{Icon, decode_ico};

/// The arena is 300 × 300 pixels.
pub const ARENA_SIZE: f64 = 300.0;
/// A robot without a usable icon is drawn as a disc; small enough that the
/// 10-pixel turret shows.
const ROBOT_RADIUS: f64 = 8.0;
/// Robot icons are 32 × 32, centred on the robot.
const ICON_SIZE: f64 = 32.0;
const HALF_ICON: f64 = ICON_SIZE / 2.0;
/// The death animation: the icon's quarters fly apart 1 pixel a chronon
/// for this many chronons (VB's `DeathAnimation`, while `RobotAlive` > 237).
const DEATH_FRAMES: i32 = 17;

type Rgb = (f64, f64, f64);

const BACKGROUND: Rgb = (1.0, 1.0, 1.0);
const BLACK: Rgb = (0.0, 0.0, 0.0);
const RED: Rgb = (1.0, 0.0, 0.0);
const GREEN: Rgb = (0.0, 0.8, 0.0);
const BLUE: Rgb = (0.0, 0.0, 1.0);
const GRAY: Rgb = (0.5, 0.5, 0.5);
const BLAST_FILL: Rgb = (0.635, 0.631, 0.631);
const MEGANUKE_FILL: Rgb = (1.0, 0.753, 1.0);
const MEGANUKE_RING: Rgb = (1.0, 0.5, 1.0);

/// Disc colours for robots whose icons can't be loaded.
const ROBOT_COLOURS: [Rgb; 6] = [
    (0.85, 0.2, 0.2),
    (0.2, 0.45, 0.9),
    (0.15, 0.7, 0.25),
    (0.9, 0.7, 0.1),
    (0.7, 0.25, 0.8),
    (0.1, 0.7, 0.75),
];

fn set(cr: &cairo::Context, (r, g, b): Rgb) {
    cr.set_source_rgb(r, g, b);
}

fn circle(cr: &cairo::Context, x: f64, y: f64, radius: f64, fill: Option<Rgb>, line: Rgb) {
    cr.new_sub_path();
    cr.arc(x, y, radius, 0.0, std::f64::consts::TAU);
    if let Some(f) = fill {
        set(cr, f);
        let _ = cr.fill_preserve();
    }
    set(cr, line);
    let _ = cr.stroke();
}

fn line(cr: &cairo::Context, (x1, y1): (f64, f64), (x2, y2): (f64, f64), colour: Rgb) {
    cr.move_to(x1, y1);
    cr.line_to(x2, y2);
    set(cr, colour);
    let _ = cr.stroke();
}

/// A robot's ten icons, ready to paint; `None` where neither the robot nor
/// the bundled fallback has a usable one.
#[derive(Clone, Default)]
pub struct RobotIcons(pub [Option<cairo::ImageSurface>; SLOTS]);

impl RobotIcons {
    /// The robot's own icons, with RoboWar 5's fallbacks for the ones it
    /// lacks (`MasterIconHandler`): `n#0.ico` and `n#1.ico` for robot `n`'s
    /// standard and shield icons, `NoIcon#c.ico` for icons 2–9.
    pub fn load(robot: &Robot, slot: usize, icons_dir: &Path) -> Self {
        let n = slot % 6 + 1;
        Self(std::array::from_fn(|c| {
            let own = robot.icons[c].as_deref().and_then(|b| decode_ico(b).ok());
            let fallback = || {
                let name = match c {
                    0 | 1 => format!("{n}#{c}.ico"),
                    _ => format!("NoIcon#{c}.ico"),
                };
                std::fs::read(icons_dir.join(name))
                    .ok()
                    .and_then(|b| decode_ico(&b).ok())
            };
            own.or_else(fallback).and_then(|icon| surface(&icon).ok())
        }))
    }

    pub fn get(&self, slot: u8) -> Option<&cairo::ImageSurface> {
        self.0.get(usize::from(slot))?.as_ref()
    }
}

/// An icon as a cairo image (premultiplied ARGB).
pub fn surface(icon: &Icon) -> Result<cairo::ImageSurface, cairo::Error> {
    let mut surface =
        cairo::ImageSurface::create(cairo::Format::ARgb32, icon.width as i32, icon.height as i32)?;
    let stride = surface.stride() as usize;
    {
        let mut data = surface.data().map_err(|_| cairo::Error::SurfaceFinished)?;
        for y in 0..icon.height {
            for x in 0..icon.width {
                let p = icon.pixel(x, y);
                let a = p >> 24;
                let pre = |shift: u32| ((p >> shift) & 0xFF) * a / 255;
                let argb = (a << 24) | (pre(16) << 16) | (pre(8) << 8) | pre(0);
                let at = y * stride + 4 * x;
                data[at..at + 4].copy_from_slice(&argb.to_ne_bytes());
            }
        }
    }
    surface.mark_dirty();
    Ok(surface)
}

/// Paints the `w` × `h` part of `icon` at (`sx`, `sy`) with its top left at
/// (`x`, `y`), keeping the pixels sharp when scaled.
fn paint_icon(
    cr: &cairo::Context,
    icon: &cairo::ImageSurface,
    (x, y): (f64, f64),
    (sx, sy, w, h): (f64, f64, f64, f64),
) {
    cr.save().ok();
    cr.rectangle(x, y, w, h);
    cr.clip();
    if cr.set_source_surface(icon, x - sx, y - sy).is_ok() {
        cr.source().set_filter(cairo::Filter::Nearest);
        let _ = cr.paint();
    }
    cr.restore().ok();
}

/// Draws a robot icon, `size` pixels square, centred in a `width` ×
/// `height` area (the roster's thumbnails).
pub fn draw_thumbnail(cr: &cairo::Context, icon: &cairo::ImageSurface, width: i32, height: i32) {
    let scale = f64::from(width.min(height)) / ICON_SIZE;
    cr.translate(
        (f64::from(width) - ICON_SIZE * scale) / 2.0,
        (f64::from(height) - ICON_SIZE * scale) / 2.0,
    );
    cr.scale(scale, scale);
    paint_icon(cr, icon, (0.0, 0.0), (0.0, 0.0, ICON_SIZE, ICON_SIZE));
}

/// Draws the arena into a `width` × `height` area, scaled to fit. `icons`
/// holds each robot's icons, in arena order.
/// The arena point under (`x`, `y`) in a `width` by `height` view drawn by
/// `draw` (which centres the arena and scales it to fit).
pub fn to_arena(width: i32, height: i32, x: f64, y: f64) -> (f64, f64) {
    let size = f64::from(width.min(height)).max(1.0);
    let scale = size / ARENA_SIZE;
    (
        (x - (f64::from(width) - size) / 2.0) / scale,
        (y - (f64::from(height) - size) / 2.0) / scale,
    )
}

pub fn draw(cr: &cairo::Context, arena: &Arena, icons: &[RobotIcons], width: i32, height: i32) {
    let size = f64::from(width.min(height));
    let scale = size / ARENA_SIZE;
    cr.save().ok();
    cr.translate(
        (f64::from(width) - size) / 2.0,
        (f64::from(height) - size) / 2.0,
    );
    cr.scale(scale, scale);
    cr.rectangle(0.0, 0.0, ARENA_SIZE, ARENA_SIZE);
    set(cr, BACKGROUND);
    let _ = cr.fill_preserve();
    cr.set_line_width(1.0);
    set(cr, BLACK);
    let _ = cr.stroke();
    cr.rectangle(0.0, 0.0, ARENA_SIZE, ARENA_SIZE);
    cr.clip();

    draw_shots(cr, arena);
    draw_robots(cr, arena, icons);
    draw_deaths(cr, arena, icons);
    cr.restore().ok();
}

fn draw_shots(cr: &cairo::Context, arena: &Arena) {
    cr.set_line_width(1.0);
    for shot in arena.shots.iter() {
        let (x, y) = (f64::from(shot.x), f64::from(shot.y));
        let age = f64::from(arena.chronon - shot.fire_time);
        let heading = f64::from(shot.angle).to_radians();
        let ahead = |len: f64| (x + len * heading.sin(), y - len * heading.cos());
        match shot.kind {
            ShotKind::Missile => line(cr, (x, y), ahead(5.0), BLACK),
            ShotKind::Bullet | ShotKind::ExplosiveBullet => {
                circle(cr, x, y, 1.0, Some(BLACK), BLACK);
            }
            ShotKind::Hellbore => circle(cr, x, y, 4.0, Some(GRAY), BLACK),
            ShotKind::Stunner => {
                line(cr, (x - 2.0, y - 2.0), (x + 3.0, y + 3.0), BLACK);
                line(cr, (x + 2.0, y - 2.0), (x - 3.0, y + 3.0), BLACK);
            }
            ShotKind::Detonation => {
                circle(cr, x, y, (12.0 * age).max(1.0), Some(BLAST_FILL), GRAY);
            }
            ShotKind::TacNuke => circle(cr, x, y, (5.0 * age).max(1.0), Some(BLAST_FILL), GRAY),
            ShotKind::MegaNuke => {
                circle(
                    cr,
                    x,
                    y,
                    (5.0 * age).max(1.0),
                    Some(MEGANUKE_FILL),
                    MEGANUKE_RING,
                );
            }
            ShotKind::Mine => {
                circle(cr, x, y, 4.0, None, BLACK);
                circle(cr, x, y, 2.0, Some(BLACK), BLACK);
            }
            ShotKind::Drone => {
                cr.rectangle(x - 2.5, y - 2.5, 5.0, 5.0);
                set(cr, BLACK);
                let _ = cr.fill();
            }
            ShotKind::Laser => {
                if let Some(from) = shot.shooter.and_then(|s| arena.robots.get(s)) {
                    let r = &from.registers;
                    let tip = (
                        f64::from(r.x) + 10.0 * heading.sin(),
                        f64::from(r.y) - 10.0 * heading.cos(),
                    );
                    line(cr, tip, (x, y), BLUE);
                }
                circle(cr, x, y, 4.0, Some(BLUE), BLUE);
            }
            ShotKind::Hit(Hit::Stun(_)) => circle(cr, x, y, 4.0, Some(GREEN), GREEN),
            ShotKind::Hit(_) => circle(cr, x, y, 4.0, Some(RED), RED),
            ShotKind::Gone => {}
        }
    }
}

fn draw_robots(cr: &cairo::Context, arena: &Arena, icons: &[RobotIcons]) {
    for (i, robot) in arena.robots.iter().enumerate() {
        if !robot.alive {
            continue;
        }
        let r = &robot.registers;
        let (x, y) = (f64::from(r.x), f64::from(r.y));
        match icons.get(i).and_then(|set| set.get(robot.icon.shown)) {
            Some(icon) => paint_icon(
                cr,
                icon,
                (x - HALF_ICON, y - HALF_ICON),
                (0.0, 0.0, ICON_SIZE, ICON_SIZE),
            ),
            None => draw_disc(cr, i, x, y, r.shield > 0),
        }
        cr.set_line_width(1.0);
        let tip = (f64::from(r.turret_x), f64::from(r.turret_y));
        match robot.hardware.turret {
            1 => line(cr, (x, y), tip, BLACK),
            2 => circle(cr, tip.0, tip.1, 1.0, None, BLACK),
            _ => {}
        }
    }
}

/// The death animation: the robot's last icon breaks into quarters that
/// fly apart from where it died, starting the chronon it dies.
fn draw_deaths(cr: &cairo::Context, arena: &Arena, icons: &[RobotIcons]) {
    for (i, robot) in arena.robots.iter().enumerate() {
        let Some(death) = robot.death.as_ref().filter(|_| !robot.alive) else {
            continue;
        };
        let d = arena.chronon - death.chronon - 1;
        if !(0..=DEATH_FRAMES).contains(&d) {
            continue;
        }
        let Some(icon) = icons.get(i).and_then(|set| set.get(robot.icon.shown)) else {
            continue;
        };
        let (x, y) = (f64::from(death.at.0), f64::from(death.at.1));
        let (d, h) = (f64::from(d), HALF_ICON);
        for (to, from) in [
            ((x - d - h, y - d - h), (0.0, 0.0)),
            ((x + d, y - d - h), (h, 0.0)),
            ((x + d, y + d), (h, h)),
            ((x - d - h, y + d), (0.0, h)),
        ] {
            paint_icon(cr, icon, to, (from.0, from.1, h, h));
        }
    }
}

/// A numbered disc, for a robot whose icon can't be loaded.
fn draw_disc(cr: &cairo::Context, i: usize, x: f64, y: f64, shield: bool) {
    let colour = ROBOT_COLOURS[i % ROBOT_COLOURS.len()];
    cr.set_line_width(1.5);
    circle(cr, x, y, ROBOT_RADIUS, Some(colour), BLACK);
    if shield {
        cr.set_line_width(1.0);
        circle(cr, x, y, ROBOT_RADIUS + 2.0, None, (0.3, 0.6, 1.0));
    }
    // The robot's slot number.
    set(cr, (1.0, 1.0, 1.0));
    cr.set_font_size(9.0);
    let label = (i + 1).to_string();
    if let Ok(ext) = cr.text_extents(&label) {
        cr.move_to(
            x - ext.width() / 2.0 - ext.x_bearing(),
            y + ext.height() / 2.0,
        );
        let _ = cr.show_text(&label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_points_map_back_to_the_arena() {
        // A square view: just the scale.
        assert_eq!(to_arena(600, 600, 300.0, 150.0), (150.0, 75.0));
        // A wide view centres the arena, leaving 100 pixels each side.
        assert_eq!(to_arena(500, 300, 100.0, 0.0), (0.0, 0.0));
        assert_eq!(to_arena(500, 300, 400.0, 300.0), (300.0, 300.0));
    }
}
