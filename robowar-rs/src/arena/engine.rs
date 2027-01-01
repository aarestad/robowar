//! The battle engine: one chronon at a time, following `Combat()` in RoboWar 5
//! (`original source/MainWindow.frm`).
//!
//! Each chronon runs in this order:
//!
//! 1. Upkeep, robot by robot (1 to N): shield decay, energy regeneration and
//!    movement (all skipped while stunned), then robot-to-robot collisions
//!    and wall contact.
//! 2. Each live robot that is not stunned and has at least 1 energy runs its
//!    interrupts and up to its processor speed in instructions. The order
//!    alternates between 1..N and N..1 from one battle to the next.
//! 3. Stun counters tick down, then the shot pass moves every shot. Hits
//!    marked in one pass do their damage in the next.
//! 4. Robots with no damage left die; deaths queue ROBOTS and TEAMMATES
//!    interrupts, and once one robot or team is left the battle runs for 20
//!    more chronons.

use super::icon_state::{self, IconState};
use super::interrupts::Interrupt;
use super::interrupts::Interrupts;
use super::registers::{ARENA_MAX, HISTORY_SIZE, Registers, RobotIo};
use super::rng::Rng;
use super::robot::{Robot, RobotHardware, SLOTS};
use super::scoring::{self, Killer, Outcome};
use super::sensors::{self, Body, cosine, sine};
use super::shots::{Shot, ShotKind, Shots, Victim};
use super::sound::{self, Sound, Sounds, Stock};
use super::vm::{Register, Vm, VmError, VmErrorKind};

/// Debugging one robot: the battle stops before each of its instructions
/// from chronon `from_chronon` on (VB's `DebuggedRobot` and
/// `ChrononStepping`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Debugging {
    pub robot: usize,
    pub from_chronon: i32,
}

/// Why `Arena::advance` stopped part-way through a chronon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    /// Before the debugged robot's next instruction, at its `vm.ip`.
    Instruction,
    /// The debugged robot can't act this chronon (no energy, or stunned).
    Frozen,
    /// The debugged robot crashed; its bug report says where.
    Crashed,
}

/// What `Arena::advance` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Advance {
    /// Finished the chronon.
    Chronon,
    /// Stopped for the debugger; the next call carries on from here.
    Paused(Pause),
}

/// What the debugged robot's sensors read (VB works these out for the
/// debugger's display).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Readings {
    pub range: i32,
    /// The robot RANGE sees, if any.
    pub ranging: Option<usize>,
    pub radar: i32,
}

/// Where a chronon that stopped for the debugger has got to.
#[derive(Debug, Clone, Copy, Default)]
struct Progress {
    /// The next robot to run, as a position in the running order.
    next: usize,
    /// The turn the debugged robot stopped in.
    turn: Option<Turn>,
}

#[derive(Debug, Clone, Copy)]
struct Turn {
    /// Instructions charged to the processor budget so far.
    charged: u32,
    /// The turn stopped before the instruction at `ip`; don't stop there
    /// again when it carries on.
    resumed: bool,
}

/// Why a run of instructions stopped.
enum Stop {
    Done,
    Pause,
    /// A `DEBUG` instruction ran.
    Debug,
}
use crate::config::Preferences;

/// Robots within this squared distance of each other are colliding.
const COLLISION_DISTANCE_SQ: i32 = 400;
/// Robots are placed at least this far apart (more than 40 pixels).
const MIN_START_DISTANCE: i32 = 40;
/// A robot is touching a wall when x or y is below this or above
/// `ARENA_MAX - WALL_MARGIN`.
const WALL_MARGIN: i32 = 10;
/// Wall contact costs this much shield, then damage.
const WALL_DAMAGE: i32 = 5;
/// Energy regenerated per chronon.
const ENERGY_REGEN: i32 = 2;
/// Below this energy a robot overloads and dies (unless the preference
/// allows it).
const OVERLOAD_ENERGY: i32 = -200;
/// Chronons a battle goes on after the last robot or team is left standing.
const END_DELAY: i32 = 20;
/// The optional chronon limit.
pub const CHRONON_LIMIT: i32 = 1500;
/// Where dead robots are moved to, off the arena.
const GRAVEYARD: (i32, i32) = (-50, 150);
/// VB's value for "one robot left" in its HowManyLeft counter.
const LAST_ONE_STANDING: i32 = 255;

/// How a robot died.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeathCause {
    /// Ran out of damage points.
    Dead,
    /// Crashed with a runtime error.
    Buggy(BugReport),
    /// Went below -200 energy.
    Overloaded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Death {
    pub chronon: i32,
    /// Where the robot died, for the death animation.
    pub at: (i32, i32),
    pub cause: DeathCause,
    /// Who the death is put down to, for kill points.
    pub killer: Killer,
}

impl std::fmt::Display for Death {
    /// The status RoboWar 5 shows under a dead robot.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = match self.cause {
            DeathCause::Dead => "Dead",
            DeathCause::Buggy(_) => "Buggy",
            DeathCause::Overloaded => "Overloaded",
        };
        write!(f, "{what} - Time: {}", self.chronon)
    }
}

/// One robot's line in the tournament log (VB's `TournamentLogType`):
/// how its last battle went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    pub name: String,
    /// When it died and who is put down for it; `None` if it survived.
    pub death: Option<(i32, LogKiller)>,
    /// Kill points and survival points in the battle.
    pub kills: i32,
    pub survival: i32,
}

/// Who killed a robot, as the log names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogKiller {
    Robot(String),
    Overloaded,
    Bugged,
    /// Walls, collisions, suicides and teammates.
    NoCredit,
}

/// A robot's score and HISTORY (see `Arena::records`).
#[derive(Debug, Clone)]
pub struct Record {
    score: i32,
    history: [i32; HISTORY_SIZE + 1],
    history_backup: [i32; HISTORY_SIZE + 1],
}

/// The History window's figures. Battles and chronons are the same for
/// every robot, so VB took them from robot 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistorySummary {
    /// HISTORY 1, 10 and 11.
    pub battles: i32,
    pub last_chronons: i32,
    pub all_chronons: i32,
    pub rows: Vec<HistoryRow>,
}

/// One robot's line: kills and survival points in the last battle and in
/// all of them (HISTORY 2–5), and its total score.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRow {
    pub name: String,
    pub kills: i32,
    pub total_kills: i32,
    pub survival: i32,
    pub total_survival: i32,
    pub score: i32,
}

/// A robot's crash: what went wrong, and when. RoboWar 5 shows this in its
/// "Bug Alert" box (`ShowErrorMessage`) and marks the robot "Buggy - Time: n".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BugReport {
    /// Index of the robot in the arena.
    pub robot: usize,
    pub chronon: i32,
    pub error: VmError,
}

impl std::fmt::Display for BugReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}\nInstruction No. {}\nRobot {}, chronon {}",
            self.error, self.error.ip, self.robot, self.chronon
        )
    }
}

#[derive(Debug, Clone)]
pub struct RobotState {
    pub name: String,
    /// The robot's Hardware Store choices.
    pub hardware: RobotHardware,
    /// Team 1–3, or 0 for none.
    pub team: u8,
    /// Instructions the robot may execute per chronon (its Hardware Store
    /// processor speed: 5, 10, 15, 30 or 50).
    pub processor_speed: u32,
    pub vm: Vm,
    /// Position, speed, energy, shield, damage and the other registers.
    pub registers: Registers,
    pub alive: bool,
    pub death: Option<Death>,
    /// Chronons of stasis left (from stunners).
    pub stunned: i32,
    /// The robot this one collided with this chronon.
    pub collision: Option<usize>,
    /// Whether the robot is touching a wall this chronon.
    pub wall: bool,
    /// The last robot whose shot hit this one, for kill credit. Cleared at
    /// death; a later hit (a blast reaching the graveyard) changes who the
    /// death is put down to, as in VB.
    pub last_hitter: Option<usize>,
    /// Total points over the battles fought (VB's `PR1`–`PR6`).
    pub score: i32,
    /// HISTORY 1–50, kept from battle to battle: 1–30 are written by the
    /// game when a battle ends, 31–50 by the robot.
    pub history: [i32; HISTORY_SIZE + 1],
    /// HISTORY as it was when the last battle (not a repeat) started; a
    /// repeat runs against this.
    pub history_backup: [i32; HISTORY_SIZE + 1],
    /// Where the robot started, for Repeat Battle.
    pub start: (i32, i32),
    /// Which of its icons the robot shows.
    pub icon: IconState,
    /// Which of its own sounds the robot has.
    pub own_sounds: [bool; SLOTS],
    /// When its drone sound last played: drones sound at most every 3
    /// chronons, as in VB.
    drone_sound_at: i32,
}

impl RobotState {
    pub fn new(robot: &Robot) -> Self {
        let mut vm = Vm::new();
        vm.code = robot.code.clone();
        Self {
            name: robot.name.clone(),
            hardware: robot.hardware.clone(),
            team: 0,
            processor_speed: u32::from(robot.hardware.processor),
            vm,
            registers: Registers::for_robot(&robot.hardware, 0),
            alive: true,
            death: None,
            stunned: 0,
            collision: None,
            wall: false,
            last_hitter: None,
            score: 0,
            history: [0; HISTORY_SIZE + 1],
            history_backup: [0; HISTORY_SIZE + 1],
            start: (0, 0),
            icon: IconState::default(),
            own_sounds: std::array::from_fn(|c| robot.sounds[c].is_some()),
            drone_sound_at: NEVER,
        }
    }

    /// The crash report, if the robot died buggy.
    pub fn bug(&self) -> Option<&BugReport> {
        match &self.death {
            Some(Death {
                cause: DeathCause::Buggy(report),
                ..
            }) => Some(report),
            _ => None,
        }
    }

    /// Puts the robot back in its start-of-battle state at `start`.
    fn reset(&mut self, id: usize, start: (i32, i32)) {
        self.vm.reset();
        self.registers = Registers {
            x: start.0,
            y: start.1,
            // AIM starts at 90, so the turret points right (`PlaceRobotTurret`).
            turret_x: start.0 + 10,
            turret_y: start.1,
            ..Registers::for_robot(&self.hardware, id as i32)
        };
        self.vm.interrupts = Interrupts::new(self.registers.damage);
        self.alive = true;
        self.death = None;
        self.stunned = 0;
        self.collision = None;
        self.wall = false;
        self.last_hitter = None;
        self.start = start;
        self.icon = IconState::default();
        self.drone_sound_at = NEVER;
    }

    fn can_act(&self) -> bool {
        self.stunned == 0 && self.registers.energy >= 1
    }

    /// Takes one point of collision damage: from the shield if it has any.
    fn take_collision_hit(&mut self) {
        if self.registers.shield > 0 {
            self.registers.shield -= 1;
        } else {
            self.registers.damage -= 1;
        }
    }

    fn undo_move(&mut self) {
        let r = &mut self.registers;
        r.x -= r.speed_x;
        r.y -= r.speed_y;
        r.turret_x -= r.speed_x;
        r.turret_y -= r.speed_y;
    }

    fn die(&mut self, chronon: i32, cause: DeathCause) {
        self.alive = false;
        let killer = match cause {
            DeathCause::Dead => Killer::NoCredit,
            DeathCause::Buggy(_) => Killer::Buggy,
            DeathCause::Overloaded => Killer::Overloaded,
        };
        self.death = Some(Death {
            chronon,
            at: (self.registers.x, self.registers.y),
            cause,
            killer,
        });
    }
}

/// SIGNAL values: teams 1–3, channels 1–10.
pub type Signals = [[i32; 10]; 3];

/// The `RobotIo` a robot runs against: its own registers, plus the rest of
/// the arena. While a robot runs, its registers are moved out of
/// `robots[me]` into `regs`.
/// A chronon long before any battle.
const NEVER: i32 = -1000;
const DRONE_SOUND_GAP: i32 = 3;

struct ArenaIo<'a> {
    me: usize,
    /// Sounds the robot makes.
    sounds: &'a mut Sounds,
    /// Whether a drone it launches may sound, and whether one did.
    drone_may_sound: bool,
    drone_sounded: bool,
    regs: &'a mut Registers,
    robots: &'a [RobotState],
    shots: &'a mut Shots,
    /// The teams' SIGNAL channels.
    signals: &'a mut Signals,
    /// Teammates to queue a SIGNAL interrupt for once this robot's turn ends.
    signalled: Vec<usize>,
    rng: &'a mut Rng,
    /// What ROBOTS' reads.
    robots_left: i32,
}

