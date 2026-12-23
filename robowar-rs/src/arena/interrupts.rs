//! RoboTalk interrupts: handlers, parameters and the pending queue, following
//! RoboWar 5 (`Combat()` in `MainWindow.frm`: the "INTERUPPSKODEN" block at
//! the start of each robot's chronon, and `SETINT` / `SETPARAM`).

use super::vm::Register;

/// An interrupt source. The first eleven are queued when they happen; the
/// numbers are VB's `IntID` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Interrupt {
    Top = 1,
    Bottom = 2,
    Left = 3,
    Right = 4,
    Shield = 5,
    Damage = 6,
    Wall = 7,
    Collision = 8,
    Robots = 9,
    Teammates = 10,
    Signal = 11,
    /// Never queued: checked when nothing else is pending.
    Radar = 12,
    /// Never queued: checked when nothing else is pending.
    Range = 13,
    /// Never queued: checked when nothing else is pending.
    Chronon = 14,
}

const COUNT: usize = 15;

impl Interrupt {
    /// The interrupt `SETINT` installs for a register operand.
    pub fn from_register(reg: Register) -> Option<Self> {
        Some(match reg {
            Register::Top => Interrupt::Top,
            Register::Bot => Interrupt::Bottom,
            Register::Left => Interrupt::Left,
            Register::Right => Interrupt::Right,
            Register::Shield => Interrupt::Shield,
            Register::Damage => Interrupt::Damage,
            Register::Wall => Interrupt::Wall,
            Register::Collision => Interrupt::Collision,
            Register::Robots => Interrupt::Robots,
            Register::Teammates => Interrupt::Teammates,
            Register::Signal => Interrupt::Signal,
            Register::Radar => Interrupt::Radar,
            Register::Range => Interrupt::Range,
            Register::Chronon => Interrupt::Chronon,
            _ => return None,
        })
    }

    /// Whether `SETPARAM` accepts this interrupt's register. WALL and
    /// COLLISION take no parameter.
    pub fn has_param(&self) -> bool {
        !matches!(self, Interrupt::Wall | Interrupt::Collision)
    }
}

/// A pending interrupt: its source and the handler address it was queued
/// with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Queued {
    pub kind: Interrupt,
    pub handler: i32,
}

/// What the start-of-chronon interrupt check needs to know about the robot
/// and the arena.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sense {
    pub x: i32,
    pub y: i32,
    pub speed_x: i32,
    pub speed_y: i32,
    pub shield: i32,
    pub damage: i32,
    pub chronon: i32,
    pub in_wall: bool,
    pub in_collision: bool,
}

/// A robot's interrupt state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interrupts {
    /// Whether interrupts are enabled (`INTON` / `INTOFF`). Off at the start
    /// of a battle.
    pub enabled: bool,
    /// Pending interrupts. The last entry runs next.
    pub queue: Vec<Queued>,
    /// Handler address per interrupt; -1 means not installed.
    handlers: [i32; COUNT],
    params: [i32; COUNT],
    /// Edge state: whether the robot was below the SHIELD threshold, in a
    /// wall, or in a collision when last checked. (VB keeps these by adding
    /// 5000 to the handler address.)
    shield_low: bool,
    in_wall: bool,
    in_collision: bool,
}

impl Default for Interrupts {
    fn default() -> Self {
        Self::new(0)
    }
}

impl Interrupts {
    /// Interrupt state at the start of a battle. The DAMAGE parameter
    /// starts at the robot's damage rating, so the first hit fires it.
    pub fn new(damage: i32) -> Self {
        let mut params = [0; COUNT];
        params[Interrupt::Robots as usize] = 6;
        params[Interrupt::Radar as usize] = 600;
        params[Interrupt::Range as usize] = 600;
        params[Interrupt::Top as usize] = 20;
        params[Interrupt::Bottom as usize] = 280;
        params[Interrupt::Left as usize] = 20;
        params[Interrupt::Right as usize] = 280;
        params[Interrupt::Damage as usize] = damage;
        params[Interrupt::Shield as usize] = 25;
        params[Interrupt::Teammates as usize] = 5;
        Self {
            enabled: false,
            queue: Vec::new(),
            handlers: [-1; COUNT],
            params,
            shield_low: false,
            in_wall: false,
            in_collision: false,
        }
    }

