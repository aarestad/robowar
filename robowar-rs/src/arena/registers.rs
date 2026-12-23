//! The robot-side half of RoboTalk's registers.
//!
//! The VM keeps the user variables (A–Z) itself and checks whether a register
//! may be read or written. Everything else goes through [`RobotIo`], which the
//! battle engine implements. [`Registers`] implements it for the registers
//! that only need the robot's own state, following `STORE` / `RECALL` in
//! RoboWar 5's `Combat()` (`MainWindow.frm`).

use super::robot::RobotHardware;
use super::sensors::{cosine, sine};
use super::vm::{Register, VmErrorKind};

/// What the VM needs from the robot's body and the arena to run `STORE` and
/// `RECALL` on a register other than A–Z. The VM has already checked that
/// the register can be written or read.
pub trait RobotIo {
    fn recall(&mut self, reg: Register) -> Result<i32, VmErrorKind>;
    fn store(&mut self, reg: Register, value: i32) -> Result<(), VmErrorKind>;

    /// `SETPARAM` on HISTORY or PROBE: chooses which entry they read.
    fn set_selector(&mut self, reg: Register, value: i32);

    /// Whether the robot is touching a wall (for the WALL interrupt).
    fn in_wall(&mut self) -> bool {
        false
    }

    /// Whether the robot is touching another robot (for the COLLISION
    /// interrupt).
    fn in_collision(&mut self) -> bool {
        false
    }

    /// Distance to the nearest shot within 20° of AIM + SCAN, for the RADAR
    /// interrupt. None if there is none.
    fn radar_distance(&mut self) -> Option<i32> {
        None
    }

    /// Distance to the live enemy robot along AIM + LOOK, for the RANGE
    /// interrupt. None if there is none (teammates don't count).
    fn range_distance(&mut self) -> Option<i32> {
        None
    }
}

/// Highest index of the HISTORY record (1–50).
pub const HISTORY_SIZE: usize = 50;
/// Highest SPEEDX / SPEEDY a robot can set.
pub const MAX_SPEED: i32 = 20;
/// Highest SHIELD a robot can set.
pub const MAX_SHIELD: i32 = 150;
/// The arena is 300×300; MOVEX / MOVEY keep the robot inside it.
pub const ARENA_MAX: i32 = 300;

/// A robot's own register state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registers {
    pub x: i32,
    pub y: i32,
    pub speed_x: i32,
    pub speed_y: i32,
    pub aim: i32,
    pub look: i32,
    pub scan: i32,
    pub energy: i32,
    /// The robot's maximum energy (from the Hardware Store).
    pub max_energy: i32,
    pub shield: i32,
    /// Damage points the robot has left. It dies at 0.
    pub damage: i32,
    pub chronon: i32,
    /// The robot's number in the battle, 0–5.
    pub id: i32,
    pub kills: i32,
    /// The team signal channel, 1–10.
    pub channel: i32,
    /// Which HISTORY entry HISTORY' reads and writes (set with SETPARAM).
    pub history_param: i32,
    /// Which register PROBE' reads from the ranged robot (set with
    /// SETPARAM): DAMAGE, ENERGY, SHIELD, ID, TEAMMATES, AIM, LOOK or SCAN.
    pub probe: Register,
    /// HISTORY entries 1–50 (index 0 is unused). 1–30 are written by the
    /// game, 31–50 by the robot.
    pub history: [i32; HISTORY_SIZE + 1],
    /// The tip of the turret (VB's `TurretX2` / `TurretY2`), 10 pixels out
    /// along AIM. It follows the robot's moves with a few of VB's quirks, and
    /// places a laser hit on RADAR.
    pub turret_x: i32,
    pub turret_y: i32,
    /// The bullet hardware, as VB keeps it during a battle: 0 rubber, 1
    /// normal, 2 explosive, and 20 for explosive hardware whose next bullet
    /// is a normal one (set by BULLET').
    pub bullet_mode: u8,
    /// Whether the robot used MOVEX / MOVEY this chronon.
    pub moved: bool,
    /// Whether the robot fired a weapon this chronon.
    pub fired: bool,
    /// The "Disallow Move and Shoot" preference, inverted: when false, a
    /// robot that fired this chronon pays for MOVEX / MOVEY but does not move.
    pub move_and_shoot_allowed: bool,
}