impl ArenaIo<'_> {
    fn me(&self) -> &RobotState {
        &self.robots[self.me]
    }

    fn registers_of(&self, i: usize) -> &Registers {
        if i == self.me {
            self.regs
        } else {
            &self.robots[i].registers
        }
    }

    fn bodies(&self) -> Vec<Body> {
        (0..self.robots.len())
            .map(|i| {
                let r = self.registers_of(i);
                Body { x: r.x, y: r.y }
            })
            .collect()
    }

    fn body(&self, i: usize) -> Body {
        let r = self.registers_of(i);
        Body { x: r.x, y: r.y }
    }

    fn is_teammate(&self, i: usize) -> bool {
        let team = self.me().team;
        team != 0 && self.robots[i].team == team
    }

    /// VB's `Range()`: the robot along AIM + LOOK and its distance. A
    /// teammate there blocks the view.
    fn ranged(&self, interrupt: bool) -> Option<(usize, i32)> {
        let angle = self.regs.aim + self.regs.look;
        let (i, d) = sensors::range(&self.bodies(), self.me, angle, interrupt)?;
        (!self.is_teammate(i)).then_some((i, d))
    }

    fn teammates_of(&self, i: usize) -> i32 {
        let team = self.robots[i].team;
        self.robots
            .iter()
            .enumerate()
            .filter(|&(j, r)| j != i && r.alive && r.team == team)
            .count() as i32
    }

    fn radar(&self) -> i32 {
        let shots = self.shots.on_radar();
        sensors::radar(
            self.regs.x,
            self.regs.y,
            self.regs.aim + self.regs.scan,
            shots,
        )
    }

    fn doppler(&self) -> i32 {
        let Some((i, _)) = self.ranged(false) else {
            return 0;
        };
        let t = &self.robots[i];
        if t.registers.energy <= 0 || t.stunned != 0 || t.collision.is_some() {
            return 0;
        }
        sensors::doppler(
            self.body(self.me),
            self.body(i),
            t.registers.speed_x,
            t.registers.speed_y,
        )
    }

    fn nearest(&self) -> Result<i32, VmErrorKind> {
        if self.me().processor_speed > 10 {
            return Err(VmErrorKind::NearestTooFast);
        }
        Ok(match sensors::nearest(&self.bodies(), self.me) {
            Some(i) if self.robots[i].alive => {
                sensors::bearing(self.body(self.me), self.body(i), self.regs.aim)
            }
            _ => -1,
        })
    }

    fn probe(&self) -> Result<i32, VmErrorKind> {
        if self.me().hardware.probes == 0 {
            return Err(VmErrorKind::ProbesNotEnabled);
        }
        let Some((i, _)) = self.ranged(false) else {
            return Ok(0);
        };
        let t = &self.robots[i];
        if !t.alive {
            return Ok(0);
        }
        let r = &t.registers;
        Ok(match self.regs.probe {
            Register::Energy => r.energy,
            Register::Shield => r.shield,
            Register::Scan => r.scan,
            Register::Id => i as i32,
            Register::Aim => r.aim,
            Register::Look => r.look,
            Register::Teammates => self.teammates_of(i),
            _ => r.damage,
        })
    }
}

/// Which hardware each weapon needs, and its name in the error message.
fn weapon_hardware(reg: Register, hw: &RobotHardware) -> Option<(u8, &'static str)> {
    Some(match reg {
        Register::Missile => (hw.missiles, "Missiles"),
        Register::Stunner => (hw.stunners, "Stunners"),
        Register::Hellbore => (hw.hellbores, "Hellbores"),
        Register::Nuke | Register::MegaNuke => (hw.tac_nukes, "TacNukes"),
        Register::Mine => (hw.mines, "Mines"),
        Register::Laser => (hw.lasers, "Lasers"),
        Register::Drone => (hw.drones, "Drones"),
        _ => return None,
    })
}

impl ArenaIo<'_> {
    /// This robot's team and channel as indexes into `signals`, or `None`
    /// for a robot without a team.
    fn signal_slot(&self) -> Option<(usize, usize)> {
        let team = usize::from(self.me().team);
        let channel = usize::try_from(self.regs.channel - 1).ok()?;
        ((1..=3).contains(&team) && channel < 10).then(|| (team - 1, channel))
    }

    /// SIGNAL': sets the team's value on this robot's channel, and queues a
    /// SIGNAL interrupt for each teammate watching that channel. Robots
    /// without a team do nothing.
    fn signal(&mut self, value: i32) {
        let Some((team, channel)) = self.signal_slot() else {
            return;
        };
        self.signals[team][channel] = value;
        let me = self.me().team;
        for (j, r) in self.robots.iter().enumerate() {
            let watching = r.vm.interrupts.handler(Interrupt::Signal).is_some()
                && r.vm.interrupts.param(Interrupt::Signal) == self.regs.channel;
            if j != self.me && r.team == me && watching {
                self.signalled.push(j);
            }
        }
    }

    /// Storing to a weapon register (VB's `insFIRE`, `insMISSILE`, ...).
    /// Energy is paid even when Disallow Move and Shoot stops the shot.
    fn fire(&mut self, reg: Register, value: i32) -> Result<(), VmErrorKind> {
        if let Some((0, name)) = weapon_hardware(reg, &self.me().hardware) {
            return Err(VmErrorKind::NotEnabled(name));
        }
        if reg == Register::Bullet && self.regs.bullet_mode == 2 {
            self.regs.bullet_mode = 20;
        }
        let chronon = self.regs.chronon;
        let r = &*self.regs;
        let muzzle = (
            (f64::from(r.x) + 11.0 * sine(r.aim)) as f32,
            (f64::from(r.y) - 11.0 * cosine(r.aim)) as f32,
        );
        let here = (r.x as f32, r.y as f32);
        let capped = value.min(r.max_energy);
        let shot = |kind, (x, y): (f32, f32), power| Shot {
            angle: r.aim,
            power,
            shooter: Some(self.me),
            ..Shot::new(kind, x, y)
        };
        let (cost, shot) = match reg {
            Register::Fire | Register::Bullet if value > 0 => {
                let (kind, power) = match r.bullet_mode {
                    0 => (ShotKind::Bullet, capped / 2),
                    2 => (ShotKind::ExplosiveBullet, capped),
                    _ => (ShotKind::Bullet, capped),
                };
                (capped, shot(kind, muzzle, power))
            }
            Register::Missile if value > 0 => (capped, shot(ShotKind::Missile, muzzle, 2 * capped)),
            // Stunners and hellbores credit nobody.
            Register::Stunner if value > 0 => (
                capped,
                Shot {
                    shooter: None,
                    ..shot(ShotKind::Stunner, muzzle, capped / 4)
                },
            ),
            Register::Hellbore if (4..=20).contains(&value) => (
                value,
                Shot {
                    shooter: None,
                    ..shot(ShotKind::Hellbore, muzzle, value)
                },
            ),
            Register::Nuke | Register::MegaNuke if value > 0 => {
                let kind = if reg == Register::Nuke {
                    ShotKind::TacNuke
                } else {
                    ShotKind::MegaNuke
                };
                (
                    value,
                    Shot {
                        fire_time: chronon,
                        ..shot(kind, here, value)
                    },
                )
            }
            Register::Mine if value > 5 => (
                value,
                Shot {
                    fire_time: chronon,
                    ..shot(ShotKind::Mine, here, 2 * (value - 5))
                },
            ),
            Register::Laser | Register::Drone if value > 0 => {
                let Some((t, _)) = self.ranged(false).filter(|&(t, _)| self.robots[t].alive) else {
                    return Ok(());
                };
                let target = self.registers_of(t);
                if reg == Register::Laser {
                    // Capped by current energy, not max. The hit shows on
                    // RADAR at the target, less the shooter's turret offset.
                    let value = value.min(r.energy);
                    let at = (
                        (target.x - r.turret_x + r.x) as f32,
                        (target.y - r.turret_y + r.y) as f32,
                    );
                    (
                        value,
                        Shot {
                            target: t,
                            ..shot(ShotKind::Laser, at, value / 5)
                        },
                    )
                } else {
                    (
                        capped,
                        Shot {
                            target: t,
                            fire_time: chronon + 100,
                            ..shot(ShotKind::Drone, muzzle, capped / 2)
                        },
                    )
                }
            }
            _ => return Ok(()),
        };
        self.regs.energy -= cost;
        if self.regs.moved && !self.regs.move_and_shoot_allowed {
            return Ok(());
        }
        if self.regs.bullet_mode == 20 && matches!(reg, Register::Fire | Register::Bullet) {
            self.regs.bullet_mode = 2;
        }
        let stock = match shot.kind {
            ShotKind::Bullet | ShotKind::ExplosiveBullet => Some(Stock::Bullet),
            ShotKind::Missile => Some(Stock::Missile),
            ShotKind::Hellbore => Some(Stock::Hellbore),
            ShotKind::Mine => Some(Stock::Mine),
            ShotKind::Laser => Some(Stock::Laser),
            ShotKind::Drone if self.drone_may_sound => {
                self.drone_sounded = true;
                Some(Stock::Drone)
            }
            _ => None,
        };
        if let Some(stock) = stock {
            self.sounds.push(Sound::Stock(stock));
        }
        self.shots.add(shot);
        self.regs.fired = true;
        Ok(())
    }
}

impl RobotIo for ArenaIo<'_> {
    fn recall(&mut self, reg: Register) -> Result<i32, VmErrorKind> {
        let me = self.me();
        Ok(match reg {
            Register::Range => match self.ranged(false) {
                Some((i, d)) if self.robots[i].alive => d,
                _ => 0,
            },
            Register::Radar => self.radar(),
            Register::Doppler => self.doppler(),
            Register::Nearest => self.nearest()?,
            Register::Probe => self.probe()?,
            Register::Collision => i32::from(me.collision.is_some()),
            Register::Wall => i32::from(me.wall),
            Register::Friend => i32::from(me.collision.is_some_and(|c| self.is_teammate(c))),
            Register::Robots => self.robots_left,
            Register::Teammates => self.teammates_of(self.me),
            Register::Random => self.rng.round_scaled(360),
            Register::Signal => self.signal_slot().map_or(0, |(t, c)| self.signals[t][c]),
            _ => return self.regs.recall(reg),
        })
    }

    fn store(&mut self, reg: Register, value: i32) -> Result<(), VmErrorKind> {
        match reg {
            Register::Fire
            | Register::Bullet
            | Register::Missile
            | Register::Stunner
            | Register::Hellbore
            | Register::Nuke
            | Register::MegaNuke
            | Register::Mine
            | Register::Laser
            | Register::Drone => self.fire(reg, value),
            Register::Signal => {
                self.signal(value);
                Ok(())
            }
            _ => self.regs.store(reg, value),
        }
    }

    fn set_selector(&mut self, reg: Register, value: i32) {
        self.regs.set_selector(reg, value);
    }

    fn in_wall(&mut self) -> bool {
        self.me().wall
    }

    fn in_collision(&mut self) -> bool {
        self.me().collision.is_some()
    }

    fn radar_distance(&mut self) -> Option<i32> {
        Some(self.radar()).filter(|&d| d != 0)
    }

    fn range_distance(&mut self) -> Option<i32> {
        let (i, d) = self.ranged(true)?;
        self.robots[i].alive.then_some(d)
    }
}

pub struct Arena {
    pub robots: Vec<RobotState>,
    /// Sounds made since the UI last took them.
    pub sounds: Sounds,
    /// How the last battle ended, robot by robot (empty while it runs).
    pub log: Vec<LogLine>,
    /// Shots in flight.
    pub shots: Shots,
    /// The current chronon, counting from 0.
    pub chronon: i32,
    pub running: bool,
    /// The robot left standing when the battle ended, if exactly one was.
    pub winner: Option<usize>,
    /// Stop battles at 1500 chronons.
    pub chronon_limit: bool,
    /// Robots die below -200 energy (the inverse of "Allow < -200 Energy").
    pub overloading: bool,
    /// Robots can move and shoot in the same chronon (the inverse of
    /// "Disallow Move and Shoot").
    pub move_and_shoot: bool,
    /// Standard scoring (the default) or Mac 4.5.2 scoring.
    pub standard_scoring: bool,
    /// Whether this battle is a repeat (Repeat Battle), which scores
    /// nothing.
    pub replaying: bool,
    /// The teams' SIGNAL channels.
    pub signals: Signals,
    /// The seed of the current battle.
    pub seed: u32,
    rng: Rng,
    /// Run robots N..1 instead of 1..N. Flips at the start of each battle.
    highest_to_lowest: bool,
    /// VB's HowManyLeft: robots left, or 255 once the battle is ending.
    how_many_left: i32,
    /// The chronon the battle stops at, once it is ending.
    end_at: Option<i32>,
    /// The robot being debugged, if any.
    pub debug: Option<Debugging>,
    /// Whether a `DEBUG` instruction starts the debugger on its robot (the
    /// inverse of VB's "Deactivate the Debug inst", which is on by
    /// default).
    pub debug_instruction: bool,
    /// How far the current chronon has got, if it stopped for the debugger.
    progress: Option<Progress>,
}

impl Default for Arena {
    fn default() -> Self {
        Self::new()
    }
}

impl Arena {
    pub fn new() -> Self {
        Self {
            robots: Vec::new(),
            shots: Shots::default(),
            chronon: 0,
            running: false,
            winner: None,
            chronon_limit: false,
            overloading: true,
            move_and_shoot: false,
            standard_scoring: true,
            replaying: false,
            signals: [[0; 10]; 3],
            seed: 0,
            rng: Rng::new(0),
            highest_to_lowest: false,
            how_many_left: 0,
            end_at: None,
            debug: None,
            debug_instruction: false,
            progress: None,
            sounds: Sounds::default(),
            log: Vec::new(),
        }
    }

