//! Shots in flight and the shot pass that moves them, following the shot
//! manager in RoboWar 5's `Combat()` (`MainWindow.frm`).
//!
//! As in VB, a projectile that reaches a robot only becomes a pending hit:
//! the damage lands in the next chronon's shot pass, and RADAR sees the hit
//! in between. Explosions (explosive bullets, TacNukes, MegaNukes) do their
//! damage in the pass where they go off.

use super::icon_state::{self, IconState};
use super::robot::SLOTS;
use super::sensors::{cosine, sine};
use super::sound::{self, Sound, Sounds, Stock};

/// What a pending hit does to the robot it hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// Bullets, missiles, mines, drones and lasers: power comes off the
    /// shield first, the rest off damage.
    Damage(usize),
    /// Stunners: power is added to the robot's stun counter.
    Stun(usize),
    /// Hellbores: the shield drops to 0.
    ShieldBreak(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShotKind {
    Missile,
    Hellbore,
    Bullet,
    ExplosiveBullet,
    /// An explosive bullet that hit something and is about to go off.
    Detonation,
    Mine,
    TacNuke,
    Stunner,
    Laser,
    Drone,
    MegaNuke,
    Hit(Hit),
    /// An empty slot (VB's `NOSHOT`).
    Gone,
}

impl ShotKind {
    /// The projectiles a drone can be shot down by (VB's types below 4).
    fn downs_drones(self) -> bool {
        matches!(
            self,
            ShotKind::Missile | ShotKind::Hellbore | ShotKind::Bullet | ShotKind::ExplosiveBullet
        )
    }
}

/// One shot. Positions are `f32` because VB keeps them in `Single`s.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shot {
    pub kind: ShotKind,
    pub x: f32,
    pub y: f32,
    /// Heading in degrees (the shooter's AIM).
    pub angle: i32,
    pub power: i32,
    /// The chronon it was fired, for mines and nukes, the chronon an explosive
    /// bullet hit, or the last chronon a drone flies.
    pub fire_time: i32,
    /// The robot a drone chases or a laser hits.
    pub target: usize,
    /// Who gets the kill if this shot finishes a robot.
    pub shooter: Option<usize>,
}

impl Shot {
    pub fn new(kind: ShotKind, x: f32, y: f32) -> Self {
        Self {
            kind,
            x,
            y,
            angle: 0,
            power: 0,
            fire_time: 0,
            target: 0,
            shooter: None,
        }
    }

    /// Whether RADAR sees it. VB's radar skips lasers (and empty slots); it
    /// does see pending hits and explosions.
    pub fn on_radar(&self) -> bool {
        !matches!(self.kind, ShotKind::Laser | ShotKind::Gone)
    }
}

/// What the shot pass needs of a robot, and may change.
pub struct Victim<'a> {
    pub x: i32,
    pub y: i32,
    pub alive: bool,
    pub shield: &'a mut i32,
    pub damage: &'a mut i32,
    pub stunned: &'a mut i32,
    pub last_hitter: &'a mut Option<usize>,
    /// The icon shown, and whether the robot flashes its hit and block
    /// icons when a shot lands.
    pub icon: &'a mut IconState,
    pub hit_icon: bool,
    pub block_icon: bool,
    /// Which of its own sounds the robot has (its hit and block sounds
    /// replace the stock hit sound).
    pub own_sounds: [bool; SLOTS],
}

impl Victim<'_> {
    fn dist_sq(&self, x: f32, y: f32) -> f64 {
        (f64::from(x) - f64::from(self.x)).powi(2) + (f64::from(y) - f64::from(self.y)).powi(2)
    }

    /// VB's "passed through" test: the robot lies between the shot's last
    /// and current positions if the vectors to them point apart.
    fn dot(&self, (x, y): (f32, f32), (px, py): (f32, f32)) -> f64 {
        let (rx, ry) = (f64::from(self.x), f64::from(self.y));
        (f64::from(y) - ry) * (f64::from(py) - ry) + (f64::from(x) - rx) * (f64::from(px) - rx)
    }
}

