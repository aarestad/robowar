use super::interrupts::Interrupts;
use super::registers::Registers;
use super::robot::{Robot, RobotHardware};
use super::vm::{Vm, VmError};
use std::collections::VecDeque;

const ARENA_SIZE: i32 = 300;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Direction {
    Up = 0,
    Right = 1,
    Down = 2,
    Left = 3,
}

impl Direction {
    pub fn to_radians(&self) -> f64 {
        match self {
            Direction::Up => 0.0,
            Direction::Right => std::f64::consts::FRAC_PI_2,
            Direction::Down => std::f64::consts::PI,
            Direction::Left => 3.0 * std::f64::consts::FRAC_PI_2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Weapon {
    None,
    Bullet,
    Missile,
    Hellbore,
    Laser,
    Mine,
    TacNuke,
    Stunner,
    Drone,
    MegaNuke,
}

#[derive(Debug, Clone)]
pub struct Shot {
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub weapon: Weapon,
    pub owner: usize,
    pub damage: i32,
    pub lifetime: i32,
}

#[derive(Debug, Clone)]
pub struct RobotState {
    pub x: f64,
    pub y: f64,
    pub direction: Direction,
    pub energy: i32,
    pub damage: i32,
    pub shield: i32,
    pub alive: bool,
    /// Instructions the robot may execute per chronon (its Hardware Store
    /// processor speed: 5, 10, 15, 30 or 50).
    pub processor_speed: u32,
    pub vm: Vm,
    /// The robot's registers, as RoboTalk sees them. (The engine's own
    /// fields above still duplicate some of this; P2 folds them together.)
    pub registers: Registers,
    /// The robot's Hardware Store choices, to reset its registers with.
    pub hardware: RobotHardware,
    /// Set when the robot crashed ("buggy" in RoboWar 5).
    pub bug: Option<BugReport>,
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

impl RobotState {
    pub fn new(robot: &Robot, start_x: f64, start_y: f64, direction: Direction) -> Self {
        Self {
            x: start_x,
            y: start_y,
            direction,
            energy: robot.hardware.energy as i32,
            damage: 0,
            shield: 0,
            alive: true,
            processor_speed: u32::from(robot.hardware.processor),
            vm: Vm::new(),
            registers: Registers::for_robot(&robot.hardware, 0),
            hardware: robot.hardware.clone(),
            bug: None,
        }
    }
}

impl RobotState {
    /// Puts the robot's registers and interrupts back to their
    /// start-of-battle values.
    fn reset_registers(&mut self, id: usize) {
        self.registers = Registers {
            x: self.x as i32,
            y: self.y as i32,
            ..Registers::for_robot(&self.hardware, id as i32)
        };
        self.vm.interrupts = Interrupts::new(self.registers.damage);
    }
}

pub struct Arena {
    pub robots: Vec<RobotState>,
    pub shots: VecDeque<Shot>,
    pub chronon: i32,
    pub max_chronons: i32,
    pub running: bool,
    pub winner: Option<usize>,
}

impl Arena {
    pub fn new() -> Self {
        Self {
            robots: Vec::new(),
            shots: VecDeque::new(),
            chronon: 0,
            max_chronons: 10000,
            running: false,
            winner: None,
        }
    }

    pub fn add_robot(&mut self, robot: &Robot, position: usize) {
        let (x, y, dir) = match position {
            0 => (50.0, 50.0, Direction::Down),
            1 => (250.0, 50.0, Direction::Down),
            2 => (50.0, 250.0, Direction::Up),
            3 => (250.0, 250.0, Direction::Up),
            4 => (150.0, 50.0, Direction::Down),
            5 => (150.0, 250.0, Direction::Up),
            _ => (150.0, 150.0, Direction::Down),
        };

        let mut state = RobotState::new(robot, x, y, dir);
        state.vm.code = robot.code.clone();
        state.reset_registers(self.robots.len());
        self.robots.push(state);
    }

    pub fn start(&mut self) {
        self.chronon = 0;
        self.running = true;
        self.winner = None;
        self.shots.clear();

        for (idx, robot) in self.robots.iter_mut().enumerate() {
            robot.vm.reset();
            robot.reset_registers(idx);
            robot.alive = true;
            robot.bug = None;
        }
    }

    pub fn step(&mut self) {
        if !self.running {
            return;
        }

        self.chronon += 1;

        for (idx, robot) in self.robots.iter_mut().enumerate() {
            if !robot.alive {
                continue;
            }

            robot.registers.start_chronon(self.chronon);
            robot
                .vm
                .run_chronon(robot.processor_speed, &mut robot.registers);
            Self::check_bug(robot, idx, self.chronon);
        }

        self.update_shots();
        self.check_collisions();
        self.check_winner();
    }

    pub fn step_instruction_all(&mut self) {
        if !self.running {
            return;
        }

        for (idx, robot) in self.robots.iter_mut().enumerate() {
            if !robot.alive || robot.vm.error.is_some() {
                continue;
            }

            robot.vm.step_instruction(&mut robot.registers);
            Self::check_bug(robot, idx, self.chronon);
        }

        if self.chronon == 0 {
            self.chronon = 1;
        }
    }

    /// Kills a robot whose VM has crashed, and records why.
    fn check_bug(robot: &mut RobotState, idx: usize, chronon: i32) {
        if let Some(error) = robot.vm.error {
            let report = BugReport {
                robot: idx,
                chronon,
                error,
            };
            log::warn!("Robot crashed: {report}");
            robot.bug = Some(report);
            robot.alive = false;
        }
    }

    /// Advances the battle by one chronon (used by the debugger).
    pub fn step_chronon(&mut self) {
        self.step();
    }

    fn update_shots(&mut self) {
        for shot in &mut self.shots {
            shot.x += shot.vx;
            shot.y += shot.vy;
            shot.lifetime -= 1;
        }

        self.shots.retain(|s| {
            s.lifetime > 0
                && s.x >= 0.0
                && s.x < ARENA_SIZE as f64
                && s.y >= 0.0
                && s.y < ARENA_SIZE as f64
        });
    }

    fn check_collisions(&mut self) {
        for (idx, robot) in self.robots.iter_mut().enumerate() {
            if !robot.alive {
                continue;
            }

            if robot.x < 0.0
                || robot.x >= ARENA_SIZE as f64
                || robot.y < 0.0
                || robot.y >= ARENA_SIZE as f64
            {
                robot.alive = false;
                robot.damage = 1000;
            }

            for shot in &self.shots {
                if shot.owner == idx {
                    continue;
                }

                let dx = robot.x - shot.x;
                let dy = robot.y - shot.y;
                let dist = (dx * dx + dy * dy).sqrt();

                if dist < 10.0 {
                    robot.damage += shot.damage;
                    if robot.shield > 0 {
                        robot.shield -= shot.damage / 2;
                        if robot.shield < 0 {
                            robot.damage = -robot.shield;
                            robot.shield = 0;
                        }
                    }

                    if robot.damage >= robot.energy {
                        robot.alive = false;
                    }
                }
            }
        }
    }

    fn check_winner(&mut self) {
        let alive_count = self.robots.iter().filter(|r| r.alive).count();

        if alive_count <= 1 {
            self.running = false;
            self.winner = self.robots.iter().position(|r| r.alive);
        }

        if self.chronon >= self.max_chronons {
            self.running = false;
            let max_energy = self.robots.iter().map(|r| r.energy - r.damage).max();
            if let Some(max) = max_energy {
                self.winner = self.robots.iter().position(|r| r.energy - r.damage == max);
            }
        }
    }

    pub fn fire_weapon(&mut self, robot_idx: usize, weapon: Weapon, power: i32) {
        if robot_idx >= self.robots.len() {
            return;
        }

        let robot = &self.robots[robot_idx];
        if !robot.alive {
            return;
        }

        let (vx, vy) = match robot.direction {
            Direction::Up => (0.0, -power as f64),
            Direction::Right => (power as f64, 0.0),
            Direction::Down => (0.0, power as f64),
            Direction::Left => (-power as f64, 0.0),
        };

        let damage = match weapon {
            Weapon::Bullet => 10,
            Weapon::Missile => 30,
            Weapon::Hellbore => 50,
            Weapon::Laser => 5,
            Weapon::Mine => 0,
            Weapon::TacNuke => 100,
            Weapon::Stunner => 0,
            Weapon::Drone => 20,
            Weapon::MegaNuke => 200,
            Weapon::None => 0,
        };

        let shot = Shot {
            x: robot.x,
            y: robot.y,
            vx,
            vy,
            weapon,
            owner: robot_idx,
            damage,
            lifetime: 100,
        };

        self.shots.push_back(shot);
    }
}

impl Default for Arena {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::vm::Instruction;

    const JUMP: i16 = 20104;

    fn robot(code: &[i16], processor: u8) -> Robot {
        let mut robot = Robot::default();
        robot.code = code.to_vec();
        robot.hardware.processor = processor;
        robot
    }

    #[test]
    fn test_arena_creation() {
        let arena = Arena::new();
        assert_eq!(arena.robots.len(), 0);
        assert!(!arena.running);
    }

    #[test]
    fn robot_state_takes_processor_speed_from_hardware() {
        let state = RobotState::new(&robot(&[20110], 30), 0.0, 0.0, Direction::Up);
        assert_eq!(state.processor_speed, 30);
    }

    #[test]
    fn looping_robots_run_one_budget_per_chronon() {
        // 0: 1  1: 0  2: JUMP -- an endless loop, like every real robot.
        let looping = [1, 0, JUMP];
        let mut arena = Arena::new();
        arena.add_robot(&robot(&looping, 10), 0);
        arena.add_robot(&robot(&looping, 5), 1);
        arena.start();

        arena.step();
        assert_eq!(arena.chronon, 1);
        // 10 instructions: (1 0 JUMP) x3, 1. 5 instructions: 1 0 JUMP 1 0.
        assert_eq!(arena.robots[0].vm.stack, vec![1, 1, 1, 1]);
        assert_eq!(arena.robots[0].vm.ip, 1);
        assert_eq!(arena.robots[1].vm.stack, vec![1, 1, 0]);
        assert_eq!(arena.robots[1].vm.ip, 2);

        arena.step();
        assert_eq!(arena.chronon, 2);
        // Each robot resumes where it stopped.
        assert_eq!(arena.robots[0].vm.stack, vec![1, 1, 1, 1, 1, 1, 1, 0]);
        assert_eq!(arena.robots[1].vm.stack, vec![1, 1, 1, 1]);
    }

    #[test]
    fn step_chronon_matches_step() {
        let mut arena = Arena::new();
        arena.add_robot(&robot(&[1, 0, JUMP], 15), 0);
        arena.add_robot(&robot(&[1, 0, JUMP], 15), 1);
        arena.start();
        arena.step_chronon();
        assert_eq!(arena.chronon, 1);
        // 15 instructions = five full "1 0 JUMP" loops.
        assert_eq!(arena.robots[0].vm.stack, vec![1; 5]);
        assert_eq!(arena.robots[0].vm.ip, 0);
    }

    #[test]
    fn robot_with_runtime_error_dies() {
        let plus = Instruction::Plus.to_magic();
        let mut arena = Arena::new();
        arena.add_robot(&robot(&[plus], 10), 0);
        arena.add_robot(&robot(&[1, 0, JUMP], 10), 1);
        arena.add_robot(&robot(&[1, 0, JUMP], 10), 2);
        arena.start();
        arena.step();
        assert!(!arena.robots[0].alive);
        assert!(arena.robots[1].alive && arena.robots[2].alive);
        assert!(arena.running);

        let bug = arena.robots[0].bug.as_ref().expect("bug report");
        assert_eq!(bug.robot, 0);
        assert_eq!(bug.chronon, 1);
        assert_eq!(bug.error.ip, 0);
        assert_eq!(
            bug.to_string(),
            "Stack underflow +\nInstruction No. 0\nRobot 0, chronon 1"
        );
        assert!(arena.robots[1].bug.is_none());

        // A new battle revives the robot and clears the report.
        arena.start();
        assert!(arena.robots[0].alive && arena.robots[0].bug.is_none());
    }

    #[test]
    fn robots_read_their_own_registers() {
        use crate::arena::vm::Register;
        let recall = Instruction::Recall.to_magic();
        // CHRONON' RECALL  ID' RECALL  SYNC  0 JUMP
        let code = [
            Register::Chronon.to_magic(),
            recall,
            Register::Id.to_magic(),
            recall,
            Instruction::Sync.to_magic(),
            0,
            JUMP,
        ];
        let mut arena = Arena::new();
        arena.add_robot(&robot(&code, 10), 0);
        arena.add_robot(&robot(&code, 10), 1);
        arena.start();
        arena.step();
        arena.step();
        assert_eq!(arena.robots[0].vm.stack, vec![1, 0, 2, 0]);
        assert_eq!(arena.robots[1].vm.stack, vec![1, 1, 2, 1]);
    }

    #[test]
    fn start_resets_registers() {
        let store = Instruction::Store.to_magic();
        let aim = crate::arena::vm::Register::Aim.to_magic();
        let mut arena = Arena::new();
        arena.add_robot(&robot(&[90, aim, store, 0, JUMP], 10), 0);
        arena.start();
        arena.step();
        assert_eq!(arena.robots[0].registers.aim, 90);
        arena.start();
        assert_eq!(arena.robots[0].registers.aim, 0);
        assert_eq!(arena.robots[0].registers.x, 50);
    }

    #[test]
    fn damage_interrupt_starts_at_the_damage_rating() {
        use crate::arena::interrupts::Interrupt;
        let mut r = robot(&[0, JUMP], 10);
        r.hardware.damage = 60;
        let mut arena = Arena::new();
        arena.add_robot(&r, 0);
        arena.start();
        assert_eq!(arena.robots[0].vm.interrupts.param(Interrupt::Damage), 60);
    }
}