    pub fn add_robot(&mut self, robot: &Robot) {
        self.robots.push(RobotState::new(robot));
    }

    /// Starts a battle with a seed taken from the clock.
    pub fn start(&mut self) {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos() ^ d.as_secs() as u32);
        self.start_with_seed(seed);
    }

    /// Starts a battle: places the robots and resets their state. The same
    /// seed gives the same battle.
    /// Picks robot `i` up and puts it down at (`x`, `y`), kept inside the
    /// arena, as RoboWar 5 let you drag robots while debugging. Its turret
    /// moves with it. Returns whether it moved (a dead robot can't).
    pub fn move_robot(&mut self, i: usize, x: i32, y: i32) -> bool {
        let Some(robot) = self.robots.get_mut(i).filter(|r| r.alive) else {
            return false;
        };
        let r = &mut robot.registers;
        let (x, y) = (x.clamp(0, ARENA_MAX), y.clamp(0, ARENA_MAX));
        r.turret_x += x - r.x;
        r.turret_y += y - r.y;
        (r.x, r.y) = (x, y);
        true
    }

    /// The living robot whose centre is within 10 pixels of (`x`, `y`), if
    /// any: the one a click there picks up (VB's `Arena_MouseDown`; the
    /// last such robot wins, as in VB).
    pub fn robot_at(&self, x: f64, y: f64) -> Option<usize> {
        self.robots
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, r)| r.alive)
            .find(|(_, r)| {
                let (dx, dy) = (x - f64::from(r.registers.x), y - f64::from(r.registers.y));
                dx * dx + dy * dy < 100.0
            })
            .map(|(i, _)| i)
    }

    pub fn start_with_seed(&mut self, seed: u32) {
        self.log.clear();
        self.seed = seed;
        self.rng = Rng::new(seed);
        self.replaying = false;
        let starts = self.place_robots();
        self.begin(starts);
    }

    /// Runs the last battle again, from the same start positions and seed.
    pub fn repeat(&mut self) {
        self.rng = Rng::new(self.seed);
        let starts: Vec<_> = self.robots.iter().map(|r| r.start).collect();
        // Skip the placement draws, so RANDOM gives the same values.
        self.place_robots();
        self.highest_to_lowest = !self.highest_to_lowest;
        self.replaying = true;
        self.begin(starts);
    }

    /// Takes the battle settings from the preferences. Like RoboWar 5's
    /// menu items, three of the stored flags say the opposite of the
    /// setting: `scoring_system` means Mac 4.5.2 scoring, `move_and_shoot`
    /// means *Disallow* Move and Shoot, and `overload_enabled` means "Allow
    /// < -200 Energy" (no overloading deaths).
    pub fn apply_preferences(&mut self, prefs: &Preferences) {
        self.standard_scoring = !prefs.scoring_system;
        self.chronon_limit = prefs.chronon_limit;
        self.move_and_shoot = !prefs.move_and_shoot;
        self.overloading = !prefs.overload_enabled;
    }

    /// Clears every robot's score and HISTORY (VB's Reset History).
    pub fn reset_history(&mut self) {
        for r in &mut self.robots {
            r.score = 0;
            r.history = [0; HISTORY_SIZE + 1];
            r.history_backup = r.history;
        }
    }

    /// Each robot's score and HISTORY, to carry into a rebuilt arena when
    /// only the robots' code, hardware, icons or sounds changed (VB clears
    /// them only when a robot is loaded).
    pub fn records(&self) -> Vec<Record> {
        self.robots
            .iter()
            .map(|r| Record {
                score: r.score,
                history: r.history,
                history_backup: r.history_backup,
            })
            .collect()
    }

    /// Puts back what `records` took, robot by robot.
    pub fn restore_records(&mut self, records: Vec<Record>) {
        for (r, record) in self.robots.iter_mut().zip(records) {
            r.score = record.score;
            r.history = record.history;
            r.history_backup = record.history_backup;
        }
    }

    /// What the History window shows (VB's `History_Click`).
    pub fn history_summary(&self) -> HistorySummary {
        let h = |i: usize| self.robots.first().map_or(0, |r| r.history[i]);
        HistorySummary {
            battles: h(1),
            last_chronons: h(10),
            all_chronons: h(11),
            rows: self
                .robots
                .iter()
                .map(|r| HistoryRow {
                    name: r.name.clone(),
                    kills: r.history[2],
                    total_kills: r.history[3],
                    survival: r.history[4],
                    total_survival: r.history[5],
                    score: r.score,
                })
                .collect(),
        }
    }

    fn begin(&mut self, starts: Vec<(i32, i32)>) {
        for (id, (robot, start)) in self.robots.iter_mut().zip(starts).enumerate() {
            robot.reset(id, start);
            robot.registers.move_and_shoot_allowed = self.move_and_shoot;
            // A repeat sees HISTORY as the original battle did.
            if !self.replaying {
                robot.history_backup = robot.history;
            }
            robot.registers.history = robot.history_backup;
        }
        self.chronon = 0;
        self.progress = None;
        // A robot being debugged is stopped from the start.
        if let Some(d) = &mut self.debug {
            d.from_chronon = 0;
        }
        self.signals = [[0; 10]; 3];
        self.shots.clear();
        self.sounds.clear();
        self.running = true;
        self.winner = None;
        self.end_at = None;
        // With one robot, VB counts 2 so the battle doesn't end at once.
        self.how_many_left = if self.robots.len() > 1 {
            self.robots.len() as i32
        } else {
            2
        };
        if self.robots.len() > 1 {
            self.highest_to_lowest = !self.highest_to_lowest;
        } else {
            self.highest_to_lowest = false;
        }
    }

    /// Random start positions, 15–285 on each axis and more than 40 pixels
    /// apart (`PlaceRobot`, `MasterPlace2..6`).
    fn place_robots(&mut self) -> Vec<(i32, i32)> {
        let mut starts: Vec<(i32, i32)> = Vec::with_capacity(self.robots.len());
        for _ in 0..self.robots.len() {
            loop {
                let x = self.rng.round_scaled(270) + 15;
                let y = self.rng.round_scaled(270) + 15;
                let too_close = starts.iter().any(|&(sx, sy)| {
                    let d = f64::from((sx - x).pow(2) + (sy - y).pow(2)).sqrt();
                    d.round_ties_even() as i32 <= MIN_START_DISTANCE
                });
                if !too_close {
                    starts.push((x, y));
                    break;
                }
            }
        }
        starts
    }

    /// Runs the rest of the current chronon, not stopping for the debugger.
    pub fn step(&mut self) {
        while let Advance::Paused(_) = self.advance() {}
    }

    /// Runs the battle until the current chronon ends, or the robot being
    /// debugged stops it (before each of its instructions, or once a
    /// chronon when it can't act, or when it crashes). Calling it again
    /// carries on from where it stopped.
    pub fn advance(&mut self) -> Advance {
        if !self.running {
            return Advance::Chronon;
        }
        let mut progress = match self.progress.take() {
            Some(p) => p,
            None => {
                self.upkeep();
                Progress::default()
            }
        };
        let n = self.robots.len();
        while progress.next < n {
            let k = progress.next;
            let i = if self.highest_to_lowest { n - 1 - k } else { k };
            if let Some(pause) = self.run_turn(i, &mut progress.turn) {
                if pause != Pause::Instruction {
                    progress.next += 1;
                }
                self.progress = Some(progress);
                return Advance::Paused(pause);
            }
            progress.next += 1;
        }
        self.end_chronon();
        Advance::Chronon
    }

    /// Whether the current chronon stopped part-way for the debugger.
    pub fn mid_chronon(&self) -> bool {
        self.progress.is_some()
    }

    /// How many instructions the stopped turn has used of its processor
    /// budget, while a turn is stopped for the debugger.
    pub fn turn_used(&self) -> Option<u32> {
        self.progress.and_then(|p| p.turn).map(|t| t.charged)
    }

    /// Whether the debugger stops before robot `i`'s instructions now.
    fn pausing_on(&self, i: usize) -> bool {
        matches!(self.debug, Some(d) if d.robot == i && self.chronon >= d.from_chronon)
    }

    /// A `DEBUG` instruction by robot `i`: starts the debugger on it if
    /// nothing is being debugged and `debug_instruction` allows, and is a
    /// breakpoint if it is already being debugged.
    fn debug_instruction_ran(&mut self, i: usize) {
        let chronon = self.chronon;
        match &mut self.debug {
            None if self.debug_instruction => {
                self.debug = Some(Debugging {
                    robot: i,
                    from_chronon: chronon,
                });
            }
            Some(d) if d.robot == i => d.from_chronon = d.from_chronon.min(chronon),
            _ => {}
        }
    }

    /// Runs robot `i`'s turn, or the rest of it (`turn`). Returns why it
    /// stopped for the debugger, if it did; `turn` then holds where.
    fn run_turn(&mut self, i: usize, turn: &mut Option<Turn>) -> Option<Pause> {
        let robot = &self.robots[i];
        // Whether a robot can act is decided when its turn starts: one that
        // spends its energy part-way through still finishes the turn.
        if turn.is_none() {
            if !robot.alive {
                return None;
            }
            if !robot.can_act() {
                return self.pausing_on(i).then_some(Pause::Frozen);
            }
        }
        let chronon = self.chronon;
        let speed = robot.processor_speed;
        let mut t = match turn.take() {
            Some(t) => t,
            None => {
                self.robots[i].registers.start_chronon(chronon);
                self.with_io(i, |vm, io| vm.begin_chronon(io));
                Turn {
                    charged: 0,
                    resumed: false,
                }
            }
        };
        loop {
            let pausing = self.pausing_on(i);
            let stop = self.with_io(i, |vm, io| {
                let mut check = pausing && !t.resumed;
                t.resumed = false;
                loop {
                    if t.charged >= speed || !vm.can_run() {
                        return Stop::Done;
                    }
                    if check {
                        return Stop::Pause;
                    }
                    check = pausing;
                    let done = vm.execute_next(io);
                    if let Some(slot) = vm.action.play_sound.take()
                        && io.me().own_sounds[usize::from(slot)]
                    {
                        io.sounds.push(Sound::Robot { robot: io.me, slot });
                    }
                    if std::mem::take(&mut vm.action.beep) {
                        io.sounds.push(Sound::Stock(Stock::Beep));
                    }
                    if !done.free {
                        t.charged += 1;
                    }
                    if done.synced {
                        return Stop::Done;
                    }
                    if std::mem::take(&mut vm.action.debug_requested) {
                        vm.action.breakpoint = false;
                        return Stop::Debug;
                    }
                }
            });
            match stop {
                Stop::Done => break,
                Stop::Pause => {
                    t.resumed = true;
                    *turn = Some(t);
                    return Some(Pause::Instruction);
                }
                Stop::Debug => self.debug_instruction_ran(i),
            }
        }
        let robot = &mut self.robots[i];
        if let Some(n) = robot.vm.action.set_icon.take() {
            robot.icon.set_by_code(n);
        }
        if let Some(error) = robot.vm.error {
            let report = BugReport {
                robot: i,
                chronon,
                error,
            };
            log::warn!("Robot crashed: {report}");
            robot.die(chronon, DeathCause::Buggy(report));
            if self.pausing_on(i) {
                return Some(Pause::Crashed);
            }
        }
        None
    }

    /// Runs `f` with robot `i`'s VM and its view of the arena. Its VM and
    /// registers are moved out while `f` runs, so the sensors can read
    /// every robot; SIGNALs it sends are queued for its teammates after.
    fn with_io<R>(&mut self, i: usize, f: impl FnOnce(&mut Vm, &mut ArenaIo) -> R) -> R {
        let n = self.robots.len();
        let robots_left = if self.how_many_left == LAST_ONE_STANDING || n < 2 {
            1
        } else {
            self.how_many_left
        };
        let mut vm = std::mem::take(&mut self.robots[i].vm);
        let mut regs = std::mem::take(&mut self.robots[i].registers);
        let debugged = self.debug.is_some_and(|d| d.robot == i);
        let drone_may_sound =
            debugged || self.chronon - self.robots[i].drone_sound_at >= DRONE_SOUND_GAP;
        let mut io = ArenaIo {
            me: i,
            sounds: &mut self.sounds,
            drone_may_sound,
            drone_sounded: false,
            regs: &mut regs,
            robots: &self.robots,
            shots: &mut self.shots,
            signals: &mut self.signals,
            signalled: Vec::new(),
            rng: &mut self.rng,
            robots_left,
        };
        let result = f(&mut vm, &mut io);
        let drone_sounded = io.drone_sounded;
        let signalled = std::mem::take(&mut io.signalled);
        for j in signalled {
            self.robots[j].vm.interrupts.queue(Interrupt::Signal);
        }
        let robot = &mut self.robots[i];
        robot.vm = vm;
        robot.registers = regs;
        if drone_sounded {
            robot.drone_sound_at = self.chronon;
        }
        result
    }

    /// What robot `i`'s RANGE and RADAR read now, for the debugger.
    pub fn readings(&self, i: usize) -> Readings {
        let mut regs = self.robots[i].registers.clone();
        let mut shots = self.shots.clone();
        let mut signals = self.signals;
        let mut rng = self.rng.clone();
        let mut sounds = Sounds::default();
        let io = ArenaIo {
            me: i,
            sounds: &mut sounds,
            drone_may_sound: false,
            drone_sounded: false,
            regs: &mut regs,
            robots: &self.robots,
            shots: &mut shots,
            signals: &mut signals,
            signalled: Vec::new(),
            rng: &mut rng,
            robots_left: 0,
        };
        let ranging = io.ranged(false).filter(|&(j, _)| self.robots[j].alive);
        Readings {
            range: ranging.map_or(0, |(_, d)| d),
            ranging: ranging.map(|(j, _)| j),
            radar: io.radar(),
        }
    }

    /// The end of a chronon, once every robot has run: stun counters,
    /// collision icons, shots, deaths and the chronon count.
    fn end_chronon(&mut self) {
        for robot in &mut self.robots {
            if robot.stunned > 0 {
                robot.stunned -= 1;
            }
            if robot.collision.is_some() && robot.hardware.collision_icon != 0 {
                robot.icon.flash(icon_state::COLLISION);
            }
        }
        self.advance_shots();
        for robot in &mut self.robots {
            if robot.alive && robot.registers.damage < 1 {
                robot.die(self.chronon, DeathCause::Dead);
            }
        }
        self.process_deaths();
        self.chronon += 1;
        let limit = (self.chronon_limit && self.chronon == CHRONON_LIMIT).then_some(CHRONON_LIMIT);
        if Some(self.chronon) == self.end_at.or(limit) {
            self.finish();
        }
    }

    /// Step 3: the shot pass.
    fn advance_shots(&mut self) {
        let mut victims: Vec<Victim> = self
            .robots
            .iter_mut()
            .map(|r| Victim {
                x: r.registers.x,
                y: r.registers.y,
                alive: r.alive,
                shield: &mut r.registers.shield,
                damage: &mut r.registers.damage,
                stunned: &mut r.stunned,
                last_hitter: &mut r.last_hitter,
                icon: &mut r.icon,
                hit_icon: r.hardware.hit_icon != 0,
                block_icon: r.hardware.block_icon != 0,
                own_sounds: r.own_sounds,
            })
            .collect();
        self.shots
            .advance(self.chronon, &mut victims, &mut self.sounds);
    }

    /// Ends the battle now.
    pub fn finish(&mut self) {
        self.progress = None;
        if self.running {
            self.running = false;
            self.score();
        }
        let mut alive = self.robots.iter().enumerate().filter(|(_, r)| r.alive);
        self.winner = match (alive.next(), alive.next()) {
            (Some((i, _)), None) => Some(i),
            _ => None,
        };
    }

    /// Step 1: shield, energy, movement, collisions and walls.
    fn upkeep(&mut self) {
        let n = self.robots.len();
        for i in 0..n {
            if !self.robots[i].alive {
                continue;
            }
            let chronon = self.chronon;
            let overloading = self.overloading;
            let robot = &mut self.robots[i];
            if robot.stunned == 0 {
                let max_shield = i32::from(robot.hardware.shield);
                let shield_was = robot.registers.shield;
                let r = &mut robot.registers;
                // Shields drain 2 per chronon above the robot's maximum,
                // otherwise 1 every other chronon.
                if r.shield > 0 {
                    if r.shield > max_shield {
                        r.shield = (r.shield - 2).max(0);
                    } else if chronon % 2 == 0 {
                        r.shield -= 1;
                    }
                }
                robot
                    .icon
                    .update_shield(shield_was, robot.hardware.shield_icon != 0);
                let r = &mut robot.registers;
                if r.energy != r.max_energy {
                    if r.energy >= OVERLOAD_ENERGY || !overloading {
                        r.energy = (r.energy + ENERGY_REGEN).min(r.max_energy);
                    } else {
                        robot.die(chronon, DeathCause::Overloaded);
                    }
                }
                let r = &mut robot.registers;
                if r.energy >= 1 {
                    r.x += r.speed_x;
                    r.y += r.speed_y;
                    r.turret_x += r.speed_x;
                    r.turret_y += r.speed_y;
                }
            }
            robot.icon.end_flash();
            self.collide(i);
            self.touch_walls(i);
        }
    }

    /// Robot-to-robot collisions for robot `i`, as VB does them: each robot
    /// takes 1 point (shield first) once per chronon and backs off its move.
    /// Robots later in the order have not moved yet, but back off anyway.
    fn collide(&mut self, i: usize) {
        for t in 0..self.robots.len() {
            if t == i || !self.robots[t].alive {
                continue;
            }
            let (a, b) = (&self.robots[i].registers, &self.robots[t].registers);
            let d2 = (a.x - b.x).pow(2) + (a.y - b.y).pow(2);
            if d2 > COLLISION_DISTANCE_SQ {
                continue;
            }
            if self.robots[i].collision.is_none() {
                // The other robot's collision sound, else this one's.
                let sound = if self.robots[t].own_sounds[usize::from(sound::COLLISION)] {
                    Sound::Robot {
                        robot: t,
                        slot: sound::COLLISION,
                    }
                } else {
                    Sound::event(
                        i,
                        &self.robots[i].own_sounds,
                        sound::COLLISION,
                        Stock::Collision,
                    )
                };
                self.sounds.push(sound);
                let robot = &mut self.robots[i];
                robot.collision = Some(t);
                robot.take_collision_hit();
                if robot.can_act() {
                    robot.undo_move();
                }
            }
            if self.robots[t].collision.is_none() {
                let other = &mut self.robots[t];
                other.collision = Some(i);
                other.take_collision_hit();
                // A robot later in the order will regenerate 2 energy
                // before its own move this chronon.
                let energy = other.registers.energy + if t > i { ENERGY_REGEN } else { 0 };
                if other.stunned == 0 && energy >= 1 {
                    other.undo_move();
                }
            }
        }
    }

    /// Wall contact for robot `i`: 5 points (shield first) every chronon it
    /// touches, and it is pushed back inside the arena.
    fn touch_walls(&mut self, i: usize) {
        let robot = &mut self.robots[i];
        let r = &mut robot.registers;
        let near = |v: i32| !(WALL_MARGIN..=ARENA_MAX - WALL_MARGIN).contains(&v);
        robot.wall = near(r.x) || near(r.y);
        if robot.wall {
            self.sounds.push(Sound::event(
                i,
                &robot.own_sounds,
                sound::COLLISION,
                Stock::Collision,
            ));
            r.damage = r.damage.min(r.damage - WALL_DAMAGE + r.shield);
            r.shield = (r.shield - WALL_DAMAGE).max(0);
            let (x, y) = (r.x.clamp(0, ARENA_MAX), r.y.clamp(0, ARENA_MAX));
            r.turret_x += x - r.x;
            r.turret_y += y - r.y;
            (r.x, r.y) = (x, y);
        }
    }

    /// Step 2: each robot runs its code.
    /// End-of-battle scoring (VB's `Peace`, `KillPoints` and
    /// `RewardPoints`). A repeat keeps its HISTORY writes but scores nothing.
    fn score(&mut self) {
        let outcomes: Vec<Outcome> = self
            .robots
            .iter()
            .map(|r| Outcome {
                team: r.team,
                death: r.death.as_ref().map(|d| {
                    let killer = r.last_hitter.map_or(d.killer, Killer::Robot);
                    (d.chronon, killer)
                }),
                overloaded: r
                    .death
                    .as_ref()
                    .is_some_and(|d| d.cause == DeathCause::Overloaded),
            })
            .collect();
        let lost = scoring::kills_taken_back(&outcomes, self.standard_scoring);
        for (r, lost) in self.robots.iter_mut().zip(lost) {
            r.registers.kills -= lost;
            r.history[31..].copy_from_slice(&r.registers.history[31..]);
        }
        if self.replaying {
            return;
        }
        let survival = scoring::survival(&outcomes);
        self.log = self
            .robots
            .iter()
            .zip(&outcomes)
            .zip(&survival.points)
            .map(|((r, o), &points)| LogLine {
                name: r.name.clone(),
                death: o.death.map(|(chronon, killer)| {
                    let killer = match killer {
                        Killer::Robot(k) => LogKiller::Robot(
                            self.robots.get(k).map_or(String::new(), |k| k.name.clone()),
                        ),
                        Killer::Overloaded => LogKiller::Overloaded,
                        Killer::Buggy => LogKiller::Bugged,
                        Killer::NoCredit => LogKiller::NoCredit,
                    };
                    (chronon, killer)
                }),
                kills: r.registers.kills,
                survival: points,
            })
            .collect();
        let n = self.robots.len();
        let all_alive = self.robots.iter().all(|r| r.alive);
        for (i, r) in self.robots.iter_mut().enumerate() {
            let h = &mut r.history;
            let kills = r.registers.kills;
            let points = survival.points[i];
            h[1] += 1;
            h[2] = kills;
            h[3] += kills;
            h[4] = points;
            h[5] += points;
            h[6] = i32::from(all_alive && n > 0);
            if let Some(t) = &survival.teammates_alive {
                h[7] = t[i];
                h[8] += t[i];
            }
            h[9] = if r.alive { r.registers.damage } else { 0 };
            h[10] = self.chronon;
            h[11] += self.chronon;
            r.score += points + kills;
        }
    }

    /// Step 4: robots that died this chronon leave the arena, and the battle
    /// starts ending once one robot or team is left.
    fn process_deaths(&mut self) {
        for i in 0..self.robots.len() {
            let died_now = self.robots[i]
                .death
                .as_ref()
                .is_some_and(|d| d.chronon == self.chronon);
            if died_now {
                self.handle_death(i);
            }
        }
        for robot in &mut self.robots {
            robot.collision = None;
        }
    }

    fn handle_death(&mut self, i: usize) {
        let robot = &mut self.robots[i];
        robot.icon.die(robot.hardware.death_icon == 1);
        self.sounds.push(Sound::event(
            i,
            &robot.own_sounds,
            sound::DEATH,
            Stock::Death,
        ));
        (robot.registers.x, robot.registers.y) = GRAVEYARD;
        // Kill credit: not for wall or collision deaths, or for killing
        // yourself or a teammate.
        if robot
            .death
            .as_ref()
            .is_some_and(|d| d.cause == DeathCause::Dead)
        {
            let r = &robot.registers;
            let by_collision = robot.collision.is_some() && r.damage + 1 > 0;
            let by_wall = robot.wall && r.damage + WALL_DAMAGE > 0;
            if let Some(killer) = robot.last_hitter.filter(|&k| k != i)
                && !by_collision
                && !by_wall
            {
                let team = robot.team;
                if team == 0 || self.robots[killer].team != team {
                    if let Some(d) = self.robots[i].death.as_mut() {
                        d.killer = Killer::Robot(killer);
                    }
                    self.robots[killer].registers.kills += 1;
                }
            }
        }
        self.robots[i].last_hitter = None;
        // Stops a dead robot showing up on DOPPLER.
        self.robots[i].registers.energy = -10;

        self.how_many_left -= 1;
        let left = self.how_many_left;
        for robot in &mut self.robots {
            if left < robot.vm.interrupts.param(Interrupt::Robots) {
                robot.vm.interrupts.queue(Interrupt::Robots);
            }
        }

        let team = self.robots[i].team;
        let teammates_left = self
            .robots
            .iter()
            .filter(|r| r.team == team && r.alive)
            .count() as i32;
        for robot in self.robots.iter_mut().filter(|r| r.team == team) {
            if teammates_left <= robot.vm.interrupts.param(Interrupt::Teammates) {
                robot.vm.interrupts.queue(Interrupt::Teammates);
            }
        }
        if teammates_left == 0 {
            self.how_many_left = 0;
        }

        if self.how_many_left <= 1 {
            // Mac 4.5.2 scoring ends a chronon sooner after a bug death and
            // two sooner after an overload.
            let early = match self.robots[i].death.as_ref().map(|d| &d.cause) {
                _ if self.standard_scoring => 0,
                Some(DeathCause::Buggy(_)) => 1,
                Some(DeathCause::Overloaded) => 2,
                _ => 0,
            };
            self.end_at = Some(self.chronon + END_DELAY - early);
            self.how_many_left = LAST_ONE_STANDING;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::vm::Instruction;

    const JUMP: i16 = 20104;
    const SYNC: i16 = 20136;
    const STORE: i16 = 20100;
    const RECALL: i16 = 20109;

    /// A robot that does nothing, forever.
    const IDLE: [i16; 3] = [SYNC, 0, JUMP];

    fn robot(code: &[i16], processor: u8) -> Robot {
        let mut robot = Robot {
            code: code.to_vec(),
            ..Robot::default()
        };
        robot.hardware.processor = processor;
        robot.hardware.energy = 100;
        robot.hardware.damage = 100;
        robot.hardware.shield = 0;
        robot
    }

    fn reg(r: Register) -> i16 {
        r.to_magic()
    }

    /// An arena with these robots, started with seed 1.
    fn arena(robots: &[Robot]) -> Arena {
        let mut arena = Arena::new();
        for r in robots {
            arena.add_robot(r);
        }
        arena.start_with_seed(1);
        arena
    }

    /// Moves robot `i` to (x, y), away from walls and others by default.
    /// Moves robot `i` to (x, y), turret tip and all.
    fn put(arena: &mut Arena, i: usize, x: i32, y: i32) {
        let r = &mut arena.robots[i].registers;
        r.turret_x += x - r.x;
        r.turret_y += y - r.y;
        (r.x, r.y) = (x, y);
    }

    fn regs(arena: &Arena, i: usize) -> &Registers {
        &arena.robots[i].registers
    }

    #[test]
    fn test_arena_creation() {
        let arena = Arena::new();
        assert_eq!(arena.robots.len(), 0);
        assert!(!arena.running);
    }

    #[test]
    fn robot_state_takes_processor_speed_from_hardware() {
        let state = RobotState::new(&robot(&[20110], 30));
        assert_eq!(state.processor_speed, 30);
    }

    #[test]
    fn looping_robots_run_one_budget_per_chronon() {
        // 0: 1  1: 0  2: JUMP -- an endless loop, like every real robot.
        let looping = [1, 0, JUMP];
        let mut arena = arena(&[robot(&looping, 10), robot(&looping, 5)]);
        put(&mut arena, 0, 100, 100);
        put(&mut arena, 1, 200, 200);

        arena.step();
        assert_eq!(arena.chronon, 1);
        // 10 instructions: (1 0 JUMP) x3, 1. 5 instructions: 1 0 JUMP 1 0.
        assert_eq!(arena.robots[0].vm.stack, vec![1, 1, 1, 1]);
        assert_eq!(arena.robots[0].vm.ip, 1);
        assert_eq!(arena.robots[1].vm.stack, vec![1, 1, 0]);
        assert_eq!(arena.robots[1].vm.ip, 2);

        arena.step();
        assert_eq!(arena.robots[0].vm.stack, vec![1, 1, 1, 1, 1, 1, 1, 0]);
        assert_eq!(arena.robots[1].vm.stack, vec![1, 1, 1, 1]);
    }

    #[test]
    fn robot_with_runtime_error_dies_buggy() {
        let plus = Instruction::Plus.to_magic();
        let mut arena = arena(&[robot(&[plus], 10), robot(&IDLE, 10), robot(&IDLE, 10)]);
        arena.step();
        assert!(!arena.robots[0].alive);
        assert!(arena.robots[1].alive && arena.robots[2].alive);
        assert!(arena.running);

        let death = arena.robots[0].death.as_ref().unwrap();
        assert_eq!(death.to_string(), "Buggy - Time: 0");
        let bug = arena.robots[0].bug().expect("bug report");
        assert_eq!((bug.robot, bug.chronon, bug.error.ip), (0, 0, 0));
        assert_eq!(
            bug.to_string(),
            "Stack underflow +\nInstruction No. 0\nRobot 0, chronon 0"
        );
        assert_eq!((regs(&arena, 0).x, regs(&arena, 0).y), GRAVEYARD);

        // A new battle revives the robot.
        arena.start_with_seed(2);
        assert!(arena.robots[0].alive && arena.robots[0].death.is_none());
    }

    #[test]
    fn robots_read_their_own_registers() {
        // CHRONON' RECALL  ID' RECALL  SYNC  0 JUMP
        let code = [
            reg(Register::Chronon),
            RECALL,
            reg(Register::Id),
            RECALL,
            SYNC,
            0,
            JUMP,
        ];
        let mut arena = arena(&[robot(&code, 10), robot(&code, 10)]);
        arena.step();
        arena.step();
        assert_eq!(arena.robots[0].vm.stack, vec![0, 0, 1, 0]);
        assert_eq!(arena.robots[1].vm.stack, vec![0, 1, 1, 1]);
    }

    #[test]
    fn start_resets_registers() {
        let mut arena = arena(&[robot(&[45, reg(Register::Aim), STORE, 0, JUMP], 10)]);
        assert_eq!(regs(&arena, 0).aim, 90);
        arena.step();
        assert_eq!(regs(&arena, 0).aim, 45);
        arena.start_with_seed(1);
        assert_eq!(regs(&arena, 0).aim, 90);
    }

    #[test]
    fn damage_interrupt_starts_at_the_damage_rating() {
        let mut r = robot(&IDLE, 10);
        r.hardware.damage = 60;
        let arena = arena(&[r]);
        assert_eq!(arena.robots[0].vm.interrupts.param(Interrupt::Damage), 60);
    }

    #[test]
    fn placement_is_random_spread_out_and_repeatable() {
        let robots = vec![robot(&IDLE, 5); 6];
        let a = arena(&robots);
        for (i, r) in a.robots.iter().enumerate() {
            let (x, y) = r.start;
            assert!((15..=285).contains(&x) && (15..=285).contains(&y));
            assert_eq!((r.registers.x, r.registers.y), (x, y));
            for other in &a.robots[..i] {
                let d = f64::from((other.start.0 - x).pow(2) + (other.start.1 - y).pow(2)).sqrt();
                assert!(d.round_ties_even() > 40.0);
            }
        }
        let b = arena(&robots);
        let starts = |a: &Arena| a.robots.iter().map(|r| r.start).collect::<Vec<_>>();
        assert_eq!(starts(&a), starts(&b));
        let mut c = arena(&robots);
        c.start_with_seed(99);
        assert_ne!(starts(&a), starts(&c));
    }

    #[test]
    fn repeat_battle_reuses_start_positions_and_random_values() {
        let code = [reg(Register::Random), RECALL, SYNC, 0, JUMP];
        let mut arena = arena(&[robot(&code, 5), robot(&IDLE, 5)]);
        let starts: Vec<_> = arena.robots.iter().map(|r| r.start).collect();
        for _ in 0..5 {
            arena.step();
        }
        let randoms = arena.robots[0].vm.stack.clone();
        assert!(randoms.iter().all(|v| (0..=360).contains(v)));

        // Repeat Battle: same start positions, same RANDOM values.
        arena.repeat();
        assert_eq!(
            arena.robots.iter().map(|r| r.start).collect::<Vec<_>>(),
            starts
        );
        for _ in 0..5 {
            arena.step();
        }
        assert_eq!(arena.robots[0].vm.stack, randoms);
    }

    #[test]
    fn energy_regenerates_two_per_chronon_up_to_max() {
        let mut arena = arena(&[robot(&IDLE, 5)]);
        put(&mut arena, 0, 150, 150);
        arena.robots[0].registers.energy = 95;
        arena.step();
        assert_eq!(regs(&arena, 0).energy, 97);
        arena.step();
        arena.step();
        assert_eq!(regs(&arena, 0).energy, 100);
    }

    #[test]
    fn robots_with_no_energy_are_frozen() {
        let code = [1, SYNC, 0, JUMP];
        let mut arena = arena(&[robot(&code, 5)]);
        put(&mut arena, 0, 150, 150);
        arena.robots[0].registers.energy = -3;
        arena.robots[0].registers.speed_x = 5;
        arena.step(); // -1: frozen
        assert!(arena.robots[0].vm.stack.is_empty());
        assert_eq!(regs(&arena, 0).x, 150);
        arena.step(); // 1: moves and runs
        assert_eq!(arena.robots[0].vm.stack, vec![1]);
        assert_eq!(regs(&arena, 0).x, 155);
    }

    #[test]
    fn overloading_kills_below_minus_200_energy() {
        let mut arena = arena(&[robot(&IDLE, 5), robot(&IDLE, 5)]);
        put(&mut arena, 0, 100, 100);
        put(&mut arena, 1, 200, 200);
        arena.robots[0].registers.energy = -201;
        arena.step();
        let death = arena.robots[0].death.as_ref().unwrap();
        assert_eq!(death.cause, DeathCause::Overloaded);
        assert_eq!(death.to_string(), "Overloaded - Time: 0");

        let mut arena2 = arena;
        arena2.overloading = false;
        arena2.start_with_seed(1);
        put(&mut arena2, 0, 100, 100);
        put(&mut arena2, 1, 200, 200);
        arena2.robots[0].registers.energy = -201;
        arena2.step();
        assert!(arena2.robots[0].alive);
        assert_eq!(regs(&arena2, 0).energy, -199);
    }

    #[test]
    fn shields_decay() {
        let mut r = robot(&IDLE, 5);
        r.hardware.shield = 25;
        let mut arena = arena(&[r]);
        put(&mut arena, 0, 150, 150);
        arena.robots[0].registers.shield = 20;
        arena.step(); // chronon 0: even, -1
        assert_eq!(regs(&arena, 0).shield, 19);
        arena.step(); // chronon 1: odd
        assert_eq!(regs(&arena, 0).shield, 19);
        // Above the hardware maximum: 2 per chronon.
        arena.robots[0].registers.shield = 30;
        arena.step();
        assert_eq!(regs(&arena, 0).shield, 28);
        arena.step();
        assert_eq!(regs(&arena, 0).shield, 26);
        arena.robots[0].registers.shield = 1;
        arena.robots[0].hardware.shield = 0;
        arena.step();
        assert_eq!(regs(&arena, 0).shield, 0);
    }

    #[test]
    fn robots_move_by_their_speed() {
        let mut arena = arena(&[robot(&IDLE, 5)]);
        put(&mut arena, 0, 150, 150);
        arena.robots[0].registers.speed_x = 3;
        arena.robots[0].registers.speed_y = -4;
        arena.step();
        assert_eq!((regs(&arena, 0).x, regs(&arena, 0).y), (153, 146));
    }

    #[test]
    fn walls_cost_five_points_and_push_back() {
        let mut arena = arena(&[robot(&IDLE, 5)]);
        put(&mut arena, 0, 295, 150);
        arena.robots[0].registers.speed_x = 10;
        arena.robots[0].hardware.shield = 25;
        arena.robots[0].registers.shield = 4;
        arena.step();
        // Shield decays to 3 first, absorbs 3 of the 5 points.
        let r = regs(&arena, 0);
        assert_eq!((r.x, r.shield, r.damage), (300, 0, 98));
        assert!(arena.robots[0].wall);
        arena.step();
        assert_eq!(regs(&arena, 0).damage, 93);
        // Inside again: no damage.
        arena.robots[0].registers.speed_x = -20;
        arena.step();
        assert!(!arena.robots[0].wall);
        assert_eq!(regs(&arena, 0).damage, 93);
    }

    #[test]
    fn wall_edges_match_vb() {
        for (x, wall) in [(9, true), (10, false), (290, false), (291, true)] {
            let mut arena = arena(&[robot(&IDLE, 5)]);
            put(&mut arena, 0, x, 150);
            arena.step();
            assert_eq!(arena.robots[0].wall, wall, "{x}");
        }
    }

    #[test]
    fn collisions_cost_one_point_and_undo_the_move() {
        let mut arena = arena(&[robot(&IDLE, 5), robot(&IDLE, 5)]);
        put(&mut arena, 0, 100, 100);
        put(&mut arena, 1, 125, 100);
        arena.robots[0].registers.speed_x = 10;
        arena.robots[1].hardware.shield = 25;
        arena.robots[1].registers.shield = 3;
        arena.step();
        // Robot 0 moved to 110 (15 apart), collided and backed off.
        assert_eq!(regs(&arena, 0).x, 100);
        assert_eq!(regs(&arena, 0).damage, 99);
        // Robot 1's shield decayed to 2, then absorbed the hit.
        assert_eq!(regs(&arena, 1).shield, 1);
        assert_eq!(regs(&arena, 1).damage, 100);
        // Collision flags are cleared at the end of each chronon.
        assert_eq!(arena.robots[0].collision, None);
    }

    #[test]
    fn robots_see_collision_wall_and_robots_registers() {
        // COLLISION' RECALL  WALL' RECALL  ROBOTS' RECALL  TEAMMATES' RECALL  FRIEND' RECALL  SYNC  0 JUMP
        let code = [
            reg(Register::Collision),
            RECALL,
            reg(Register::Wall),
            RECALL,
            reg(Register::Robots),
            RECALL,
            reg(Register::Teammates),
            RECALL,
            reg(Register::Friend),
            RECALL,
            SYNC,
            0,
            JUMP,
        ];
        let mut arena = arena(&[robot(&code, 15), robot(&IDLE, 5), robot(&IDLE, 5)]);
        arena.robots[0].team = 1;
        arena.robots[1].team = 1;
        put(&mut arena, 0, 5, 100);
        put(&mut arena, 1, 15, 100);
        put(&mut arena, 2, 200, 200);
        arena.step();
        // Colliding with a teammate, against the wall, 3 robots, 1 teammate.
        assert_eq!(arena.robots[0].vm.stack, vec![1, 1, 3, 1, 1]);
    }

    #[test]
    fn death_by_damage_and_the_battle_ends_20_chronons_later() {
        let mut arena = arena(&[robot(&IDLE, 5), robot(&IDLE, 5)]);
        put(&mut arena, 0, 100, 100);
        put(&mut arena, 1, 200, 200);
        arena.robots[1].registers.damage = 0;
        arena.step();
        assert!(!arena.robots[1].alive);
        assert_eq!(
            arena.robots[1].death.as_ref().unwrap().to_string(),
            "Dead - Time: 0"
        );
        // The chronon it died in counts: 20 chronons run in all.
        for _ in 0..18 {
            arena.step();
            assert!(arena.running);
        }
        arena.step();
        assert!(!arena.running);
        assert_eq!(arena.chronon, 20);
        assert_eq!(arena.winner, Some(0));
    }

    #[test]
    fn one_robot_battles_end_when_it_dies() {
        let mut arena = arena(&[robot(&IDLE, 5)]);
        put(&mut arena, 0, 150, 150);
        for _ in 0..50 {
            arena.step();
        }
        assert!(arena.running);
        arena.robots[0].registers.damage = 0;
        arena.step();
        for _ in 0..20 {
            arena.step();
        }
        assert!(!arena.running);
        assert_eq!(arena.winner, None);
    }

    #[test]
    fn chronon_limit_stops_at_1500() {
        let mut arena = arena(&[robot(&IDLE, 5), robot(&IDLE, 5)]);
        arena.chronon_limit = true;
        put(&mut arena, 0, 100, 100);
        put(&mut arena, 1, 200, 200);
        for _ in 0..1499 {
            arena.step();
        }
        assert!(arena.running);
        arena.step();
        assert!(!arena.running);
        assert_eq!(arena.winner, None);
    }

    #[test]
    fn deaths_queue_robots_and_teammates_interrupts() {
        let mut arena = arena(&[
            robot(&IDLE, 5),
            robot(&IDLE, 5),
            robot(&IDLE, 5),
            robot(&IDLE, 5),
        ]);
        for (i, x) in [50, 100, 150, 200].into_iter().enumerate() {
            put(&mut arena, i, x, 150);
            arena.robots[i]
                .vm
                .interrupts
                .set_handler(Interrupt::Robots, 0, 0);
        }
        arena.robots[0]
            .vm
            .interrupts
            .set_param(Interrupt::Robots, 3);
        arena.robots[1]
            .vm
            .interrupts
            .set_param(Interrupt::Robots, 2);
        arena.robots[0]
            .vm
            .interrupts
            .set_handler(Interrupt::Teammates, 1, 0);
        arena.robots[0].team = 2;
        arena.robots[3].team = 2;
        arena.robots[3].registers.damage = 0;
        arena.step();
        let kinds = |i: usize| {
            arena.robots[i]
                .vm
                .interrupts
                .queue
                .iter()
                .map(|q| q.kind)
                .collect::<Vec<_>>()
        };
        // 3 robots are left. ROBOTS fires when that is below the
        // parameter: not for robot 0 (3) or robot 1 (2). Robot 0's team
        // has 1 robot left, within TEAMMATES' default of 5.
        assert_eq!(kinds(0), vec![Interrupt::Teammates]);
        assert!(kinds(1).is_empty());
        // The default parameter is 6, so robot 2 hears it.
        assert_eq!(kinds(2), vec![Interrupt::Robots]);
    }

    #[test]
    fn last_team_standing_ends_the_battle() {
        let mut arena = arena(&[robot(&IDLE, 5), robot(&IDLE, 5), robot(&IDLE, 5)]);
        for (i, x) in [50, 150, 250].into_iter().enumerate() {
            put(&mut arena, i, x, 150);
        }
        arena.robots[0].team = 1;
        arena.robots[1].team = 1;
        arena.robots[2].team = 2;
        arena.robots[2].registers.damage = 0;
        arena.step();
        for _ in 0..20 {
            arena.step();
        }
        assert!(!arena.running);
        // Two robots are left, so there is no single winner.
        assert_eq!(arena.winner, None);
    }

    #[test]
    fn kill_credit_goes_to_the_last_hitter() {
        let mut arena = arena(&[robot(&IDLE, 5), robot(&IDLE, 5)]);
        put(&mut arena, 0, 100, 100);
        put(&mut arena, 1, 200, 200);
        arena.robots[1].registers.damage = 0;
        arena.robots[1].last_hitter = Some(0);
        arena.step();
        assert_eq!(regs(&arena, 0).kills, 1);
    }

    #[test]
    fn no_kill_credit_for_wall_deaths() {
        let mut arena = arena(&[robot(&IDLE, 5), robot(&IDLE, 5)]);
        put(&mut arena, 0, 100, 100);
        put(&mut arena, 1, 295, 200);
        arena.robots[1].registers.damage = 3;
        arena.robots[1].last_hitter = Some(0);
        arena.step();
        assert!(!arena.robots[1].alive);
        assert_eq!(regs(&arena, 0).kills, 0);
    }

    #[test]
    fn evaluation_order_alternates_between_battles() {
        let mut arena = arena(&[robot(&IDLE, 5), robot(&IDLE, 5)]);
        let first = arena.highest_to_lowest;
        arena.start_with_seed(1);
        assert_ne!(arena.highest_to_lowest, first);
    }

    #[test]
    fn wall_interrupt_fires_through_the_engine() {
        // 0: 10 WALL' SETINT  3: INTON  4: SYNC  5: 4 JUMP ... 10: 99 SYNC
        let mut code = vec![10, reg(Register::Wall), 20156, 20153, SYNC, 4, JUMP];
        code.resize(10, 20111);
        code.extend([99, SYNC, 10, JUMP]);
        let mut arena = arena(&[robot(&code, 10)]);
        put(&mut arena, 0, 150, 150);
        arena.step();
        assert!(arena.robots[0].vm.stack.is_empty());
        put(&mut arena, 0, 5, 150);
        arena.step();
        assert_eq!(arena.robots[0].vm.stack.last(), Some(&99));
    }

    // ---- Sensors ----

    /// Robot 0 runs `code` (then SYNCs forever); the others idle. Placed at
    /// the given positions after start.
    fn sensing(code: &[i16], others: &[(i32, i32)], me: (i32, i32)) -> Arena {
        let mut prog = code.to_vec();
        let loop_at = prog.len() as i16;
        prog.extend([SYNC, loop_at, JUMP]);
        let mut robots = vec![robot(&prog, 10)];
        robots.extend(others.iter().map(|_| robot(&IDLE, 5)));
        let mut arena = arena(&robots);
        put(&mut arena, 0, me.0, me.1);
        for (i, &(x, y)) in others.iter().enumerate() {
            put(&mut arena, i + 1, x, y);
        }
        arena
    }

    fn read(r: Register) -> [i16; 2] {
        [reg(r), RECALL]
    }

    #[test]
    fn range_reads_the_robot_along_aim_plus_look() {
        // AIM starts at 90 (right). Then LOOK 270 points up.
        let mut code = read(Register::Range).to_vec();
        code.extend([270, reg(Register::Look), STORE]);
        code.extend(read(Register::Range));
        code.extend([
            0,
            reg(Register::Look),
            STORE,
            180,
            reg(Register::Aim),
            STORE,
        ]);
        code.extend(read(Register::Range));
        let mut arena = sensing(&code, &[(250, 150), (150, 40), (150, 270)], (150, 150));
        arena.robots[0].processor_speed = 50;
        arena.step();
        assert_eq!(arena.robots[0].vm.stack, vec![100, 110, 120]);
    }

    #[test]
    fn range_ignores_teammates_and_dead_robots() {
        let code = read(Register::Range);
        let mut arena = sensing(&code, &[(250, 150)], (150, 150));
        arena.robots[0].team = 1;
        arena.robots[1].team = 1;
        arena.step();
        assert_eq!(arena.robots[0].vm.stack, vec![0]);

        let mut arena = sensing(&code, &[(250, 150)], (150, 150));
        arena.robots[1].alive = false;
        arena.step();
        assert_eq!(arena.robots[0].vm.stack, vec![0]);
    }

    #[test]
    fn doppler_reads_the_ranged_robots_sideways_speed() {
        let code = read(Register::Doppler);
        let mut arena = sensing(&code, &[(250, 150)], (150, 150));
        // The target moves down at 4 before robot 0 runs: across our line.
        arena.robots[1].registers.speed_y = 4;
        arena.step();
        assert_eq!(arena.robots[0].vm.stack, vec![4]);

        // Stunned targets show no doppler.
        let mut arena = sensing(&code, &[(250, 150)], (150, 150));
        arena.robots[1].registers.speed_y = 4;
        arena.robots[1].stunned = 3;
        arena.step();
        assert_eq!(arena.robots[0].vm.stack, vec![0]);
    }

    #[test]
    fn radar_sees_shots_in_the_scan_cone() {
        let code = read(Register::Radar);
        let mut arena = sensing(&code, &[(50, 50)], (150, 150));
        // A mine is on RADAR; a laser in flight is not.
        arena.shots.add(Shot::new(ShotKind::Mine, 230.0, 150.0));
        arena.shots.add(Shot::new(ShotKind::Laser, 200.0, 150.0));
        arena.step();
        assert_eq!(arena.robots[0].vm.stack, vec![80]);
    }

    #[test]
    fn nearest_gives_the_bearing_relative_to_aim() {
        let code = read(Register::Nearest);
        // Nearest robot is straight up; AIM is 90, so the bearing is 270.
        let mut arena = sensing(&code, &[(150, 100), (280, 280)], (150, 150));
        arena.step();
        assert_eq!(arena.robots[0].vm.stack, vec![270]);
        // Nearest is dead: -1.
        let mut arena = sensing(&code, &[(150, 100), (280, 280)], (150, 150));
        arena.robots[1].alive = false;
        arena.robots[1].registers.x = 150;
        arena.step();
        assert_eq!(arena.robots[0].vm.stack, vec![-1]);
    }

    #[test]
    fn nearest_needs_a_slow_processor() {
        let mut r = robot(&[reg(Register::Nearest), RECALL], 15);
        r.hardware.energy = 100;
        let mut arena = arena(&[r, robot(&IDLE, 5)]);
        arena.step();
        let bug = arena.robots[0].bug().unwrap();
        assert_eq!(
            bug.error.to_string(),
            "Processor speed to high to use NEAREST"
        );
    }

    #[test]
    fn probe_reads_the_chosen_register_of_the_ranged_robot() {
        // ENERGY' PROBE' SETPARAM  PROBE' RECALL  ID' PROBE' SETPARAM  PROBE' RECALL
        let mut code = vec![reg(Register::Energy), reg(Register::Probe), 20157];
        code.extend(read(Register::Probe));
        code.extend([reg(Register::Id), reg(Register::Probe), 20157]);
        code.extend(read(Register::Probe));
        code.extend(read(Register::Probe));
        let mut arena = sensing(&code, &[(250, 150)], (150, 150));
        arena.robots[0].hardware.probes = 1;
        arena.robots[0].processor_speed = 50;
        arena.robots[1].registers.energy = 77;
        arena.step();
        // ENERGY is 77 + 2 regenerated; the ranged robot's ID is 1.
        assert_eq!(arena.robots[0].vm.stack, vec![79, 1, 1]);
    }

    #[test]
    fn probe_needs_probe_hardware() {
        let mut arena = sensing(&read(Register::Probe), &[(250, 150)], (150, 150));
        arena.step();
        assert_eq!(
            arena.robots[0].bug().unwrap().error.to_string(),
            "Probes not enabled."
        );
    }

    #[test]
    fn range_interrupt_fires_when_an_enemy_is_in_sight() {
        // 0: 10 RANGE' SETINT  3: INTON  4: SYNC  5: 4 JUMP ... 10: 99 SYNC
        let mut code = vec![10, reg(Register::Range), 20156, 20153, SYNC, 4, JUMP];
        code.resize(10, 20111);
        code.extend([99, SYNC, 11, JUMP]);
        let mut arena = arena(&[robot(&code, 10), robot(&IDLE, 5)]);
        put(&mut arena, 0, 150, 150);
        put(&mut arena, 1, 150, 50);
        arena.step();
        assert!(arena.robots[0].vm.stack.is_empty());
        // Now the enemy is to the right, along AIM (90).
        put(&mut arena, 1, 250, 150);
        arena.step();
        assert_eq!(arena.robots[0].vm.stack.last(), Some(&99));
    }

    // ---- Weapons ----

    fn store_op(r: Register, value: i16) -> [i16; 3] {
        [value, reg(r), STORE]
    }

    fn shots(arena: &Arena) -> Vec<Shot> {
        arena.shots.iter().copied().collect()
    }

    #[test]
    fn firing_spends_energy_and_launches_a_bullet() {
        let mut arena = sensing(&store_op(Register::Fire, 20), &[(50, 50)], (150, 150));
        arena.robots[0].registers.bullet_mode = 0;
        arena.step();
        assert_eq!(regs(&arena, 0).energy, 80);
        let s = shots(&arena);
        assert_eq!(s.len(), 1);
        // Out of the muzzle 11 pixels right (AIM 90), then 12 more in the
        // shot pass. Rubber bullets do half power.
        assert_eq!(
            (s[0].kind, s[0].x.round(), s[0].y.round()),
            (ShotKind::Bullet, 173.0, 150.0)
        );
        assert_eq!((s[0].power, s[0].shooter), (10, Some(0)));
    }

    #[test]
    fn shots_are_capped_at_max_energy() {
        let mut arena = sensing(&store_op(Register::Fire, 500), &[(50, 50)], (150, 150));
        arena.robots[0].hardware.bullets = 1;
        arena.robots[0].registers.bullet_mode = 1;
        arena.step();
        assert_eq!(regs(&arena, 0).energy, 0);
        assert_eq!(shots(&arena)[0].power, 100);
    }

    #[test]
    fn weapons_need_their_hardware() {
        for (r, msg) in [
            (Register::Missile, "Missiles not enabled."),
            (Register::MegaNuke, "TacNukes not enabled."),
            (Register::Laser, "Lasers not enabled."),
        ] {
            let mut arena = sensing(&store_op(r, 10), &[(50, 50)], (150, 150));
            arena.step();
            assert_eq!(arena.robots[0].bug().unwrap().error.to_string(), msg);
        }
    }

    #[test]
    fn moving_first_stops_the_shot_but_not_the_cost() {
        let mut code = store_op(Register::MoveX, 5).to_vec();
        code.extend(store_op(Register::Fire, 20));
        let mut arena = sensing(&code, &[(50, 50)], (150, 150));
        arena.step();
        assert_eq!(regs(&arena, 0).energy, 70);
        assert!(shots(&arena).is_empty());
    }

    #[test]
    fn a_bullet_kill_credits_the_shooter() {
        let mut arena = sensing(&store_op(Register::Fire, 50), &[(150, 150)], (100, 150));
        arena.robots[0].registers.bullet_mode = 1;
        arena.robots[1].registers.damage = 10;
        // Muzzle at 111, then 123, 135, 147: a hit in chronon 2, damage in 3.
        for _ in 0..3 {
            arena.step();
        }
        assert!(arena.robots[1].alive);
        arena.step();
        assert!(!arena.robots[1].alive);
        assert_eq!(regs(&arena, 0).kills, 1);
    }

    #[test]
    fn lasers_hit_the_ranged_robot_a_chronon_later() {
        let mut arena = sensing(&store_op(Register::Laser, 30), &[(250, 150)], (150, 150));
        arena.robots[0].hardware.lasers = 1;
        arena.step();
        assert_eq!(regs(&arena, 0).energy, 70);
        let s = shots(&arena);
        // On RADAR at the target less the turret offset (10 right).
        assert_eq!(
            (s[0].kind, s[0].x, s[0].y),
            (
                ShotKind::Hit(super::super::shots::Hit::Damage(1)),
                240.0,
                150.0
            )
        );
        let before = regs(&arena, 1).damage;
        arena.step();
        assert_eq!(regs(&arena, 1).damage, before - 6);
    }

    /// The hit, block and death flags all off; `on` picks which to set.
    fn icon_flags(arena: &mut Arena, i: usize, on: &[&str]) {
        let hw = &mut arena.robots[i].hardware;
        for (name, flag) in [
            ("shield", &mut hw.shield_icon),
            ("death", &mut hw.death_icon),
            ("hit", &mut hw.hit_icon),
            ("block", &mut hw.block_icon),
            ("collision", &mut hw.collision_icon),
        ] {
            *flag = u8::from(on.contains(&name));
        }
    }

    #[test]
    fn icon_instructions_choose_the_icon() {
        let icon6 = Instruction::Icon(6).to_magic();
        let mut arena = arena(&[robot(&[icon6, SYNC, 1, JUMP], 5), robot(&IDLE, 5)]);
        put(&mut arena, 0, 100, 100);
        put(&mut arena, 1, 200, 200);
        assert_eq!(arena.robots[0].icon.shown, icon_state::STANDARD);
        arena.step();
        assert_eq!(arena.robots[0].icon.shown, 6);
    }

    #[test]
    fn a_landing_shot_flashes_the_hit_or_block_icon_for_a_chronon() {
        for (shield, slot) in [(0, icon_state::HIT), (50, icon_state::BLOCK)] {
            let mut arena = sensing(&store_op(Register::Laser, 30), &[(250, 150)], (150, 150));
            arena.robots[0].hardware.lasers = 1;
            icon_flags(&mut arena, 1, &["hit", "block"]);
            arena.robots[1].registers.shield = shield;
            arena.step();
            assert_eq!(arena.robots[1].icon.shown, icon_state::STANDARD);
            arena.step();
            assert_eq!(arena.robots[1].icon.shown, slot);
            arena.step();
            assert_ne!(arena.robots[1].icon.shown, slot);
        }
        // Without the flag, no flash.
        let mut arena = sensing(&store_op(Register::Laser, 30), &[(250, 150)], (150, 150));
        arena.robots[0].hardware.lasers = 1;
        icon_flags(&mut arena, 1, &[]);
        arena.step();
        arena.step();
        assert_eq!(arena.robots[1].icon.shown, icon_state::STANDARD);
    }

    #[test]
    fn collisions_flash_and_shields_switch_the_icon() {
        let mut arena = arena(&[robot(&IDLE, 5), robot(&IDLE, 5)]);
        put(&mut arena, 0, 100, 100);
        put(&mut arena, 1, 110, 100);
        icon_flags(&mut arena, 0, &["collision"]);
        icon_flags(&mut arena, 1, &["shield"]);
        arena.robots[1].registers.shield = 10;
        arena.step();
        assert_eq!(arena.robots[0].icon.shown, icon_state::COLLISION);
        assert_eq!(arena.robots[1].icon.shown, icon_state::SHIELD);
    }

    #[test]
    fn dying_shows_the_death_icon_where_the_robot_died() {
        let mut arena = arena(&[robot(&IDLE, 5), robot(&IDLE, 5), robot(&IDLE, 5)]);
        put(&mut arena, 0, 100, 100);
        put(&mut arena, 1, 200, 200);
        put(&mut arena, 2, 50, 250);
        icon_flags(&mut arena, 1, &["death"]);
        icon_flags(&mut arena, 2, &[]);
        arena.robots[1].registers.damage = 0;
        arena.robots[2].registers.damage = 0;
        arena.step();
        let death = arena.robots[1].death.as_ref().unwrap();
        assert_eq!(death.at, (200, 200));
        assert_eq!(arena.robots[1].icon.shown, icon_state::DEATH);
        assert_eq!(arena.robots[2].icon.shown, icon_state::STANDARD);
    }

    #[test]
    fn lasers_and_drones_need_a_target() {
        let mut arena = sensing(&store_op(Register::Drone, 30), &[(50, 50)], (150, 150));
        arena.robots[0].hardware.drones = 1;
        arena.step();
        assert_eq!(regs(&arena, 0).energy, 100);
        assert!(shots(&arena).is_empty());

        let mut arena = sensing(&store_op(Register::Drone, 30), &[(250, 150)], (150, 150));
        arena.robots[0].hardware.drones = 1;
        arena.step();
        let s = shots(&arena);
        assert_eq!(
            (s[0].kind, s[0].target, s[0].power, s[0].fire_time),
            (ShotKind::Drone, 1, 15, 100)
        );
    }

    #[test]
    fn bullet_fires_one_normal_bullet_from_explosive_hardware() {
        let mut code = store_op(Register::Bullet, 10).to_vec();
        code.extend(store_op(Register::Fire, 10));
        let mut arena = sensing(&code, &[(50, 50)], (150, 150));
        arena.robots[0].processor_speed = 50;
        arena.robots[0].registers.bullet_mode = 2;
        arena.step();
        let kinds: Vec<_> = shots(&arena).iter().map(|s| s.kind).collect();
        assert_eq!(kinds, vec![ShotKind::Bullet, ShotKind::ExplosiveBullet]);
    }

    #[test]
    fn the_turret_tip_follows_aim_and_moves() {
        let mut code = store_op(Register::Aim, 0).to_vec();
        code.extend(store_op(Register::MoveX, 5));
        let mut arena = sensing(&code, &[(50, 50)], (150, 150));
        arena.step();
        let r = regs(&arena, 0);
        assert_eq!((r.turret_x, r.turret_y), (155, 140));
    }

    // ---- SIGNAL and scoring ----

    const SETINT: i16 = 20156;
    const SETPARAM: i16 = 20157;
    const INTON: i16 = 20153;

    #[test]
    fn signal_is_shared_by_a_team_on_a_channel() {
        let mut send = store_op(Register::Signal, 42).to_vec();
        send.extend([SYNC, 3, JUMP]);
        let read = [SYNC, reg(Register::Signal), RECALL, SYNC, 4, JUMP];
        let mut arena = arena(&[robot(&send, 10), robot(&read, 10), robot(&read, 10)]);
        arena.robots[0].team = 1;
        arena.robots[1].team = 1;
        arena.robots[2].team = 2;
        arena.step();
        arena.step();
        assert_eq!(arena.robots[1].vm.stack, vec![42]);
        assert_eq!(arena.robots[2].vm.stack, vec![0]);
        assert_eq!(arena.signals[0][0], 42);
    }

    #[test]
    fn robots_without_a_team_cannot_signal() {
        let mut send = store_op(Register::Signal, 42).to_vec();
        send.extend(read(Register::Signal));
        let mut arena = sensing(&send, &[(50, 50)], (150, 150));
        arena.step();
        assert_eq!(arena.robots[0].vm.stack, vec![0]);
        assert_eq!(arena.signals, [[0; 10]; 3]);
    }

    #[test]
    fn signal_interrupts_teammates_watching_the_channel() {
        // 0: 10 SIGNAL' SETINT  3: 1 SIGNAL' SETPARAM  6: INTON  7: SYNC 7 JUMP
        // 10: 99 SYNC 11 JUMP
        let s = reg(Register::Signal);
        let listen = [
            10, s, SETINT, 1, s, SETPARAM, INTON, SYNC, 7, JUMP, 99, SYNC, 11, JUMP,
        ];
        let mut send = vec![SYNC];
        send.extend(store_op(Register::Signal, 5));
        send.extend([SYNC, 4, JUMP]);
        let mut arena = arena(&[robot(&send, 10), robot(&listen, 10)]);
        arena.robots[0].team = 1;
        arena.robots[1].team = 1;
        for _ in 0..3 {
            arena.step();
        }
        assert_eq!(arena.robots[1].vm.stack.last(), Some(&99));
    }

    #[test]
    fn a_duel_win_scores_survival_plus_kills() {
        let mut arena = sensing(&store_op(Register::Fire, 50), &[(150, 150)], (100, 150));
        arena.robots[0].registers.bullet_mode = 1;
        arena.robots[1].registers.damage = 10;
        while arena.running {
            arena.step();
        }
        let (a, b) = (&arena.robots[0], &arena.robots[1]);
        assert_eq!((a.score, b.score), (2, 0));
        // Battles, kills, total kills, survival points, total, all survived,
        // damage left.
        assert_eq!(&a.history[1..=6], &[1, 1, 1, 1, 1, 0]);
        assert_eq!(a.history[9], 100);
        assert_eq!(b.history[9], 0);
        assert_eq!(a.history[10], arena.chronon);
        // Robot 1 died in chronon 3; the battle ran 20 more.
        assert_eq!(arena.chronon, 3 + END_DELAY);
    }

    #[test]
    fn history_carries_over_and_repeats_score_nothing() {
        let h = reg(Register::History);
        let code = [31, h, SETPARAM, 7, h, STORE, SYNC, 6, JUMP];
        let mut arena = arena(&[robot(&code, 10), robot(&IDLE, 5)]);
        arena.step();
        arena.finish();
        assert_eq!(arena.robots[0].score, 1);
        assert_eq!(arena.robots[0].history[31], 7);
        assert_eq!(arena.robots[0].history[6], 1);

        // A repeat sees HISTORY as the first battle did, and scores nothing.
        arena.repeat();
        assert_eq!(arena.robots[0].registers.history[31], 0);
        assert_eq!(arena.robots[0].registers.history[1], 0);
        arena.finish();
        assert_eq!(arena.robots[0].score, 1);
        assert_eq!(arena.robots[0].history[1], 1);

        // The next new battle sees the updated HISTORY. Like VB's
        // `resetcustom`, the repeat put 31–50 back to their start values, and
        // this robot never ran in it to write 7 again.
        arena.start_with_seed(2);
        assert_eq!(arena.robots[0].registers.history[1], 1);
        assert_eq!(arena.robots[0].registers.history[31], 0);
        arena.finish();
        assert_eq!(arena.robots[0].score, 2);
        arena.reset_history();
        assert_eq!((arena.robots[0].score, arena.robots[0].history[1]), (0, 0));
    }

    #[test]
    fn the_history_summary_shows_the_last_battle_and_totals() {
        let mut arena = sample_arena(3);
        assert_eq!(arena.history_summary().battles, 0);
        for seed in [3, 4] {
            arena.start_with_seed(seed);
            while arena.running {
                arena.step();
            }
        }
        let s = arena.history_summary();
        assert_eq!(s.battles, 2);
        assert_eq!(s.last_chronons, arena.chronon);
        assert!(s.all_chronons > s.last_chronons);
        assert_eq!(s.rows.len(), 4);
        for (row, r) in s.rows.iter().zip(&arena.robots) {
            assert_eq!(row.name, r.name);
            assert_eq!(row.score, r.score);
            // Each battle's score is its survival points plus its kills.
            assert_eq!(row.score, row.total_survival + row.total_kills);
            assert!(row.total_survival >= row.survival);
        }
    }

    #[test]
    fn records_carry_scores_and_history_into_a_rebuilt_arena() {
        let mut arena = sample_arena(3);
        while arena.running {
            arena.step();
        }
        let before = arena.history_summary();
        let mut rebuilt = Arena::new();
        for r in &arena.robots {
            rebuilt.add_robot(&Robot {
                name: r.name.clone(),
                code: r.vm.code.clone(),
                hardware: r.hardware.clone(),
                ..Robot::default()
            });
        }
        rebuilt.restore_records(arena.records());
        assert_eq!(rebuilt.history_summary(), before);
        rebuilt.start_with_seed(9);
        assert_eq!(
            rebuilt.robots[0].registers.history[1],
            arena.robots[0].history[1]
        );
    }

    #[test]
    fn mac_scoring_ends_sooner_after_a_bug_death() {
        for (standard, end) in [(true, 20), (false, 19)] {
            let mut arena = arena(&[robot(&IDLE, 5), robot(&[], 5)]);
            arena.standard_scoring = standard;
            arena.step();
            assert!(arena.robots[1].bug().is_some());
            assert_eq!(arena.end_at, Some(end));
        }
    }

    #[test]
    fn preferences_map_onto_the_battle_settings() {
        let mut arena = Arena::new();
        let prefs = Preferences {
            scoring_system: true,
            chronon_limit: true,
            move_and_shoot: true,
            overload_enabled: true,
            ..Preferences::default()
        };
        arena.apply_preferences(&prefs);
        assert!(!arena.standard_scoring && arena.chronon_limit);
        assert!(!arena.move_and_shoot && !arena.overloading);
        arena.apply_preferences(&Preferences {
            scoring_system: false,
            chronon_limit: false,
            move_and_shoot: false,
            overload_enabled: false,
            ..prefs
        });
        assert!(arena.standard_scoring && !arena.chronon_limit);
        assert!(arena.move_and_shoot && arena.overloading);
    }

    fn i(instruction: Instruction) -> i16 {
        instruction.to_magic()
    }

    fn sample_arena(seed: u32) -> Arena {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/robots");
        let mut arena = Arena::new();
        for name in [
            "Zolad Alive.RWR",
            "CHANGER 2.RWR",
            "JEST.ALT.RWR",
            "5 drop 5.RWR",
        ] {
            arena.add_robot(&crate::arena::robot::read_robot_file(&dir.join(name)).unwrap());
        }
        arena.start_with_seed(seed);
        arena
    }

    /// Everything about a battle the debugger must not change.
    fn battle_summary(arena: &Arena) -> String {
        let robots: Vec<String> = arena
            .robots
            .iter()
            .map(|r| {
                format!(
                    "{:?} {:?} {:?} {} {:?} {}",
                    r.registers, r.death, r.vm.stack, r.vm.ip, r.history, r.score
                )
            })
            .collect();
        format!(
            "{} {:?} {:?}\n{}",
            arena.chronon,
            arena.winner,
            arena.shots,
            robots.join("\n")
        )
    }

    #[test]
    fn stopping_for_the_debugger_does_not_change_the_battle() {
        for seed in [1, 7, 99] {
            let mut plain = sample_arena(seed);
            let mut debugged = sample_arena(seed);
            debugged.debug = Some(Debugging {
                robot: 1,
                from_chronon: 0,
            });
            let mut pauses = 0;
            while plain.running {
                plain.step();
                loop {
                    match debugged.advance() {
                        Advance::Chronon => break,
                        Advance::Paused(_) => pauses += 1,
                    }
                }
                assert_eq!(
                    battle_summary(&plain),
                    battle_summary(&debugged),
                    "seed {seed}"
                );
            }
            assert!(!debugged.running);
            assert!(pauses > 100, "seed {seed}: {pauses} pauses");
        }
    }

    #[test]
    fn the_debugger_stops_before_each_instruction() {
        // 1 DROP 2 DROP 0 JUMP, five instructions a chronon.
        let code = [
            1,
            i(Instruction::Drop),
            2,
            i(Instruction::Drop),
            0,
            i(Instruction::Jump),
        ];
        let mut arena = arena(&[robot(&code, 5), robot(&code, 5)]);
        arena.debug = Some(Debugging {
            robot: 1,
            from_chronon: 0,
        });
        let mut ips = Vec::new();
        loop {
            match arena.advance() {
                Advance::Paused(Pause::Instruction) => {
                    assert!(arena.mid_chronon());
                    ips.push(arena.robots[1].vm.ip);
                }
                Advance::Paused(p) => panic!("{p:?}"),
                Advance::Chronon => break,
            }
        }
        assert_eq!(ips, [0, 1, 2, 3, 4]);
        assert!(!arena.mid_chronon());
        assert_eq!(arena.chronon, 1);
        // Stepping a chronon at a time: no stops until `from_chronon`.
        arena.debug = Some(Debugging {
            robot: 1,
            from_chronon: 3,
        });
        assert_eq!(arena.advance(), Advance::Chronon);
        assert_eq!(arena.advance(), Advance::Chronon);
        assert_eq!(arena.advance(), Advance::Paused(Pause::Instruction));
        assert_eq!(arena.chronon, 3);
        // 15 instructions round a 6-instruction loop.
        assert_eq!(arena.robots[1].vm.ip, 3);
    }

    #[test]
    fn debug_instructions_start_the_debugger_only_when_allowed() {
        // DEBUG 1 DROP 0 JUMP
        let code = [
            i(Instruction::Debug),
            1,
            i(Instruction::Drop),
            0,
            i(Instruction::Jump),
        ];
        let mut arena = arena(&[robot(&code, 5), robot(&[0, i(Instruction::Jump)], 5)]);
        arena.step();
        assert_eq!(arena.debug, None);
        arena.debug_instruction = true;
        // The robot stops at the instruction after DEBUG.
        assert_eq!(arena.advance(), Advance::Paused(Pause::Instruction));
        assert_eq!(
            arena.debug,
            Some(Debugging {
                robot: 0,
                from_chronon: 1
            })
        );
        assert_eq!(arena.robots[0].vm.ip, 1);
        // A DEBUG in the debugged robot stops a chronon-at-a-time run (in
        // the next chronon, when it comes round again).
        arena.debug = Some(Debugging {
            robot: 0,
            from_chronon: 100,
        });
        assert_eq!(arena.advance(), Advance::Chronon);
        assert_eq!(arena.advance(), Advance::Paused(Pause::Instruction));
        assert_eq!(arena.robots[0].vm.ip, 1);
        assert_eq!(arena.debug.unwrap().from_chronon, 2);
    }

    #[test]
    fn the_debugger_stops_for_frozen_and_crashed_robots() {
        let mut arena = arena(&[
            robot(&[0, i(Instruction::Jump)], 5),
            robot(&[0, i(Instruction::Jump)], 5),
        ]);
        arena.debug = Some(Debugging {
            robot: 0,
            from_chronon: 0,
        });
        arena.robots[0].stunned = 2;
        assert_eq!(arena.advance(), Advance::Paused(Pause::Frozen));
        assert_eq!(arena.advance(), Advance::Chronon);
        // 1 0 / divides by zero.
        let mut arena = arena_with_crash();
        arena.debug = Some(Debugging {
            robot: 0,
            from_chronon: 0,
        });
        let mut last = None;
        while let Advance::Paused(p) = arena.advance() {
            last = Some(p);
        }
        assert_eq!(last, Some(Pause::Crashed));
        assert!(arena.robots[0].bug().is_some());
    }

    #[test]
    fn robots_can_be_picked_up_and_moved() {
        let mut arena = sample_arena(5);
        arena.step();
        let (x, y) = (arena.robots[1].registers.x, arena.robots[1].registers.y);
        let turret = (
            arena.robots[1].registers.turret_x,
            arena.robots[1].registers.turret_y,
        );
        assert_eq!(
            arena.robot_at(f64::from(x) + 6.0, f64::from(y) - 6.0),
            Some(1)
        );
        // 10 pixels or more away is a miss.
        assert_ne!(arena.robot_at(f64::from(x) + 10.0, f64::from(y)), Some(1));
        assert_eq!(arena.robot_at(-50.0, -50.0), None);
        assert!(arena.move_robot(1, 150, 40));
        let r = &arena.robots[1].registers;
        assert_eq!((r.x, r.y), (150, 40));
        assert_eq!(
            (r.turret_x, r.turret_y),
            (turret.0 + 150 - x, turret.1 + 40 - y)
        );
        // Kept inside the arena.
        assert!(arena.move_robot(1, -30, 900));
        let r = &arena.robots[1].registers;
        assert_eq!((r.x, r.y), (0, ARENA_MAX));
        // The battle goes on from there.
        arena.step();
        assert!(arena.running || arena.chronon > 1);
        // Dead robots stay put, and can't be picked up.
        arena.robots[2].alive = false;
        let (x2, y2) = (arena.robots[2].registers.x, arena.robots[2].registers.y);
        assert!(!arena.move_robot(2, 100, 100));
        assert_ne!(arena.robot_at(f64::from(x2), f64::from(y2)), Some(2));
    }

    #[test]
    fn a_repeat_can_stop_at_a_chosen_chronon() {
        // Two copies of the same battle, each fought to chronon 40 and
        // ended, then repeated: one plainly, one stopped for the debugger
        // at chronon 40 (Repeat and Debug Before Crash).
        let mut plain = sample_arena(5);
        let mut debugged = sample_arena(5);
        for arena in [&mut plain, &mut debugged] {
            for _ in 0..40 {
                arena.step();
            }
            arena.finish();
            arena.repeat();
        }
        debugged.debug = Some(Debugging {
            robot: 2,
            from_chronon: 40,
        });
        let mut stops = 0;
        while debugged.chronon <= 40 {
            match debugged.advance() {
                Advance::Chronon => plain.step(),
                Advance::Paused(_) => {
                    stops += 1;
                    assert_eq!(debugged.chronon, 40);
                }
            }
        }
        assert!(stops > 0);
        assert_eq!(battle_summary(&plain), battle_summary(&debugged));
    }

    #[test]
    fn robots_make_the_sounds_of_what_they_do() {
        use crate::arena::sound::{Sound, Stock};
        // Fires a missile, plays its sounds 4 and 5 (it only has 4), beeps.
        let code = [
            10,
            reg(Register::Missile),
            STORE,
            i(Instruction::Sound(4)),
            i(Instruction::Sound(5)),
            i(Instruction::Beep),
            SYNC,
            0,
            JUMP,
        ];
        let mut shooter = robot(&code, 10);
        shooter.hardware.missiles = 1;
        shooter.sounds[4] = Some(b"RIFF".to_vec());
        let mut arena = arena(&[shooter, robot(&IDLE, 5)]);
        put(&mut arena, 0, 100, 100);
        put(&mut arena, 1, 200, 250);
        arena.sounds.clear();
        arena.step();
        assert_eq!(
            arena.sounds.take(),
            vec![
                Sound::Stock(Stock::Missile),
                Sound::Robot { robot: 0, slot: 4 },
                Sound::Stock(Stock::Beep),
            ]
        );
    }

    #[test]
    fn a_robots_death_sound_replaces_the_stock_one() {
        use crate::arena::sound::{Sound, Stock};
        let crash = [1, 0, i(Instruction::Division)];
        let mut own = robot(&crash, 5);
        own.sounds[0] = Some(b"RIFF".to_vec());
        let mut arena = arena(&[own, robot(&crash, 5), robot(&IDLE, 5)]);
        for (n, (x, y)) in [(60, 60), (150, 150), (240, 240)].into_iter().enumerate() {
            put(&mut arena, n, x, y);
        }
        arena.sounds.clear();
        arena.step();
        let sounds = arena.sounds.take();
        assert!(sounds.contains(&Sound::Robot { robot: 0, slot: 0 }));
        assert!(sounds.contains(&Sound::Stock(Stock::Death)));
    }

    #[test]
    fn touching_a_wall_sounds_every_chronon() {
        use crate::arena::sound::{Sound, Stock};
        let mut arena = arena(&[robot(&IDLE, 5), robot(&IDLE, 5)]);
        put(&mut arena, 0, 2, 150);
        put(&mut arena, 1, 200, 150);
        arena.robots[0].registers.damage = 1000;
        for _ in 0..3 {
            arena.sounds.clear();
            arena.step();
            assert_eq!(arena.sounds.take(), vec![Sound::Stock(Stock::Collision)]);
        }
    }

    fn arena_with_crash() -> Arena {
        let crash = [1, 0, i(Instruction::Division)];
        arena(&[robot(&crash, 5), robot(&[0, i(Instruction::Jump)], 5)])
    }

    #[test]
    fn readings_match_what_the_robot_recalls() {
        let mut arena = arena(&[
            robot(&[0, i(Instruction::Jump)], 5),
            robot(&[0, i(Instruction::Jump)], 5),
        ]);
        put(&mut arena, 0, 100, 150);
        put(&mut arena, 1, 200, 150);
        arena.robots[0].registers.aim = 90;
        let r = arena.readings(0);
        assert_eq!(r.ranging, Some(1));
        assert!(r.range > 0);
        arena.robots[0].registers.aim = 270;
        assert_eq!(arena.readings(0).ranging, None);
    }
}