    pub fn handler(&self, kind: Interrupt) -> Option<i32> {
        let h = self.handlers[kind as usize];
        (h >= 0).then_some(h)
    }

    pub fn param(&self, kind: Interrupt) -> i32 {
        self.params[kind as usize]
    }

    pub fn set_param(&mut self, kind: Interrupt, value: i32) {
        self.params[kind as usize] = value;
    }

    /// Installs (or with -1, removes) a handler, as `SETINT` does. The
    /// caller has checked that `handler` is in -1..=4999. `shield` is the
    /// robot's current shield.
    pub fn set_handler(&mut self, kind: Interrupt, handler: i32, shield: i32) {
        self.handlers[kind as usize] = handler;
        match kind {
            // Installing the SHIELD handler while already below the
            // threshold does not fire it.
            Interrupt::Shield => {
                self.shield_low = handler >= 0 && shield < self.param(Interrupt::Shield);
            }
            Interrupt::Wall => self.in_wall = false,
            Interrupt::Collision => self.in_collision = false,
            _ => {}
        }
        // RoboWar 5 only removes a pending interrupt if it is the next one
        // to run.
        if handler == -1 && self.queue.last().is_some_and(|q| q.kind == kind) {
            self.queue.pop();
        }
    }

    /// Queues an interrupt if it has a handler. The engine calls this for
    /// ROBOTS, TEAMMATES and SIGNAL, which fire on events elsewhere.
    pub fn queue(&mut self, kind: Interrupt) {
        if let Some(handler) = self.handler(kind) {
            self.queue.push(Queued { kind, handler });
        }
    }

    /// Queues the interrupts that RoboWar 5 checks at the start of a
    /// robot's chronon, in its order (so COLLISION ends up on top and runs
    /// first).
    pub fn check(&mut self, s: &Sense) {
        use Interrupt::*;
        let params = self.params;
        let p = |k: Interrupt| params[k as usize];
        // The robot crossed the line during its last move.
        let crossed = [
            (
                Top,
                s.speed_y < 0 && s.y <= p(Top) && s.y - s.speed_y > p(Top),
            ),
            (
                Bottom,
                s.speed_y > 0 && s.y >= p(Bottom) && s.y - s.speed_y < p(Bottom),
            ),
            (
                Left,
                s.speed_x < 0 && s.x <= p(Left) && s.x - s.speed_x > p(Left),
            ),
            (
                Right,
                s.speed_x > 0 && s.x >= p(Right) && s.x - s.speed_x < p(Right),
            ),
        ];
        for (kind, hit) in crossed {
            if hit {
                self.queue(kind);
            }
        }

        if self.handler(Shield).is_some() {
            let low = s.shield < p(Shield);
            if low && !self.shield_low {
                self.queue(Shield);
            }
            self.shield_low = low;
        }
        // DAMAGE fires each time damage drops below the parameter, which
        // then follows it down.
        if self.handler(Damage).is_some() && s.damage < p(Damage) {
            self.queue(Damage);
            self.set_param(Damage, s.damage);
        }
        if self.handler(Wall).is_some() {
            if s.in_wall && !self.in_wall {
                self.queue(Wall);
            }
            self.in_wall = s.in_wall;
        }
        if self.handler(Collision).is_some() {
            if s.in_collision && !self.in_collision {
                self.queue(Collision);
            }
            self.in_collision = s.in_collision;
        }

        // VB's guard against the same interrupt being queued twice in a row.
        let n = self.queue.len();
        if n > 1 && self.queue[n - 1] == self.queue[n - 2] {
            self.queue.pop();
        }
    }

    /// Handler to run for RADAR, given the distance to the nearest shot in
    /// the scan cone (None if there is none).
    pub fn radar_fires(&self, distance: Option<i32>) -> Option<i32> {
        let handler = self.handler(Interrupt::Radar)?;
        let d = distance?;
        (d != 0 && d <= self.param(Interrupt::Radar)).then_some(handler)
    }