impl Default for Registers {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            speed_x: 0,
            speed_y: 0,
            aim: 0,
            look: 0,
            scan: 0,
            energy: 0,
            max_energy: 0,
            shield: 0,
            damage: 0,
            chronon: 0,
            id: 0,
            kills: 0,
            channel: 1,
            history_param: 1,
            probe: Register::Damage,
            history: [0; HISTORY_SIZE + 1],
            turret_x: 0,
            turret_y: 0,
            bullet_mode: 0,
            moved: false,
            fired: false,
            move_and_shoot_allowed: false,
        }
    }
}

/// Wraps AIM into 0–359 the way RoboWar 5 does. Like VB, -360 (and other
/// negative multiples of 360) give 360.
fn wrap_aim(value: i32) -> i32 {
    if (0..=359).contains(&value) {
        value
    } else {
        value % 360 + if value < 0 { 360 } else { 0 }
    }
}

/// Wraps LOOK and SCAN into 0–359 the way RoboWar 5 does (with the same
/// quirk as [`wrap_aim`]).
fn wrap_angle(mut value: i32) -> i32 {
    if value > 359 {
        value %= 360;
    }
    if value < 0 {
        value = value % 360 + 360;
    }
    value
}

impl Registers {
    /// Registers for a robot at the start of a battle.
    pub fn for_robot(hardware: &RobotHardware, id: i32) -> Self {
        Self {
            energy: i32::from(hardware.energy),
            max_energy: i32::from(hardware.energy),
            damage: i32::from(hardware.damage),
            bullet_mode: hardware.bullets,
            // RoboWar 5 starts every turret pointing right.
            aim: 90,
            id,
            ..Self::default()
        }
    }

    /// Prepares for a new chronon.
    pub fn start_chronon(&mut self, chronon: i32) {
        self.chronon = chronon;
        self.moved = false;
        self.fired = false;
    }

    fn history_index(&self) -> Result<usize, VmErrorKind> {
        match usize::try_from(self.history_param) {
            Ok(i @ 1..=HISTORY_SIZE) => Ok(i),
            // VB indexes past its array (runtime error 9).
            _ => Err(VmErrorKind::Internal),
        }
    }

    /// MOVEX / MOVEY: costs 2 energy per pixel, even when the move is not
    /// allowed, and stops at the arena's edges.
    fn move_by(&mut self, delta: i32, horizontal: bool) {
        self.energy -= 2 * delta.abs();
        if self.fired && !self.move_and_shoot_allowed {
            return;
        }
        // VB clamps the robot before shifting the turret tip, so at the edge
        // the tip moves the full distance.
        let (pos, tip) = if horizontal {
            (&mut self.x, &mut self.turret_x)
        } else {
            (&mut self.y, &mut self.turret_y)
        };
        *pos = (*pos + delta).clamp(0, ARENA_MAX);
        *tip += delta;
        self.moved = true;
    }

    /// SPEEDX / SPEEDY: clamped to ±20; costs 2 energy per unit of change.
    fn set_speed(&mut self, value: i32, horizontal: bool) {
        let value = value.clamp(-MAX_SPEED, MAX_SPEED);
        let speed = if horizontal {
            &mut self.speed_x
        } else {
            &mut self.speed_y
        };
        self.energy -= 2 * (*speed - value).abs();
        *speed = value;
    }
}

impl RobotIo for Registers {
    fn recall(&mut self, reg: Register) -> Result<i32, VmErrorKind> {
        Ok(match reg {
            Register::X => self.x,
            Register::Y => self.y,
            Register::SpeedX => self.speed_x,
            Register::SpeedY => self.speed_y,
            Register::Aim => self.aim,
            Register::Look => self.look,
            Register::Scan => self.scan,
            Register::Energy => self.energy,
            Register::Shield => self.shield,
            Register::Damage => self.damage,
            Register::Chronon => self.chronon,
            Register::Id => self.id,
            Register::Kills => self.kills,
            Register::Channel => self.channel,
            Register::History => self.history[self.history_index()?],
            other => return Err(VmErrorKind::NotImplemented(other.to_magic())),
        })
    }

