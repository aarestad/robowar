//! The Hardware Store's choices, their point costs and the robot classes
//! (RoboWar 5's `Hardware.frm`: the option labels, `Räkna` and
//! `DDrone_Click`). Robot files store the chosen values themselves (energy
//! 40, 60, 100 or 150, and so on), not option numbers.

use super::robot::RobotHardware;
use super::vm::Register;

/// Max Energy choices, cheapest first; each step costs 1 point.
pub const ENERGY: [i16; 4] = [40, 60, 100, 150];
/// Max Damage choices.
pub const DAMAGE: [i16; 4] = [30, 60, 100, 150];
/// Max Steady Shield choices.
pub const SHIELD: [i16; 4] = [0, 25, 50, 100];
/// Processor speed choices (instructions per chronon).
pub const PROCESSOR: [u8; 5] = [5, 10, 15, 30, 50];
/// Bullet types, by stored value: 0 rubber (free), 1 normal, 2 explosive.
pub const BULLETS: [&str; 3] = ["Rubber", "Normal", "Explosive"];
/// Turret shapes, by stored value.
pub const TURRETS: [&str; 3] = ["None", "Line", "Dot"];

/// Drones that are fitted but never used by the robot's code. VB stores 2
/// for these and still charges for them.
pub const DRONES_UNUSED: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    LittleLeaguer,
    Mortal,
    Titan,
    /// More than the store sells (VB's "Australian Ruler").
    AustralianRuler,
}

impl Class {
    pub fn label(self) -> &'static str {
        match self {
            Class::LittleLeaguer => "Little Leaguer",
            Class::Mortal => "Mortal",
            Class::Titan => "Titan",
            Class::AustralianRuler => "Australian Ruler",
        }
    }
}

/// A robot's hardware points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Points {
    Total(u32),
    /// Some value is above what the store sells (VB shows "23 >").
    OverTheTop,
    /// Some value is between the store's choices (VB shows "?").
    Unknown,
}

impl Points {
    pub fn class(self) -> Option<Class> {
        match self {
            Points::Total(0..=2) => Some(Class::LittleLeaguer),
            Points::Total(3..=9) => Some(Class::Mortal),
            Points::Total(_) => Some(Class::Titan),
            Points::OverTheTop => Some(Class::AustralianRuler),
            Points::Unknown => None,
        }
    }
}

impl std::fmt::Display for Points {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Points::Total(n) => write!(f, "{n}"),
            Points::OverTheTop => write!(f, "23 >"),
            Points::Unknown => write!(f, "?"),
        }
    }
}

/// The cost of `value` among `choices` (its index), checked the way VB
/// does: anything above the top choice is Australian Rules, anything else
/// off the list is unknown.
fn cost<T: PartialOrd + Copy>(value: T, choices: &[T]) -> Result<u32, Points> {
    if value > *choices.last().expect("choices") {
        return Err(Points::OverTheTop);
    }
    choices
        .iter()
        .position(|&c| c == value)
        .map(|i| i as u32)
        .ok_or(Points::Unknown)
}

/// The robot's hardware points (VB's `Räkna`).
pub fn points(hw: &RobotHardware) -> Points {
    let base = (|| {
        Ok::<u32, Points>(
            cost(hw.energy, &ENERGY)?
                + cost(hw.damage, &DAMAGE)?
                + cost(hw.shield, &SHIELD)?
                + cost(hw.processor, &PROCESSOR)?,
        )
    })();
    let base = match base {
        Ok(n) => n,
        Err(p) => return p,
    };
    // Bullets above 2 cost nothing, as in VB.
    let bullets = if hw.bullets <= 2 {
        u32::from(hw.bullets)
    } else {
        0
    };
    let weapons: u32 = [
        hw.missiles,
        hw.probes,
        hw.tac_nukes,
        hw.stunners,
        hw.hellbores,
        hw.mines,
        hw.drones.min(1),
        hw.lasers,
    ]
    .iter()
    .map(|&w| u32::from(w))
    .sum();
    Points::Total(base + bullets + weapons)
}

/// The value to store for the Drones checkbox: 2 when the robot's code
/// never uses `DRONE'` (VB's `CodeDrones`).
pub fn drones_value(fitted: bool, code: &[i16]) -> u8 {
    let drone = Register::Drone.to_magic();
    match (fitted, code.contains(&drone)) {
        (false, _) => 0,
        (true, true) => 1,
        (true, false) => DRONES_UNUSED,
    }
}