/// A projectile hits a robot within 10 pixels.
const HIT_DISTANCE_SQ: f64 = 100.0;
/// A projectile within about 7 pixels of a drone downs it, and the drone.
const DRONE_SHOTDOWN_SQ: f64 = 50.0;
const STUNNER_PASS: f64 = 51.0;
const BULLET_PASS: f64 = 64.0;
/// Explosive bullets go off 4 chronons after they hit, within 45 pixels.
const DETONATION_DELAY: i32 = 4;
const DETONATION_SQ: f64 = 2025.0;
/// TacNukes go off 10 chronons after they are dropped, MegaNukes 20, both
/// within 60 pixels.
const NUKE_DELAY: i32 = 10;
const MEGANUKE_DELAY: i32 = 20;
const NUKE_SQ: f64 = 3600.0;
const MEGANUKE_POWER: f64 = 1.5;
/// Mines arm 10 chronons after they are laid.
const MINE_ARMING: i32 = 10;
/// Drones fly 2 pixels a chronon on each axis, and lock on to an axis when
/// within 8 pixels of the target on the other.
const DRONE_STEP: f32 = 2.0;
const DRONE_LOCK: f32 = 8.0;

/// The arena's shots, kept the way VB keeps its shot array: an emptied slot
/// is reused by the next shot fired, and the list is cleared once a pass
/// finds nothing in flight.
#[derive(Debug, Clone, PartialEq)]
pub struct Shots {
    list: Vec<Shot>,
    /// The last empty slot the previous pass saw (VB's `FreeShot`).
    free: Option<usize>,
    /// VB's drone check also reads `shot(0)`, which is never fired: a missile
    /// sitting at (0, 0) until a drone runs into it.
    phantom: bool,
}

impl Default for Shots {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            free: None,
            phantom: true,
        }
    }
}

