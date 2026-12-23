//! Drawing the arena with cairo, the way RoboWar 5's battle loop paints it
//! (`MainWindow.frm`, the shot manager and robot painting in `Combat()`).

use gtk::cairo;
use gtk4 as gtk;

use crate::arena::engine::Arena;
use crate::arena::shots::{Hit, ShotKind};

/// The arena is 300 × 300 pixels.
pub const ARENA_SIZE: f64 = 300.0;
/// Robots are drawn as discs for now (VB draws 32 × 32 icons); small
/// enough that the 10-pixel turret shows.
const ROBOT_RADIUS: f64 = 8.0;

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

/// Stand-in robot colours until robot icons are drawn.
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

/// Draws the arena into a `width` × `height` area, scaled to fit.
pub fn draw(cr: &cairo::Context, arena: &Arena, width: i32, height: i32) {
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
    draw_robots(cr, arena);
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

fn draw_robots(cr: &cairo::Context, arena: &Arena) {
    for (i, robot) in arena.robots.iter().enumerate() {
        if !robot.alive {
            continue;
        }
        let r = &robot.registers;
        let (x, y) = (f64::from(r.x), f64::from(r.y));
        let colour = ROBOT_COLOURS[i % ROBOT_COLOURS.len()];
        cr.set_line_width(1.5);
        circle(cr, x, y, ROBOT_RADIUS, Some(colour), BLACK);
        // The shield, as a ring.
        if r.shield > 0 {
            cr.set_line_width(1.0);
            circle(cr, x, y, ROBOT_RADIUS + 2.0, None, (0.3, 0.6, 1.0));
        }
        cr.set_line_width(1.0);
        let tip = (f64::from(r.turret_x), f64::from(r.turret_y));
        match robot.hardware.turret {
            1 => line(cr, (x, y), tip, BLACK),
            2 => circle(cr, tip.0, tip.1, 1.0, None, BLACK),
            _ => {}
        }
        // The robot's slot number, until icons are drawn.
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
}