/// VB's `Form_Activate`: a bullet type or turret shape the store doesn't
/// sell is reset to 1 (normal bullets, line turret). Returns what was
/// reset, for the message.
pub fn fix_invalid(hw: &mut RobotHardware) -> Vec<&'static str> {
    let mut fixed = Vec::new();
    if hw.bullets > 2 {
        hw.bullets = 1;
        fixed.push("bullets");
    }
    if hw.turret > 2 {
        hw.turret = 1;
        fixed.push("turret shape");
    }
    fixed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::robot::read_robot_file;
    use std::path::PathBuf;

    fn hw(energy: i16, damage: i16, shield: i16, processor: u8) -> RobotHardware {
        RobotHardware {
            energy,
            damage,
            shield,
            processor,
            bullets: 0,
            ..RobotHardware::default()
        }
    }

    #[test]
    fn the_cheapest_robot_is_free() {
        let p = points(&hw(40, 30, 0, 5));
        assert_eq!(p, Points::Total(0));
        assert_eq!(p.class(), Some(Class::LittleLeaguer));
    }

    #[test]
    fn everything_costs_23_points() {
        let mut h = hw(150, 150, 100, 50);
        h.bullets = 2;
        h.missiles = 1;
        h.tac_nukes = 1;
        h.hellbores = 1;
        h.mines = 1;
        h.stunners = 1;
        h.drones = DRONES_UNUSED;
        h.lasers = 1;
        h.probes = 1;
        assert_eq!(points(&h), Points::Total(23));
        assert_eq!(points(&h).class(), Some(Class::Titan));
    }

    #[test]
    fn class_boundaries() {
        assert_eq!(Points::Total(2).class(), Some(Class::LittleLeaguer));
        assert_eq!(Points::Total(3).class(), Some(Class::Mortal));
        assert_eq!(Points::Total(9).class(), Some(Class::Mortal));
        assert_eq!(Points::Total(10).class(), Some(Class::Titan));
    }

    #[test]
    fn values_off_the_list() {
        assert_eq!(points(&hw(200, 30, 0, 5)), Points::OverTheTop);
        assert_eq!(points(&hw(40, 30, 0, 60)), Points::OverTheTop);
        assert_eq!(points(&hw(50, 30, 0, 5)), Points::Unknown);
        assert_eq!(points(&hw(40, 30, 0, 7)), Points::Unknown);
        assert_eq!(Points::OverTheTop.class(), Some(Class::AustralianRuler));
        assert_eq!(Points::OverTheTop.to_string(), "23 >");
    }

    #[test]
    fn sample_robots() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/robots");
        let points_of = |name: &str| {
            points(
                &read_robot_file(&dir.join(format!("{name}.RWR")))
                    .unwrap()
                    .hardware,
            )
        };
        // E100 D100 S50 P15, normal bullets: 2 + 2 + 2 + 2 + 1.
        assert_eq!(points_of("Standard"), Points::Total(9));
        // E150 D60 S0 P50, rubber, missiles: 3 + 1 + 0 + 4 + 0 + 1.
        assert_eq!(points_of("Dialectix"), Points::Total(9));
        // E40 D150 S0 P30, rubber, missiles, stunners, drones: 0+3+0+3+0+3.
        assert_eq!(points_of("Carne"), Points::Total(9));
    }

    #[test]
    fn unused_drones_are_stored_as_2() {
        let drone = Register::Drone.to_magic();
        assert_eq!(drones_value(false, &[drone]), 0);
        assert_eq!(drones_value(true, &[1, drone, 20110]), 1);
        assert_eq!(drones_value(true, &[1, 20110]), DRONES_UNUSED);
    }

    #[test]
    fn invalid_bullets_and_turret_reset_to_1() {
        let mut h = RobotHardware {
            bullets: 9,
            turret: 3,
            ..RobotHardware::default()
        };
        assert_eq!(fix_invalid(&mut h), vec!["bullets", "turret shape"]);
        assert_eq!((h.bullets, h.turret), (1, 1));
        assert!(fix_invalid(&mut h).is_empty());
    }
}