    /// Handler to run for RANGE, given the distance to the live enemy in
    /// the line of sight (None if there is none).
    pub fn range_fires(&self, distance: Option<i32>) -> Option<i32> {
        let handler = self.handler(Interrupt::Range)?;
        let d = distance?;
        (d <= self.param(Interrupt::Range)).then_some(handler)
    }

    /// Handler to run for CHRONON at this chronon.
    pub fn chronon_fires(&self, chronon: i32) -> Option<i32> {
        let handler = self.handler(Interrupt::Chronon)?;
        (self.param(Interrupt::Chronon) <= chronon).then_some(handler)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Interrupt::*;

    fn with(kind: Interrupt, handler: i32) -> Interrupts {
        let mut ints = Interrupts::new(100);
        ints.set_handler(kind, handler, 0);
        ints
    }

    fn sense() -> Sense {
        Sense {
            x: 150,
            y: 150,
            shield: 50,
            damage: 100,
            ..Sense::default()
        }
    }

    fn kinds(ints: &Interrupts) -> Vec<Interrupt> {
        ints.queue.iter().map(|q| q.kind).collect()
    }

    #[test]
    fn defaults_match_vb() {
        let ints = Interrupts::new(60);
        for (kind, value) in [
            (Robots, 6),
            (Radar, 600),
            (Range, 600),
            (Top, 20),
            (Bottom, 280),
            (Left, 20),
            (Right, 280),
            (Damage, 60),
            (Shield, 25),
            (Teammates, 5),
            (Signal, 0),
            (Chronon, 0),
        ] {
            assert_eq!(ints.param(kind), value, "{kind:?}");
            assert_eq!(ints.handler(kind), None);
        }
        assert!(!ints.enabled);
    }

    #[test]
    fn wall_lines_fire_once_when_crossed() {
        let mut ints = with(Top, 10);
        // Moving up from y=25 to y=19 crosses TOP (20).
        ints.check(&Sense {
            y: 19,
            speed_y: -6,
            ..sense()
        });
        assert_eq!(
            ints.queue,
            vec![Queued {
                kind: Top,
                handler: 10
            }]
        );
        // Still above the line next chronon: no new interrupt.
        ints.queue.clear();
        ints.check(&Sense {
            y: 13,
            speed_y: -6,
            ..sense()
        });
        assert!(ints.queue.is_empty());
        // Moving down across it does not fire TOP either.
        ints.check(&Sense {
            y: 22,
            speed_y: 6,
            ..sense()
        });
        assert!(ints.queue.is_empty());
    }

    #[test]
    fn each_side_has_its_own_line() {
        for (kind, s) in [
            (
                Bottom,
                Sense {
                    y: 281,
                    speed_y: 5,
                    ..sense()
                },
            ),
            (
                Left,
                Sense {
                    x: 20,
                    speed_x: -1,
                    ..sense()
                },
            ),
            (
                Right,
                Sense {
                    x: 280,
                    speed_x: 3,
                    ..sense()
                },
            ),
        ] {
            let mut ints = with(kind, 7);
            ints.check(&s);
            assert_eq!(kinds(&ints), vec![kind]);
        }
    }

    #[test]
    fn shield_fires_on_dropping_below_the_threshold() {
        let mut ints = with(Shield, 5);
        ints.check(&Sense {
            shield: 30,
            ..sense()
        });
        assert!(ints.queue.is_empty());
        ints.check(&Sense {
            shield: 24,
            ..sense()
        });
        assert_eq!(kinds(&ints), vec![Shield]);
        ints.queue.clear();
        ints.check(&Sense {
            shield: 10,
            ..sense()
        });
        assert!(ints.queue.is_empty());
        // Back above, then below again: fires again.
        ints.check(&Sense {
            shield: 25,
            ..sense()
        });
        ints.check(&Sense {
            shield: 0,
            ..sense()
        });
        assert_eq!(kinds(&ints), vec![Shield]);
    }

    #[test]
    fn installing_shield_handler_while_low_does_not_fire() {
        let mut ints = Interrupts::new(100);
        ints.set_handler(Shield, 5, 10);
        ints.check(&Sense {
            shield: 10,
            ..sense()
        });
        assert!(ints.queue.is_empty());
    }

    #[test]
    fn damage_fires_on_each_new_hit() {
        let mut ints = with(Damage, 5);
        ints.check(&Sense {
            damage: 100,
            ..sense()
        });
        assert!(ints.queue.is_empty());
        ints.check(&Sense {
            damage: 90,
            ..sense()
        });
        assert_eq!(ints.param(Damage), 90);
        assert_eq!(kinds(&ints), vec![Damage]);
        ints.queue.clear();
        ints.check(&Sense {
            damage: 90,
            ..sense()
        });
        assert!(ints.queue.is_empty());
        ints.check(&Sense {
            damage: 80,
            ..sense()
        });
        assert_eq!(kinds(&ints), vec![Damage]);
    }

    #[test]
    fn wall_and_collision_fire_on_entry() {
        let mut ints = with(Wall, 5);
        ints.set_handler(Collision, 6, 0);
        ints.check(&Sense {
            in_wall: true,
            in_collision: true,
            ..sense()
        });
        ints.check(&Sense {
            in_wall: true,
            in_collision: true,
            ..sense()
        });
        assert_eq!(kinds(&ints), vec![Wall, Collision]);
        ints.check(&sense());
        ints.check(&Sense {
            in_wall: true,
            ..sense()
        });
        assert_eq!(kinds(&ints), vec![Wall, Collision, Wall]);
    }

    #[test]
    fn queue_order_puts_collision_on_top() {
        let mut ints = Interrupts::new(100);
        for (kind, h) in [
            (Top, 1),
            (Shield, 2),
            (Damage, 3),
            (Wall, 4),
            (Collision, 5),
        ] {
            ints.set_handler(kind, h, 50);
        }
        ints.check(&Sense {
            y: 19,
            speed_y: -2,
            shield: 0,
            damage: 50,
            in_wall: true,
            in_collision: true,
            ..sense()
        });
        assert_eq!(kinds(&ints), vec![Top, Shield, Damage, Wall, Collision]);
    }

    #[test]
    fn uninstalled_interrupts_never_queue() {
        let mut ints = Interrupts::new(100);
        ints.check(&Sense {
            y: 19,
            speed_y: -2,
            shield: 0,
            damage: 0,
            in_wall: true,
            in_collision: true,
            ..sense()
        });
        ints.queue(Robots);
        assert!(ints.queue.is_empty());
    }

    #[test]
    fn removing_a_handler_drops_it_only_from_the_top_of_the_queue() {
        let mut ints = with(Robots, 1);
        ints.set_handler(Signal, 2, 0);
        ints.queue(Robots);
        ints.queue(Signal);
        ints.set_handler(Robots, -1, 0);
        assert_eq!(kinds(&ints), vec![Robots, Signal]);
        ints.set_handler(Signal, -1, 0);
        assert_eq!(kinds(&ints), vec![Robots]);
    }

    #[test]
    fn duplicate_entries_on_top_collapse() {
        let mut ints = with(Robots, 1);
        ints.queue(Robots);
        ints.queue(Robots);
        ints.check(&sense());
        assert_eq!(ints.queue.len(), 1);
    }

    #[test]
    fn radar_range_and_chronon_checks() {
        let mut ints = with(Radar, 1);
        ints.set_handler(Range, 2, 0);
        ints.set_handler(Chronon, 3, 0);
        assert_eq!(ints.radar_fires(Some(600)), Some(1));
        assert_eq!(ints.radar_fires(Some(601)), None);
        assert_eq!(ints.radar_fires(Some(0)), None);
        assert_eq!(ints.radar_fires(None), None);
        assert_eq!(ints.range_fires(Some(0)), Some(2));
        assert_eq!(ints.range_fires(Some(601)), None);
        ints.set_param(Chronon, 10);
        assert_eq!(ints.chronon_fires(9), None);
        assert_eq!(ints.chronon_fires(10), Some(3));
        assert_eq!(ints.chronon_fires(11), Some(3));
    }
}