    fn store(&mut self, reg: Register, value: i32) -> Result<(), VmErrorKind> {
        match reg {
            Register::Aim => {
                self.aim = wrap_aim(value);
                self.turret_x =
                    (f64::from(self.x) + 10.0 * sine(self.aim)).round_ties_even() as i32;
                self.turret_y =
                    (f64::from(self.y) - 10.0 * cosine(self.aim)).round_ties_even() as i32;
            }
            Register::Look => self.look = wrap_angle(value),
            Register::Scan => self.scan = wrap_angle(value),
            Register::SpeedX => self.set_speed(value, true),
            Register::SpeedY => self.set_speed(value, false),
            Register::MoveX => self.move_by(value, true),
            Register::MoveY => self.move_by(value, false),
            // Raising the shield takes energy, lowering it gives it back (up
            // to max energy). A negative value is ignored.
            Register::Shield => {
                if value >= 0 {
                    let value = value.min(MAX_SHIELD);
                    self.energy = (self.energy + self.shield - value).min(self.max_energy);
                    self.shield = value;
                }
            }
            Register::Channel => {
                self.channel = value;
                if !(1..=10).contains(&value) {
                    return Err(VmErrorKind::InvalidChannel);
                }
            }
            // Only entries 31–50 can be written; storing to others does nothing.
            Register::History => {
                if self.history_param >= 31 {
                    let i = self.history_index()?;
                    self.history[i] = value;
                }
            }
            other => return Err(VmErrorKind::NotImplemented(other.to_magic())),
        }
        Ok(())
    }