impl Shots {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn add(&mut self, shot: Shot) {
        match self.free.take() {
            Some(i) => self.list[i] = shot,
            None => self.list.push(shot),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Shot> {
        self.list.iter().filter(|s| s.kind != ShotKind::Gone)
    }

    /// Positions RADAR can see, as `f64`s.
    pub fn on_radar(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        self.list
            .iter()
            .filter(|s| s.on_radar())
            .map(|s| (f64::from(s.x), f64::from(s.y)))
    }

    /// One shot pass: every shot moves, hits or goes off.
    pub fn advance(&mut self, chronon: i32, robots: &mut [Victim], sounds: &mut Sounds) {
        let mut any = false;
        for i in 0..self.list.len() {
            let mut shot = self.list[i];
            match shot.kind {
                ShotKind::Gone => self.free = Some(i),
                ShotKind::Missile => {
                    any = true;
                    let (dx, dy) = step(5.0, shot.angle);
                    shot.x += dx;
                    shot.y -= dy;
                    if outside(&shot) {
                        shot.kind = ShotKind::Gone;
                    } else if let Some(r) =
                        first(robots, |v| v.dist_sq(shot.x, shot.y) < HIT_DISTANCE_SQ)
                    {
                        hit(&mut shot, Hit::Damage(r), robots);
                    }
                }
                ShotKind::Hellbore => {
                    any = true;
                    let s = shot.power as f32;
                    let (dx, dy) = (
                        (s as f64 * sine(shot.angle)) as f32,
                        (s as f64 * cosine(shot.angle)) as f32,
                    );
                    shot.x += dx;
                    shot.y -= dy;
                    let (mx, my) = (shot.x - dx / 2.0, shot.y + dy / 2.0);
                    if outside(&shot) {
                        shot.kind = ShotKind::Gone;
                    } else if let Some(r) = first(robots, |v| {
                        v.dist_sq(shot.x, shot.y) < HIT_DISTANCE_SQ
                            || v.dist_sq(mx, my) < HIT_DISTANCE_SQ
                    }) {
                        // Hellbores and stunners give no kill credit.
                        shot.kind = ShotKind::Hit(Hit::ShieldBreak(r));
                    }
                }
                ShotKind::Stunner => {
                    any = true;
                    let (dx, dy) = step(14.0, shot.angle);
                    shot.x += dx;
                    shot.y -= dy;
                    let prev = (shot.x - dx, dy + shot.y);
                    if outside(&shot) {
                        shot.kind = ShotKind::Gone;
                    } else if let Some(r) = first(robots, |v| {
                        v.dist_sq(shot.x, shot.y) < HIT_DISTANCE_SQ
                            || v.dot((shot.x, shot.y), prev) < STUNNER_PASS
                    }) {
                        shot.kind = ShotKind::Hit(Hit::Stun(r));
                    }
                }
                ShotKind::Bullet | ShotKind::ExplosiveBullet => {
                    any = true;
                    let (dx, dy) = step(12.0, shot.angle);
                    shot.x += dx;
                    shot.y -= dy;
                    let prev = (shot.x - dx, dy + shot.y);
                    if outside(&shot) {
                        shot.kind = ShotKind::Gone;
                    } else if let Some(r) = first(robots, |v| {
                        v.dist_sq(shot.x, shot.y) < HIT_DISTANCE_SQ
                            || v.dot((shot.x, shot.y), prev) < BULLET_PASS
                    }) {
                        if shot.kind == ShotKind::ExplosiveBullet {
                            // A bullet that passed through goes off halfway
                            // back, as on the Mac.
                            if robots[r].dot((shot.x, shot.y), prev) < BULLET_PASS {
                                shot.x = (f64::from(shot.x) - 6.0 * sine(shot.angle)) as f32;
                                shot.y = (f64::from(shot.y) + 6.0 * cosine(shot.angle)) as f32;
                            }
                            shot.fire_time = chronon;
                            shot.kind = ShotKind::Detonation;
                        } else {
                            hit(&mut shot, Hit::Damage(r), robots);
                        }
                    }
                }
                ShotKind::Detonation => {
                    any = true;
                    if chronon - shot.fire_time >= DETONATION_DELAY {
                        shot.kind = ShotKind::Gone;
                        self.blast(&shot, DETONATION_SQ, 2.0, robots);
                        sounds.push(Sound::Stock(Stock::Blast));
                    }
                }
                ShotKind::TacNuke => {
                    any = true;
                    if chronon - shot.fire_time >= NUKE_DELAY {
                        shot.kind = ShotKind::Gone;
                        self.blast(&shot, NUKE_SQ, 2.0, robots);
                        sounds.push(Sound::Stock(Stock::Blast));
                    }
                }
                ShotKind::MegaNuke => {
                    any = true;
                    if chronon - shot.fire_time >= MEGANUKE_DELAY {
                        shot.kind = ShotKind::Gone;
                        self.blast(&shot, NUKE_SQ, MEGANUKE_POWER, robots);
                        sounds.push(Sound::Stock(Stock::Blast));
                    }
                }
                ShotKind::Mine => {
                    any = true;
                    if chronon - shot.fire_time >= MINE_ARMING
                        && let Some(r) =
                            first(robots, |v| v.dist_sq(shot.x, shot.y) < HIT_DISTANCE_SQ)
                    {
                        hit(&mut shot, Hit::Damage(r), robots);
                    }
                }
                ShotKind::Drone => {
                    any = true;
                    let alive = robots.get(shot.target).is_some_and(|t| t.alive);
                    // Its target died, it ran out of time, or it ran into a
                    // projectile.
                    if !alive || chronon > shot.fire_time || self.shoot_down(i, &shot) {
                        shot.kind = ShotKind::Gone;
                    } else {
                        let t = &robots[shot.target];
                        chase(&mut shot, t.x as f32, t.y as f32);
                        // Unlike other shots, every robot is checked and the
                        // last one in range takes the hit, but each one in
                        // range credits the shooter.
                        for r in 0..robots.len() {
                            if robots[r].dist_sq(shot.x, shot.y) < HIT_DISTANCE_SQ {
                                hit(&mut shot, Hit::Damage(r), robots);
                            }
                        }
                    }
                }
                ShotKind::Laser => {
                    any = true;
                    let target = shot.target;
                    hit(&mut shot, Hit::Damage(target), robots);
                }
                ShotKind::Hit(h) => {
                    if let Some(sound) = apply(h, shot.power, robots) {
                        sounds.push(sound);
                    }
                    shot.kind = ShotKind::Gone;
                }
            }
            self.list[i] = shot;
        }
        if !any {
            self.list.clear();
            self.free = None;
        }
    }

    /// The drone in slot `me` runs into a projectile: both are destroyed.
    fn shoot_down(&mut self, me: usize, drone: &Shot) -> bool {
        let near = |x: f32, y: f32| {
            (f64::from(x) - f64::from(drone.x)).powi(2)
                + (f64::from(y) - f64::from(drone.y)).powi(2)
                < DRONE_SHOTDOWN_SQ
        };
        if self.phantom && near(0.0, 0.0) {
            self.phantom = false;
            return true;
        }
        for j in 0..self.list.len() {
            let s = &mut self.list[j];
            if j != me && s.kind.downs_drones() && near(s.x, s.y) {
                s.kind = ShotKind::Gone;
                return true;
            }
        }
        false
    }

    /// An explosion: every robot within range takes `mult` × power (shield
    /// first) and credits the shooter, and drones within range are destroyed.
    fn blast(&mut self, shot: &Shot, range_sq: f64, mult: f64, robots: &mut [Victim]) {
        let p = mult * f64::from(shot.power);
        for v in robots.iter_mut() {
            if v.dist_sq(shot.x, shot.y) < range_sq {
                let (d, s) = (f64::from(*v.damage), f64::from(*v.shield));
                *v.damage = d.min(d - p + s).round_ties_even() as i32;
                *v.shield = (s - p).max(0.0).round_ties_even() as i32;
                *v.last_hitter = shot.shooter;
            }
        }
        for s in &mut self.list {
            let d2 = (f64::from(shot.x) - f64::from(s.x)).powi(2)
                + (f64::from(shot.y) - f64::from(s.y)).powi(2);
            if s.kind == ShotKind::Drone && d2 < range_sq {
                s.kind = ShotKind::Gone;
            }
        }
    }
}

/// VB's `Sin5`/`Cos5`-style tables, rounded to `Single` like VB's `trigx`.
fn step(len: f64, angle: i32) -> (f32, f32) {
    ((len * sine(angle)) as f32, (len * cosine(angle)) as f32)
}

fn outside(shot: &Shot) -> bool {
    let out = |v: f32| !(0.0..=300.0).contains(&v);
    out(shot.x) || out(shot.y)
}

/// The first robot, in index order, that `test` picks.
fn first(robots: &[Victim], test: impl Fn(&Victim) -> bool) -> Option<usize> {
    robots.iter().position(test)
}

/// Marks `shot` as a pending hit on a robot and credits the shooter.
fn hit(shot: &mut Shot, h: Hit, robots: &mut [Victim]) {
    if let Hit::Damage(r) = h {
        *robots[r].last_hitter = shot.shooter;
    }
    shot.kind = ShotKind::Hit(h);
}

/// A pending hit lands. The robot flashes its hit icon, or its block icon
/// when the shield took all of it (VB's shot manager), and the hit or block
/// sound to play is returned. Hellbores make no sound.
fn apply(h: Hit, power: i32, robots: &mut [Victim]) -> Option<Sound> {
    let flash = |v: &mut Victim, slot: u8, wanted: bool| {
        if wanted {
            v.icon.flash(slot);
        }
    };
    match h {
        Hit::Damage(r) => {
            let v = &mut robots[r];
            *v.shield -= power;
            if *v.shield < 0 {
                *v.damage += *v.shield;
                *v.shield = 0;
                let wanted = v.hit_icon;
                flash(v, icon_state::HIT, wanted);
                Some(Sound::event(r, &v.own_sounds, sound::HIT, Stock::Hit))
            } else {
                let wanted = v.block_icon;
                flash(v, icon_state::BLOCK, wanted);
                Some(Sound::event(r, &v.own_sounds, sound::BLOCK, Stock::Hit))
            }
        }
        Hit::Stun(r) => {
            let v = &mut robots[r];
            *v.stunned += power;
            let wanted = v.hit_icon;
            flash(v, icon_state::HIT, wanted);
            Some(Sound::event(r, &v.own_sounds, sound::HIT, Stock::Hit))
        }
        Hit::ShieldBreak(r) => {
            let v = &mut robots[r];
            *v.shield = 0;
            let wanted = v.hit_icon;
            flash(v, icon_state::HIT, wanted);
            None
        }
    }
}

/// A drone's move toward (tx, ty).
fn chase(shot: &mut Shot, tx: f32, ty: f32) {
    let toward = |v: f32, t: f32| if v < t { DRONE_STEP } else { -DRONE_STEP };
    if (shot.y - ty).abs() <= DRONE_LOCK {
        shot.x += toward(shot.x, tx);
    } else if (shot.x - tx).abs() <= DRONE_LOCK {
        shot.y += toward(shot.y, ty);
    } else {
        shot.x += toward(shot.x, tx);
        shot.y += toward(shot.y, ty);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bot {
        x: i32,
        y: i32,
        alive: bool,
        shield: i32,
        damage: i32,
        stunned: i32,
        last_hitter: Option<usize>,
        icon: IconState,
        own_sounds: [bool; SLOTS],
    }

    fn bot(x: i32, y: i32) -> Bot {
        Bot {
            x,
            y,
            alive: true,
            shield: 0,
            damage: 100,
            stunned: 0,
            last_hitter: None,
            icon: IconState::default(),
            own_sounds: [false; SLOTS],
        }
    }

    /// One shot pass; returns the sounds it made.
    fn pass(shots: &mut Shots, chronon: i32, bots: &mut [Bot]) -> Vec<Sound> {
        let mut v: Vec<Victim> = bots
            .iter_mut()
            .map(|b| Victim {
                x: b.x,
                y: b.y,
                alive: b.alive,
                shield: &mut b.shield,
                damage: &mut b.damage,
                stunned: &mut b.stunned,
                last_hitter: &mut b.last_hitter,
                icon: &mut b.icon,
                hit_icon: true,
                block_icon: true,
                own_sounds: b.own_sounds,
            })
            .collect();
        let mut sounds = Sounds::default();
        shots.advance(chronon, &mut v, &mut sounds);
        sounds.take()
    }

    #[test]
    fn hits_blocks_and_blasts_make_sounds() {
        // A bullet lands on an unshielded robot with no sounds of its own,
        // then on one with its own block sound and a big shield.
        let mut bots = [bot(150, 150), bot(150, 50)];
        bots[1].shield = 50;
        bots[1].own_sounds[usize::from(sound::BLOCK)] = true;
        let mut shots = Shots::default();
        shots.add(fired(ShotKind::Bullet, 150.0, 162.0, 0, 10));
        shots.add(fired(ShotKind::Bullet, 150.0, 62.0, 0, 10));
        assert_eq!(pass(&mut shots, 1, &mut bots), vec![]);
        assert_eq!(
            pass(&mut shots, 2, &mut bots),
            vec![Sound::Stock(Stock::Hit), Sound::Robot { robot: 1, slot: 2 }]
        );
        shots.add(Shot {
            fire_time: 0,
            ..fired(ShotKind::TacNuke, 20.0, 20.0, 0, 10)
        });
        let blasts: Vec<Vec<Sound>> = (3..=10).map(|c| pass(&mut shots, c, &mut bots)).collect();
        assert_eq!(blasts.last(), Some(&vec![Sound::Stock(Stock::Blast)]));
        assert!(blasts[..blasts.len() - 1].iter().all(Vec::is_empty));
    }

    fn fired(kind: ShotKind, x: f32, y: f32, angle: i32, power: i32) -> Shot {
        Shot {
            angle,
            power,
            shooter: Some(9),
            ..Shot::new(kind, x, y)
        }
    }

    #[test]
    fn a_bullet_hits_then_does_damage_a_chronon_later() {
        // Bullet heading right at 12 pixels a chronon toward a robot 30 away.
        let mut shots = Shots::default();
        shots.add(fired(ShotKind::Bullet, 100.0, 150.0, 90, 20));
        let mut bots = [bot(50, 50), bot(130, 150)];
        bots[1].shield = 5;
        pass(&mut shots, 0, &mut bots); // x = 112
        assert_eq!(shots.iter().next().unwrap().kind, ShotKind::Bullet);
        pass(&mut shots, 1, &mut bots); // x = 124: within 10
        assert_eq!(
            shots.iter().next().unwrap().kind,
            ShotKind::Hit(Hit::Damage(1))
        );
        assert_eq!(bots[1].last_hitter, Some(9));
        assert_eq!((bots[1].shield, bots[1].damage), (5, 100));
        pass(&mut shots, 2, &mut bots);
        assert_eq!((bots[1].shield, bots[1].damage), (0, 85));
        // A pass with only a hit left clears the list.
        assert_eq!(shots.iter().count(), 0);
    }

    #[test]
    fn a_bullet_that_jumps_over_a_robot_still_hits() {
        // Robot sits between two 12-pixel steps, more than 10 from each.
        let mut shots = Shots::default();
        shots.add(fired(ShotKind::Bullet, 100.0, 150.0, 90, 20));
        let mut bots = [bot(106, 158)];
        pass(&mut shots, 0, &mut bots);
        assert_eq!(
            shots.iter().next().unwrap().kind,
            ShotKind::Hit(Hit::Damage(0))
        );
    }

    #[test]
    fn shots_leaving_the_arena_are_gone_and_slots_are_reused() {
        let mut shots = Shots::default();
        shots.add(fired(ShotKind::Missile, 298.0, 150.0, 90, 10));
        shots.add(fired(ShotKind::Missile, 100.0, 50.0, 180, 10));
        pass(&mut shots, 0, &mut []);
        assert_eq!(shots.iter().count(), 1);
        pass(&mut shots, 1, &mut []);
        shots.add(fired(ShotKind::Missile, 10.0, 10.0, 180, 10));
        assert_eq!(shots.list.len(), 2);
        assert_eq!(shots.list[0].x, 10.0);
    }

    #[test]
    fn stunners_and_hellbores() {
        let mut shots = Shots::default();
        shots.add(fired(ShotKind::Stunner, 100.0, 150.0, 90, 7));
        shots.add(fired(ShotKind::Hellbore, 150.0, 100.0, 180, 20));
        let mut bots = [bot(115, 150), bot(150, 125)];
        bots[1].shield = 40;
        pass(&mut shots, 0, &mut bots);
        pass(&mut shots, 1, &mut bots);
        assert_eq!(bots[0].stunned, 7);
        assert_eq!((bots[1].shield, bots[1].damage), (0, 100));
        assert_eq!(bots[0].last_hitter, None);
    }

    #[test]
    fn explosive_bullets_go_off_four_chronons_after_hitting() {
        let mut shots = Shots::default();
        shots.add(fired(ShotKind::ExplosiveBullet, 100.0, 150.0, 90, 10));
        let mut bots = [bot(110, 150), bot(140, 150), bot(160, 150)];
        pass(&mut shots, 0, &mut bots);
        assert_eq!(shots.iter().next().unwrap().kind, ShotKind::Detonation);
        for c in 1..4 {
            pass(&mut shots, c, &mut bots);
            assert_eq!(bots[0].damage, 100);
        }
        pass(&mut shots, 4, &mut bots);
        // 2 × power, out to 45 pixels from where it hit.
        assert_eq!(bots[0].damage, 80);
        assert_eq!(bots[1].damage, 80);
        assert_eq!(bots[2].damage, 100);
    }

    #[test]
    fn nukes_and_mines_wait_their_turn() {
        let mut shots = Shots::default();
        shots.add(fired(ShotKind::TacNuke, 150.0, 150.0, 0, 10));
        shots.add(fired(ShotKind::MegaNuke, 50.0, 50.0, 0, 7));
        shots.add(fired(ShotKind::Mine, 250.0, 250.0, 0, 30));
        let mut bots = [bot(150, 200), bot(50, 100), bot(255, 250)];
        bots[1].shield = 4;
        for c in 0..10 {
            pass(&mut shots, c, &mut bots);
        }
        assert_eq!(bots[0].damage, 100);
        pass(&mut shots, 10, &mut bots);
        assert_eq!(bots[0].damage, 80);
        // The mine armed at chronon 10 and hits at 11.
        assert_eq!(bots[2].damage, 100);
        pass(&mut shots, 11, &mut bots);
        assert_eq!(bots[2].damage, 70);
        for c in 12..=20 {
            pass(&mut shots, c, &mut bots);
        }
        // 1.5 × 7 = 10.5 against a shield of 4: damage 93.5 rounds to 94.
        assert_eq!((bots[1].shield, bots[1].damage), (0, 94));
    }

    #[test]
    fn drones_chase_and_can_be_shot_down() {
        let mut shots = Shots::default();
        let drone = Shot {
            target: 0,
            fire_time: 100,
            ..fired(ShotKind::Drone, 100.0, 100.0, 0, 12)
        };
        shots.add(drone);
        let mut bots = [bot(130, 140)];
        pass(&mut shots, 0, &mut bots);
        let s = *shots.iter().next().unwrap();
        assert_eq!((s.x, s.y), (102.0, 102.0));

        // A bullet about 2 pixels from the drone: the drone checks before
        // the bullet (later in the list) moves, and both are destroyed.
        shots.add(fired(ShotKind::Bullet, 100.0, 103.0, 0, 5));
        pass(&mut shots, 1, &mut bots);
        assert_eq!(shots.iter().count(), 0);
    }

    #[test]
    fn the_phantom_shot_at_the_origin_downs_one_drone() {
        let mut shots = Shots::default();
        let drone = |x| Shot {
            target: 0,
            fire_time: 100,
            ..fired(ShotKind::Drone, x, 3.0, 0, 12)
        };
        shots.add(drone(3.0));
        shots.add(drone(4.0));
        let mut bots = [bot(200, 200)];
        pass(&mut shots, 0, &mut bots);
        let left: Vec<_> = shots.iter().collect();
        assert_eq!(left.len(), 1);
        assert_eq!((left[0].x, left[0].y), (6.0, 5.0));
    }

    #[test]
    fn lasers_hit_their_target_and_hide_from_radar_until_then() {
        let mut shots = Shots::default();
        shots.add(Shot {
            target: 1,
            ..fired(ShotKind::Laser, 140.0, 150.0, 90, 6)
        });
        assert_eq!(shots.on_radar().count(), 0);
        let mut bots = [bot(100, 150), bot(150, 150)];
        pass(&mut shots, 0, &mut bots);
        assert_eq!(shots.on_radar().count(), 1);
        pass(&mut shots, 1, &mut bots);
        assert_eq!(bots[1].damage, 94);
    }
}
