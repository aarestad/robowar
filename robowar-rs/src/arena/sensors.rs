//! Sensor geometry: RANGE, RADAR, DOPPLER and NEAREST, following RoboWar 5's
//! `Range()`, inline radar code, `DOPPLER` and `NEAREST` (`MainWindow.frm`).
//! The arithmetic copies VB's: its trig tables, `Single` intermediates and
//! rounding, so robots see exactly the same numbers.

use super::vm::{PIO, TPI};

/// A robot's position, for sensor geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Body {
    pub x: i32,
    pub y: i32,
}

/// VB's `Sine` / `Cosine` tables: computed for 0–360 and repeated for
/// 361–720, so an angle above 360 uses the value 360 degrees lower.
fn table_angle(deg: i32) -> f64 {
    let d = if deg > 360 { deg - 360 } else { deg };
    f64::from(d) * PIO
}

pub(crate) fn sine(deg: i32) -> f64 {
    table_angle(deg).sin()
}

pub(crate) fn cosine(deg: i32) -> f64 {
    table_angle(deg).cos()
}

/// VB's `FixSquare(n)`: the integer part of the square root.
fn fix_sqrt(n: i32) -> i32 {
    f64::from(n).sqrt().trunc() as i32
}

/// A robot more than √91 pixels from the line of sight is not seen.
const LINE_OF_SIGHT_SQ: f32 = 91.0;

/// The robot `bodies[me]` sees along `angle` (AIM + LOOK, 0–720): the index
/// and distance of the closest robot near the line of sight.
///
/// `interrupt` selects VB's interrupt variant ("intrange"), which also counts
/// a robot at distance 0. Every robot is considered, dead ones included
/// (they wait off the arena); the caller filters by team and liveness.
pub fn range(bodies: &[Body], me: usize, angle: i32, interrupt: bool) -> Option<(usize, i32)> {
    let me_pos = bodies[me];
    let mut best: Option<(usize, i32)> = None;
    for (i, b) in bodies.iter().enumerate() {
        if i == me {
            continue;
        }
        let t = fix_sqrt((me_pos.x - b.x).pow(2) + (me_pos.y - b.y).pow(2));
        // VB holds these in Singles.
        let dx = (sine(angle) * f64::from(t) - f64::from(b.x) + f64::from(me_pos.x)) as f32;
        let dy = (f64::from(me_pos.y) - cosine(angle) * f64::from(t) - f64::from(b.y)) as f32;
        if dx * dx + dy * dy > LINE_OF_SIGHT_SQ {
            continue;
        }
        if t == 0 && !interrupt {
            continue;
        }
        if best.is_none_or(|(_, d)| t < d) {
            best = Some((i, t));
        }
    }
    best
}

/// RADAR: the distance to the nearest shot within 20 degrees of `angle`
/// (AIM + SCAN) from (x, y), or 0 if there is none.
pub fn radar(x: i32, y: i32, angle: i32, shots: impl IntoIterator<Item = (f64, f64)>) -> i32 {
    let mut best = 0;
    for (sx, sy) in shots {
        // VB truncates the shot position, like C, and keeps Singles.
        let tx = (x - sx.trunc() as i32) as f32;
        let ty = (y - sy.trunc() as i32) as f32;
        let mut theta = if tx != 0.0 {
            let back = if tx >= 0.0 { -180.0 } else { 0.0 };
            let t = 450.0 - TPI * f64::from(ty / -tx).atan() + back - f64::from(angle);
            t.abs().round_ties_even() as i32
        } else {
            (450 - 90 * (ty as i32).signum() - angle).abs()
        };
        if theta > 359 {
            theta -= 360;
        }
        if !(20..=340).contains(&theta) {
            let d = fix_sqrt((tx * tx + ty * ty) as i32);
            if d < best || best == 0 {
                best = d;
            }
        }
    }
    best
}

/// DOPPLER: the target's speed across the line from `me` to it, rounded
/// half-to-even.
pub fn doppler(me: Body, target: Body, speed_x: i32, speed_y: i32) -> i32 {
    let dx = me.x - target.x;
    let dy = me.y - target.y;
    let dist = f64::from(dy * dy + dx * dx).sqrt();
    (f64::from(speed_x * dy - dx * speed_y) / dist).round_ties_even() as i32
}

/// The index of the robot closest to `bodies[me]` (the first one on a tie).
/// Like VB, this includes dead robots.
pub fn nearest(bodies: &[Body], me: usize) -> Option<usize> {
    let m = bodies[me];
    bodies
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != me)
        .min_by_key(|&(i, b)| ((m.x - b.x).pow(2) + (m.y - b.y).pow(2), i))
        .map(|(i, _)| i)
}

