//! Engine golden tests: real robots in fixed-seed battles.
//!
//! The robots are in `tests/robots/`:
//! - `theory/`: the samples for the RoboWar 5 "Theory of Robot Design" page
//!   (<https://robowar.sourceforge.net/RoboWar5/Theory/theory.html>), one
//!   robot for each strategy the page describes;
//! - `tutorial/`: the robots of RoboWar 5's tutorial;
//! - and the bundled samples in `resources/robots/`.
//!
//! Three kinds of test: every robot loads, compiles to its stored code and
//! never crashes; robots behave as the Theory page says their strategy does
//! (a gun turret never moves, a wall hugger stays by the walls); and
//! fixed-seed battles end exactly as recorded, so any change to how battles
//! run shows up here. The recorded outcomes are this engine's, not RoboWar
//! 5's: there is no way to run VB here. If a change to the engine is meant
//! to alter them, check the new outcomes make sense, then update them.

use std::path::{Path, PathBuf};

use robowar::arena::Robot;
use robowar::arena::compiler::compile;
use robowar::arena::engine::{Arena, DeathCause};
use robowar::arena::read_robot_file;
use robowar::arena::vm::Instruction;

fn robots_dir(sub: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(sub)
}

fn robot_files(sub: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(robots_dir(sub))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| robowar::arena::is_robot_file(p))
        .collect();
    files.sort();
    files
}