    fn set_selector(&mut self, reg: Register, value: i32) {
        match reg {
            Register::History => self.history_param = value,
            // Anything but these registers is ignored, as in RoboWar 5.
            Register::Probe => {
                let choice = Register::from_operand(value).filter(|r| {
                    matches!(
                        r,
                        Register::Damage
                            | Register::Energy
                            | Register::Shield
                            | Register::Id
                            | Register::Teammates
                            | Register::Aim
                            | Register::Look
                            | Register::Scan
                    )
                });
                if let Some(r) = choice {
                    self.probe = r;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn regs() -> Registers {
        Registers {
            energy: 100,
            max_energy: 100,
            damage: 60,
            ..Registers::default()
        }
    }

    #[test]
    fn for_robot_takes_hardware_values() {
        let hardware = RobotHardware {
            energy: 150,
            damage: 100,
            ..RobotHardware::default()
        };
        let r = Registers::for_robot(&hardware, 3);
        assert_eq!((r.energy, r.max_energy, r.damage, r.id), (150, 150, 100, 3));
        assert_eq!((r.channel, r.history_param, r.shield, r.aim), (1, 1, 0, 90));
    }

    #[test]
    fn aim_wraps_into_0_to_359() {
        let mut r = regs();
        for (value, aim) in [
            (0, 0),
            (359, 359),
            (360, 0),
            (725, 5),
            (-1, 359),
            (-90, 270),
            (-360, 360),
        ] {
            r.store(Register::Aim, value).unwrap();
            assert_eq!(r.aim, aim, "{value}");
        }
    }

    #[test]
    fn look_and_scan_wrap_into_0_to_359() {
        let mut r = regs();
        for (value, angle) in [(10, 10), (370, 10), (-10, 350), (-360, 360)] {
            r.store(Register::Look, value).unwrap();
            r.store(Register::Scan, value).unwrap();
            assert_eq!((r.look, r.scan), (angle, angle), "{value}");
        }
    }

    #[test]
    fn speed_is_clamped_and_costs_two_energy_per_unit_of_change() {
        let mut r = regs();
        r.store(Register::SpeedX, 5).unwrap();
        assert_eq!((r.speed_x, r.energy), (5, 90));
        r.store(Register::SpeedX, -3).unwrap();
        assert_eq!((r.speed_x, r.energy), (-3, 74));
        r.store(Register::SpeedY, 50).unwrap();
        assert_eq!((r.speed_y, r.energy), (20, 34));
        r.store(Register::SpeedY, -50).unwrap();
        assert_eq!((r.speed_y, r.energy), (-20, -46));
    }

    #[test]
    fn move_costs_two_energy_per_pixel_and_stays_in_the_arena() {
        let mut r = Registers {
            x: 150,
            y: 10,
            ..regs()
        };
        r.store(Register::MoveX, -20).unwrap();
        assert_eq!((r.x, r.energy), (130, 60));
        assert!(r.moved);
        r.store(Register::MoveY, -15).unwrap();
        assert_eq!((r.y, r.energy), (0, 30));
        r.store(Register::MoveX, 200).unwrap();
        assert_eq!(r.x, 300);
    }

    #[test]
    fn move_after_firing_costs_energy_but_does_not_move() {
        let mut r = Registers {
            x: 150,
            fired: true,
            ..regs()
        };
        r.store(Register::MoveX, 10).unwrap();
        assert_eq!((r.x, r.energy), (150, 80));
        assert!(!r.moved);

        r.move_and_shoot_allowed = true;
        r.store(Register::MoveX, 10).unwrap();
        assert_eq!(r.x, 160);
    }

    #[test]
    fn shield_trades_energy_and_is_capped() {
        let mut r = regs();
        r.store(Register::Shield, 30).unwrap();
        assert_eq!((r.shield, r.energy), (30, 70));
        // Lowering refunds, but not above max energy.
        r.energy = 95;
        r.store(Register::Shield, 0).unwrap();
        assert_eq!((r.shield, r.energy), (0, 100));
        r.store(Register::Shield, 500).unwrap();
        assert_eq!((r.shield, r.energy), (150, -50));
        // Negative values are ignored.
        r.store(Register::Shield, -5).unwrap();
        assert_eq!((r.shield, r.energy), (150, -50));
    }

    #[test]
    fn channel_must_be_1_to_10() {
        let mut r = regs();
        r.store(Register::Channel, 10).unwrap();
        assert_eq!(r.recall(Register::Channel), Ok(10));
        assert_eq!(
            r.store(Register::Channel, 0),
            Err(VmErrorKind::InvalidChannel)
        );
        assert_eq!(
            r.store(Register::Channel, 11),
            Err(VmErrorKind::InvalidChannel)
        );
    }

    #[test]
    fn history_entries_31_to_50_are_writable() {
        let mut r = regs();
        r.history[1] = 7;
        assert_eq!(r.recall(Register::History), Ok(7));
        // Writing below 31 is ignored.
        r.store(Register::History, 99).unwrap();
        assert_eq!(r.history[1], 7);

        r.history_param = 50;
        r.store(Register::History, 42).unwrap();
        assert_eq!(r.recall(Register::History), Ok(42));

        r.history_param = 51;
        assert_eq!(r.recall(Register::History), Err(VmErrorKind::Internal));
        assert_eq!(r.store(Register::History, 1), Err(VmErrorKind::Internal));
        r.history_param = 0;
        assert_eq!(r.recall(Register::History), Err(VmErrorKind::Internal));
    }

    #[test]
    fn status_registers_read_robot_state() {
        let mut r = Registers {
            x: 12,
            y: 34,
            kills: 2,
            id: 4,
            ..regs()
        };
        r.start_chronon(77);
        assert_eq!(r.recall(Register::X), Ok(12));
        assert_eq!(r.recall(Register::Y), Ok(34));
        assert_eq!(r.recall(Register::Energy), Ok(100));
        assert_eq!(r.recall(Register::Damage), Ok(60));
        assert_eq!(r.recall(Register::Chronon), Ok(77));
        assert_eq!(r.recall(Register::Kills), Ok(2));
        assert_eq!(r.recall(Register::Id), Ok(4));
    }

    #[test]
    fn start_chronon_clears_move_and_fire_flags() {
        let mut r = Registers {
            moved: true,
            fired: true,
            ..regs()
        };
        r.start_chronon(2);
        assert!(!r.moved && !r.fired);
    }

    #[test]
    fn arena_registers_are_not_implemented_yet() {
        let mut r = regs();
        assert_eq!(
            r.recall(Register::Range),
            Err(VmErrorKind::NotImplemented(Register::Range.to_magic()))
        );
        assert_eq!(
            r.store(Register::Fire, 10),
            Err(VmErrorKind::NotImplemented(Register::Fire.to_magic()))
        );
    }
}