/// NEAREST's value: the compass bearing from `me` to `target` minus AIM,
/// plus 360 if that is negative.
pub fn bearing(me: Body, target: Body, aim: i32) -> i32 {
    let compass = if target.y != me.y {
        let a = (TPI * (f64::from(me.x - target.x) / f64::from(target.y - me.y)).atan())
            .round_ties_even() as i32;
        if me.y > target.y { a } else { a + 180 }
    } else if me.x < target.x {
        90
    } else {
        270
    };
    let v = compass - aim;
    if v < 0 { v + 360 } else { v }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(x: i32, y: i32) -> Body {
        Body { x, y }
    }

    #[test]
    fn range_sees_along_the_compass_heading() {
        // Up is 0, right is 90, down is 180, left is 270.
        let bodies = [
            b(150, 150),
            b(150, 50),
            b(250, 150),
            b(150, 280),
            b(30, 150),
        ];
        assert_eq!(range(&bodies, 0, 0, false), Some((1, 100)));
        assert_eq!(range(&bodies, 0, 90, false), Some((2, 100)));
        assert_eq!(range(&bodies, 0, 180, false), Some((3, 130)));
        assert_eq!(range(&bodies, 0, 270, false), Some((4, 120)));
        assert_eq!(range(&bodies, 0, 45, false), None);
        // Angles above 360 wrap through VB's table.
        assert_eq!(range(&bodies, 0, 450, false), Some((2, 100)));
    }

    #[test]
    fn range_tolerates_about_9_pixels_off_the_line() {
        assert!(range(&[b(150, 150), b(159, 50)], 0, 0, false).is_some());
        assert!(range(&[b(150, 150), b(160, 50)], 0, 0, false).is_none());
    }

    #[test]
    fn range_picks_the_closest_and_keeps_the_first_on_a_tie() {
        let bodies = [b(150, 150), b(150, 20), b(150, 100), b(152, 100)];
        assert_eq!(range(&bodies, 0, 0, false), Some((2, 50)));
    }

    #[test]
    fn only_the_interrupt_variant_sees_distance_zero() {
        let bodies = [b(150, 150), b(150, 150)];
        assert_eq!(range(&bodies, 0, 0, false), None);
        assert_eq!(range(&bodies, 0, 0, true), Some((1, 0)));
    }

    #[test]
    fn radar_finds_shots_in_a_40_degree_cone() {
        // Shots straight up, slightly off, and well off the scan line.
        assert_eq!(radar(150, 150, 0, [(150.0, 100.0)]), 50);
        // The shot position truncates to (160, 100): √2600 = 50.99 -> 50.
        assert_eq!(radar(150, 150, 0, [(160.9, 100.5)]), 50);
        assert_eq!(radar(150, 150, 0, [(200.0, 100.0)]), 0);
        assert_eq!(radar(150, 150, 90, [(220.0, 150.0)]), 70);
        assert_eq!(radar(150, 150, 0, [(150.0, 30.0), (150.0, 120.0)]), 30);
        assert_eq!(radar(150, 150, 0, std::iter::empty()), 0);
    }

    #[test]
    fn doppler_measures_sideways_speed() {
        // Target straight up, moving right at 5: positive across the line.
        assert_eq!(doppler(b(150, 150), b(150, 50), 5, 0), 5);
        assert_eq!(doppler(b(150, 150), b(150, 50), -5, 0), -5);
        // Moving straight away: no doppler.
        assert_eq!(doppler(b(150, 150), b(150, 50), 0, -7), 0);
        // Diagonal: 10 * sin(45°) = 7.07.
        assert_eq!(doppler(b(150, 150), b(50, 50), 10, 0), 7);
    }

    #[test]
    fn nearest_and_bearing() {
        let bodies = [b(150, 150), b(250, 150), b(150, 100), b(100, 100)];
        assert_eq!(nearest(&bodies, 0), Some(2));
        assert_eq!(nearest(&[b(0, 0)], 0), None);
        let me = b(150, 150);
        assert_eq!(bearing(me, b(150, 100), 0), 0);
        assert_eq!(bearing(me, b(200, 100), 0), 45);
        assert_eq!(bearing(me, b(200, 150), 0), 90);
        assert_eq!(bearing(me, b(150, 200), 0), 180);
        assert_eq!(bearing(me, b(100, 150), 0), 270);
        assert_eq!(bearing(me, b(100, 100), 0), 315);
        // Relative to AIM, wrapped once.
        assert_eq!(bearing(me, b(200, 150), 90), 0);
        assert_eq!(bearing(me, b(150, 100), 90), 270);
    }
}