/// A robot ready to fight. Several Theory samples were shipped without
/// their code compiled (just END); those are compiled from their source,
/// as the Drafting Board would.
fn load(path: &Path) -> Robot {
    let mut robot = read_robot_file(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    if robot.code == [Instruction::End.to_magic()] && !robot.recompile_lock {
        robot.code = compile(&robot.source)
            .unwrap_or_else(|e| panic!("{}: {e:?}", path.display()))
            .code;
    }
    robot
}

fn theory(name: &str) -> Robot {
    load(&robots_dir("tests/robots/theory").join(format!("{name}.RWR")))
}

fn tutorial(name: &str) -> Robot {
    load(&robots_dir("tests/robots/tutorial").join(format!("{name}.RWR")))
}

fn sample(name: &str) -> Robot {
    load(&robots_dir("resources/robots").join(format!("{name}.RWR")))
}

/// A robot that does nothing but wait.
fn idler() -> Robot {
    Robot {
        name: "Idler".into(),
        code: vec![
            Instruction::Sync.to_magic(),
            0,
            Instruction::Jump.to_magic(),
            Instruction::End.to_magic(),
        ],
        ..Robot::default()
    }
}

/// Fights `robots` from `seed` with the 1500-chronon limit, calling
/// `watch` after every chronon.
fn fight(robots: &[Robot], seed: u32, mut watch: impl FnMut(&Arena)) -> Arena {
    let mut arena = Arena::new();
    arena.chronon_limit = true;
    for r in robots {
        arena.add_robot(r);
    }
    arena.start_with_seed(seed);
    while arena.running {
        arena.step();
        watch(&arena);
    }
    arena
}

/// How a battle ended: its length, then each robot's fate and score.
fn outcome(arena: &Arena) -> String {
    let robots: Vec<String> = arena
        .robots
        .iter()
        .map(|r| {
            let fate = match &r.death {
                None => "alive".to_string(),
                Some(d) => {
                    let cause = match d.cause {
                        DeathCause::Dead => "dead",
                        DeathCause::Buggy(_) => "buggy",
                        DeathCause::Overloaded => "overloaded",
                    };
                    format!("{cause} at {}", d.chronon)
                }
            };
            format!("{} {fate}, {}", r.name, r.score)
        })
        .collect();
    format!("{} chronons: {}", arena.chronon, robots.join("; "))
}

/// Where robot 0 went while it lived.
#[derive(Default)]
struct Path2 {
    moves: u32,
    chronons: u32,
    near_wall: u32,
    in_corner: u32,
    span: (i32, i32),
    min: (i32, i32),
    max: (i32, i32),
    last: Option<(i32, i32)>,
}

impl Path2 {
    fn watch(&mut self, arena: &Arena) {
        let r = &arena.robots[0];
        if !r.alive {
            return;
        }
        let (x, y) = (r.registers.x, r.registers.y);
        if self.last.is_some_and(|p| p != (x, y)) {
            self.moves += 1;
        }
        if self.last.is_none() {
            self.min = (x, y);
            self.max = (x, y);
        }
        self.last = Some((x, y));
        self.min = (self.min.0.min(x), self.min.1.min(y));
        self.max = (self.max.0.max(x), self.max.1.max(y));
        self.span = (self.max.0 - self.min.0, self.max.1 - self.min.1);
        self.chronons += 1;
        let size = robowar::arena::registers::ARENA_MAX;
        let (dx, dy) = (x.min(size - x), y.min(size - y));
        if dx.min(dy) < 40 {
            self.near_wall += 1;
        }
        if dx < 60 && dy < 60 {
            self.in_corner += 1;
        }
    }

    fn share(part: u32, of: u32) -> u32 {
        (part * 100).checked_div(of).unwrap_or(0)
    }

    fn wall_share(&self) -> u32 {
        Self::share(self.near_wall, self.chronons)
    }

    fn corner_share(&self) -> u32 {
        Self::share(self.in_corner, self.chronons)
    }
}

/// Robot 0's path in a battle against `opponent`.
fn path_of(robot: &Robot, opponent: &Robot, seed: u32) -> Path2 {
    let mut path = Path2::default();
    fight(&[robot.clone(), opponent.clone()], seed, |a| path.watch(a));
    path
}

const SEEDS: [u32; 3] = [1, 2, 3];

// ---- Every robot loads, compiles and runs ----

#[test]
fn every_test_robot_loads_and_compiles_to_its_stored_code() {
    let mut checked = 0;
    for dir in [
        "tests/robots/theory",
        "tests/robots/tutorial",
        "resources/robots",
    ] {
        for path in robot_files(dir) {
            let robot =
                read_robot_file(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            // B-ko is locked: its source is only a header; its code is the
            // robot.
            if robot.recompile_lock || robot.code == [Instruction::End.to_magic()] {
                continue;
            }
            let compiled =
                compile(&robot.source).unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
            assert_eq!(compiled.code, robot.code, "{}", path.display());
            checked += 1;
        }
    }
    // 5 Theory samples (the rest were shipped uncompiled, or locked), all
    // 14 tutorial robots, and 6 bundled ones (5 are locked, and Standard
    // and its backup have no code).
    assert_eq!(checked, 25);
}

#[test]
fn no_test_robot_crashes() {
    let opponents = [idler(), theory("Gun Turret")];
    for dir in ["tests/robots/theory", "tests/robots/tutorial"] {
        for path in robot_files(dir) {
            let robot = load(&path);
            for opponent in &opponents {
                for seed in SEEDS {
                    let arena = fight(&[robot.clone(), opponent.clone()], seed, |_| {});
                    for r in &arena.robots {
                        assert!(
                            !matches!(
                                r.death.as_ref().map(|d| &d.cause),
                                Some(DeathCause::Buggy(_))
                            ),
                            "{} crashed against {} (seed {seed}): {:?}",
                            r.name,
                            opponent.name,
                            r.death
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn battles_are_the_same_every_time() {
    let robots = [
        theory("Wall Hugger"),
        theory("Wanderer"),
        theory("Corner Hopper"),
        theory("Machine Gunner"),
    ];
    let trace = || {
        let mut positions = Vec::new();
        let arena = fight(&robots, 9, |a| {
            positions.extend(a.robots.iter().map(|r| (r.registers.x, r.registers.y)));
        });
        (outcome(&arena), positions)
    };
    assert_eq!(trace(), trace());
}

// ---- Strategies behave as the Theory page describes ----

#[test]
fn the_gun_turret_never_moves() {
    let turret = theory("Gun Turret");
    for opponent in [idler(), theory("Wanderer"), theory("Machine Gunner")] {
        for seed in SEEDS {
            let path = path_of(&turret, &opponent, seed);
            assert_eq!(path.moves, 0, "against {} (seed {seed})", opponent.name);
        }
    }
}

#[test]
fn the_defensive_gun_turret_dodges_only_when_shot_at() {
    let defender = theory("Defensive Gun Turret");
    for seed in SEEDS {
        assert_eq!(path_of(&defender, &idler(), seed).moves, 0, "seed {seed}");
        assert!(
            path_of(&defender, &theory("Gun Turret"), seed).moves > 0,
            "seed {seed}"
        );
    }
}

#[test]
fn the_wanderer_wanders() {
    for seed in SEEDS {
        let path = path_of(&theory("Wanderer"), &idler(), seed);
        assert!(
            path.span.0.max(path.span.1) >= 80,
            "seed {seed}: {:?}",
            path.span
        );
        assert!(path.moves >= 20, "seed {seed}");
    }
}

#[test]
fn wall_huggers_keep_to_the_walls() {
    for name in ["Wall Hugger", "Hesitator"] {
        for seed in SEEDS {
            let path = path_of(&theory(name), &theory("Gun Turret"), seed);
            assert!(path.moves > 20, "{name}, seed {seed}");
            assert!(
                path.wall_share() >= 75,
                "{name}, seed {seed}: {}%",
                path.wall_share()
            );
        }
    }
}

#[test]
fn corner_robots_keep_to_the_corners() {
    for name in ["Corner Hopper", "Yo-Yo"] {
        for seed in SEEDS {
            let path = path_of(&theory(name), &theory("Gun Turret"), seed);
            assert!(
                path.wall_share() >= 90,
                "{name}, seed {seed}: {}%",
                path.wall_share()
            );
            assert!(
                path.corner_share() >= 45,
                "{name}, seed {seed}: {}%",
                path.corner_share()
            );
        }
    }
}

#[test]
fn tutorial_robots_move_as_the_tutorial_says() {
    for seed in SEEDS {
        // UpDown goes up and down, never sideways.
        let path = path_of(&tutorial("UpDown"), &idler(), seed);
        assert_eq!(path.span.0, 0, "seed {seed}");
        assert!(path.span.1 > 200, "seed {seed}");
        // Nearest Wall heads for the nearest wall and stays there.
        let path = path_of(&tutorial("Nearest Wall"), &idler(), seed);
        assert!(
            path.wall_share() >= 95,
            "seed {seed}: {}%",
            path.wall_share()
        );
        // Basic stands still and shoots.
        let arena = fight(&[tutorial("Basic"), idler()], seed, |_| {});
        assert!(
            arena.robots[0].alive && !arena.robots[1].alive,
            "seed {seed}"
        );
        assert_eq!(path_of(&tutorial("Basic"), &idler(), seed).moves, 0);
    }
}

// ---- Fixed-seed battles end as recorded ----

/// Checks each battle's outcome against the recorded one, listing every
/// difference at once.
fn check_outcomes(battles: Vec<(Vec<Robot>, u32, &str)>) {
    let mut wrong = Vec::new();
    for (robots, seed, expected) in battles {
        let actual = outcome(&fight(&robots, seed, |_| {}));
        if actual != expected {
            wrong.push(format!(
                "seed {seed}\n  expected: {expected}\n  actual:   {actual}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn theory_duels_end_as_recorded() {
    check_outcomes(vec![
        (
            vec![theory("Gun Turret"), theory("Wanderer")],
            1,
            "36 chronons: Gun Turret alive, 2; Wanderer dead at 16, 0",
        ),
        (
            vec![theory("Defensive Gun Turret"), theory("Gun Turret")],
            2,
            "57 chronons: Defensive Gun Turret dead at 37, 0; Gun Turret alive, 2",
        ),
        (
            vec![theory("Wall Hugger"), theory("Machine Gunner")],
            3,
            "86 chronons: Wall Hugger dead at 59, 1; Machine Gunner dead at 66, 1",
        ),
        (
            vec![theory("Corner Hopper"), theory("Stun Streamer")],
            4,
            "76 chronons: Corner Hopper dead at 56, 0; Stun Streamer alive, 2",
        ),
        (
            vec![theory("Yo-Yo"), theory("Hesitator")],
            5,
            "167 chronons: Yo-Yo alive, 2; Hesitator dead at 147, 0",
        ),
        (
            vec![theory("Mortality"), theory("Colobonème")],
            6,
            "46 chronons: Mortality dead at 26, 0; Colobonème alive, 2",
        ),
        (
            vec![theory("B-ko"), theory("Drone Swarmer")],
            7,
            "51 chronons: B-ko alive, 2; Drone Swarmer dead at 31, 0",
        ),
        (
            vec![theory("Dasher"), theory("Defensive Gun Turret")],
            8,
            "31 chronons: Dasher dead at 11, 0; Defensive Gun Turret alive, 2",
        ),
    ]);
}

#[test]
fn melees_end_as_recorded() {
    check_outcomes(vec![
        (
            vec![
                theory("Colobonème"),
                theory("Corner Hopper"),
                theory("Wall Hugger"),
                theory("Yo-Yo"),
                theory("Hesitator"),
                theory("Mortality"),
            ],
            42,
            "68 chronons: Colobonème dead at 6, 0; Corner Hopper dead at 12, 3; Wall Hugger dead at 10, 0; \
             Yo-Yo dead at 9, 1; Hesitator alive, 4; Mortality dead at 48, 3",
        ),
        (
            vec![
                sample("Carne"),
                sample("Dialectix"),
                sample("Zolad Alive"),
                sample("Vortex v2.2"),
                sample("CHANGER 2"),
                sample("5 drop 5"),
            ],
            42,
            "329 chronons: Carne alive, 5; Dialectix dead at 89, 1; Zolad Alive dead at 80, 1; \
             Vortex v2.2 dead at 309, 2; CHANGER 2 dead at 35, 0; 5 drop 5 dead at 77, 2",
        ),
    ]);
}

#[test]
fn tutorial_duels_end_as_recorded() {
    check_outcomes(vec![
        (
            vec![tutorial("Basic"), tutorial("Energy")],
            1,
            "86 chronons: Basic dead at 66, 0; Energy alive, 2",
        ),
        (
            vec![tutorial("Missile"), tutorial("UpDown")],
            2,
            "348 chronons: Missile alive, 2; UpDown dead at 328, 0",
        ),
        (
            vec![tutorial("Sound Robot"), tutorial("Nearest Wall")],
            3,
            "161 chronons: Sound Robot alive, 2; Nearest Wall dead at 141, 0",
        ),
    ]);
}
