//! Tournaments (RoboWar 5's `InizTournament` and `TournamentD`): every
//! robot duels every other, then robots fight in random groups of six,
//! then the top six may meet again in the Winners' Circle. Scores are each
//! robot's battle points, normalised the way VB did so duels and group
//! rounds weigh alike.
//!
//! `Tournament` plans the matches and keeps the scores; `Runner` fights
//! them in `Arena`s a slice of time at a time, so a window can show
//! progress and stop it.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::arena::Robot;
use crate::arena::engine::Arena;
use crate::arena::hardware::{self, Points};
use crate::arena::rng::Rng;

/// Robots in a group round (and in the Winners' Circle).
pub const GROUP_SIZE: usize = 6;
/// Battles each group of six fights.
pub const GROUP_BATTLES: u32 = 6;
/// Winners' Circle group battles per group round setting (VB: 6 * 16).
pub const CIRCLE_GROUP_BATTLES: u32 = 96;

/// How a tournament is fought (the Tournament window's options).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Battles in each duel ("Duels - Robot meets each other n times").
    pub duels: u32,
    /// Group rounds per robot ("Group Rounds ... n times").
    pub groups: u32,
    pub winners_circle: bool,
    pub move_and_shoot: bool,
    /// "Allow -200 > Energy": no deaths from overloading.
    pub allow_low_energy: bool,
    pub mac_scoring: bool,
}

impl Default for Settings {
    /// VB's defaults.
    fn default() -> Self {
        Self {
            duels: 10,
            groups: 6,
            winners_circle: true,
            move_and_shoot: false,
            allow_low_energy: false,
            mac_scoring: false,
        }
    }
}

impl Settings {
    /// Why a tournament of `n` robots can't run, in VB's words. A Winners'
    /// Circle with fewer than 7 robots is for the caller to ask about.
    pub fn check(&self, n: usize) -> Result<(), &'static str> {
        if self.duels == 0 && self.groups == 0 {
            Err(
                "You need at least 1 duel round per robot or 1 group round per robot to run a tournament.",
            )
        } else if n < 2 {
            Err("You need to choose at least 2 robots to run a tournament.")
        } else if n < GROUP_SIZE && self.groups != 0 {
            Err("You need to choose at least 6 robots to run a tournament with group rounds.")
        } else {
            Ok(())
        }
    }

    /// Whether the Winners' Circle can run: it takes the top six of at
    /// least seven.
    pub fn circle_possible(n: usize) -> bool {
        n > GROUP_SIZE
    }

    /// Battles in a Winners' Circle duel (VB: duels * 8 \ 3).
    pub fn circle_duels(&self) -> u32 {
        self.duels * 8 / 3
    }

    fn scoring_caption(&self) -> &'static str {
        if self.mac_scoring {
            "Scoring: Mac (4.5.2)"
        } else {
            "Scoring: Standard"
        }
    }
}

/// The tournament classes (Type). Each sets the hardware limit; Custom is
/// whatever the options say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Mortal,
    Titan,
    LittleLeague,
    AustralianRules,
    Custom,
}

impl Class {
    pub const ALL: [Class; 5] = [
        Class::Mortal,
        Class::Titan,
        Class::LittleLeague,
        Class::AustralianRules,
        Class::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Class::Mortal => "Mortal",
            Class::Titan => "Titan",
            Class::LittleLeague => "Little League",
            Class::AustralianRules => "\"Australian Rules\"",
            Class::Custom => "Custom",
        }
    }

    /// The hardware point limit it sets (`None`: no limit), and whether it
    /// turns the Winners' Circle on (Titan leaves it as it was).
    pub fn preset(self) -> Option<(Option<u32>, bool)> {
        match self {
            Class::Mortal => Some((Some(9), true)),
            Class::Titan => Some((Some(23), false)),
            Class::LittleLeague => Some((Some(2), true)),
            Class::AustralianRules => Some((None, true)),
            Class::Custom => None,
        }
    }
}

/// Which robots may enter (VB's `DoesCheat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    /// Hardware points allowed; `None` for no limit (and no checking).
    pub hardware_limit: Option<u32>,
    pub drones: bool,
    pub lasers: bool,
}

impl Default for Rules {
    /// VB's defaults: Mortal, lasers allowed, drones not.
    fn default() -> Self {
        Self {
            hardware_limit: Some(9),
            drones: false,
            lasers: true,
        }
    }
}

/// How a robot breaks the rules, and what would let it in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Breach {
    /// Values the Hardware Store doesn't sell.
    DisallowedValues,
    TooManyPoints {
        points: u32,
        limit: u32,
    },
    Drones,
    Lasers,
}

impl Breach {
    /// VB's message.
    pub fn message(self) -> String {
        match self {
            Breach::DisallowedValues => "The robot has disallowed hardware values.".into(),
            Breach::TooManyPoints { points, limit } => {
                format!("The robot has {points} hardware points, more than the {limit} allowed.")
            }
            Breach::Drones => "The robot uses Drones. You've set them to be disallowed.".into(),
            Breach::Lasers => "The robot uses Lasers. You've set them to be disallowed.".into(),
        }
    }
}

impl Rules {
    /// Whether `robot` may enter. With no hardware limit nothing is
    /// checked, as in VB.
    pub fn check(&self, robot: &Robot) -> Option<Breach> {
        let limit = self.hardware_limit?;
        let hw = &robot.hardware;
        let Points::Total(points) = hardware::points(hw) else {
            return Some(Breach::DisallowedValues);
        };
        // VB checked these in this order, the last one found winning.
        if hw.lasers != 0 && !self.lasers {
            Some(Breach::Lasers)
        } else if hw.drones != 0 && !self.drones {
            Some(Breach::Drones)
        } else if points > limit {
            Some(Breach::TooManyPoints { points, limit })
        } else {
            None
        }
    }

    /// The change that would let a robot with `breach` in (VB's Cancel
    /// button): the next class up, no checking, or allowing the weapon.
    pub fn fix(&self, breach: Breach) -> (Rules, &'static str) {
        match breach {
            Breach::DisallowedValues => (
                Rules {
                    hardware_limit: None,
                    ..*self
                },
                "Turn Off Hardware Checking",
            ),
            Breach::TooManyPoints { .. } => match self.hardware_limit {
                Some(l) if l <= 2 => (
                    Rules {
                        hardware_limit: Some(9),
                        ..*self
                    },
                    "Change to Mortal",
                ),
                Some(l) if l <= 9 => (
                    Rules {
                        hardware_limit: Some(23),
                        ..*self
                    },
                    "Change to Titan",
                ),
                _ => (
                    Rules {
                        hardware_limit: None,
                        ..*self
                    },
                    "Remove the Limit",
                ),
            },
            Breach::Drones => (
                Rules {
                    drones: true,
                    ..*self
                },
                "Allow Drones",
            ),
            Breach::Lasers => (
                Rules {
                    lasers: true,
                    ..*self
                },
                "Allow Lasers",
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Duels,
    Groups,
    CircleDuels,
    CircleGroup,
}

/// Some battles between the same robots, who keep their HISTORY from one to
/// the next (VB cleared it only when it loaded new robots).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub stage: Stage,
    /// Entries (indexes into the tournament's robots). In the Winners'
    /// Circle, also the robots' ranks are known.
    pub robots: Vec<usize>,
    pub battles: u32,
    /// Which duel, group or circle duel this is, from 0, and how many
    /// there are.
    pub number: u32,
    pub of: u32,
    /// For circle duels: the two robots' ranks, from 1.
    ranks: (usize, usize),
}

impl Match {
    /// The window caption for its battle `round` (from 1), as VB put it.
    pub fn label(&self, round: u32) -> String {
        match self.stage {
            Stage::Duels => format!(
                "Duel {} of {} - Round {round} of {}",
                self.number + 1,
                self.of,
                self.battles
            ),
            Stage::Groups => format!(
                "Group Round {} of {}",
                self.number * GROUP_BATTLES + round,
                self.of * GROUP_BATTLES
            ),
            Stage::CircleDuels => format!(
                "Winners' Circle - Robot {} vs Robot {} - Round {round} of {}",
                self.ranks.0, self.ranks.1, self.battles
            ),
            Stage::CircleGroup => {
                format!("Winners' Circle Group - Battle {round} of {}", self.battles)
            }
        }
    }
}

/// One robot's line in the results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing {
    pub entry: usize,
    pub solo: i64,
    pub group: i64,
    pub total: i64,
    pub circle: Option<CircleScore>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CircleScore {
    pub solo: i64,
    pub group: i64,
    pub final_score: i64,
}

/// The finished tournament, best first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Results {
    pub settings: Settings,
    pub standings: Vec<Standing>,
}

/// VB's `TFixTabs2`: names padded to 25 characters, or cut to 20.
fn pad_name(name: &str) -> String {
    let len = name.chars().count();
    if len < 25 {
        format!("{name}{}", " ".repeat(25 - len))
    } else {
        name.chars().take(20).collect()
    }
}

impl Results {
    /// Whether the Winners' Circle ran.
    pub fn has_circle(&self) -> bool {
        self.standings.iter().any(|s| s.circle.is_some())
    }

    /// The table VB showed and saved: tab-separated, one robot a line.
    pub fn table(&self, names: &[String]) -> String {
        let mut text = String::from("Name\t\t\tSolo\tGroup\tTotal");
        if self.has_circle() {
            text.push_str("\tWC Solo\tWC Group\tFinal");
        }
        for s in &self.standings {
            let name = names.get(s.entry).map_or("", String::as_str);
            text.push_str(&format!(
                "\n{}\t{}\t{}\t{}",
                pad_name(name),
                s.solo,
                s.group,
                s.total
            ));
            if let Some(c) = s.circle {
                text.push_str(&format!("\t{}\t\t{}\t\t{}", c.solo, c.group, c.final_score));
            }
        }
        text
    }

    /// The results file: the table, then when and how the tournament ran.
    /// `completed` is the date and time, `minutes` how long it took.
    pub fn file_text(&self, names: &[String], completed: &str, minutes: f64) -> String {
        let table = self
            .table(names)
            .replacen("Name\t\t\t", &format!("Name{}", "\t".repeat(5)), 1);
        format!(
            "{table}\n\n\n********\n\nTournament completed {completed}\nCompleted in {minutes:.1} minutes\nDuels {} - Groups {}\n{}\nRoboWar Version {}\n",
            self.settings.duels,
            self.settings.groups,
            self.settings.scoring_caption(),
            env!("CARGO_PKG_VERSION"),
        )
    }
}

/// Plans a tournament's matches and keeps its scores.
#[derive(Debug, Clone)]
pub struct Tournament {
    n: usize,
    settings: Settings,
    queue: VecDeque<Match>,
    current: Option<Match>,
    circle_planned: bool,
    solo: Vec<i64>,
    group_raw: Vec<i64>,
    group_fights: Vec<u32>,
    /// The top six after duels and groups, best first, once known.
    circle: Vec<usize>,
    circle_solo: Vec<i64>,
    circle_group: Vec<i64>,
}

impl Tournament {
    /// A tournament of `n` robots. Group rounds are drawn from `rng`.
    pub fn new(n: usize, settings: Settings, rng: &mut Rng) -> Self {
        let mut queue = VecDeque::new();
        if settings.duels > 0 {
            let pairs = (n * n.saturating_sub(1) / 2) as u32;
            let mut number = 0;
            for a in 0..n {
                for b in a + 1..n {
                    queue.push_back(Match {
                        stage: Stage::Duels,
                        robots: vec![a, b],
                        battles: settings.duels,
                        number,
                        of: pairs,
                        ranks: (0, 0),
                    });
                    number += 1;
                }
            }
        }
        if settings.groups > 0 && n >= GROUP_SIZE {
            let groups = n as u32 * settings.groups;
            for number in 0..groups {
                // Six different robots, drawn as VB did.
                let mut robots: Vec<usize> = Vec::with_capacity(GROUP_SIZE);
                while robots.len() < GROUP_SIZE {
                    let r = ((n as f64) * rng.next_f64()) as usize;
                    if !robots.contains(&r) {
                        robots.push(r);
                    }
                }
                queue.push_back(Match {
                    stage: Stage::Groups,
                    robots,
                    battles: GROUP_BATTLES,
                    number,
                    of: groups,
                    ranks: (0, 0),
                });
            }
        }
        Self {
            n,
            settings,
            queue,
            current: None,
            circle_planned: false,
            solo: vec![0; n],
            group_raw: vec![0; n],
            group_fights: vec![0; n],
            circle: Vec::new(),
            circle_solo: vec![0; GROUP_SIZE],
            circle_group: vec![0; GROUP_SIZE],
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    fn circle_runs(&self) -> bool {
        self.settings.winners_circle && Settings::circle_possible(self.n)
    }

    /// How many battles the whole tournament fights.
    pub fn total_battles(&self) -> u64 {
        let n = self.n as u64;
        let s = &self.settings;
        let mut total = n * n.saturating_sub(1) / 2 * u64::from(s.duels);
        if n >= GROUP_SIZE as u64 {
            total += n * u64::from(s.groups) * u64::from(GROUP_BATTLES);
        }
        if self.circle_runs() {
            total += 15 * u64::from(s.circle_duels());
            total += u64::from(CIRCLE_GROUP_BATTLES) * u64::from(s.groups);
        }
        total
    }

    /// The next match to fight, or `None` when the tournament is over.
    pub fn next_match(&mut self) -> Option<Match> {
        if self.queue.is_empty() && !self.circle_planned && self.circle_runs() {
            self.plan_circle();
        }
        let m = self.queue.pop_front()?;
        self.current = Some(m.clone());
        Some(m)
    }

    /// The Winners' Circle: the top six duel each other, then fight as one
    /// group.
    fn plan_circle(&mut self) {
        self.circle_planned = true;
        self.circle = self
            .main_standings()
            .iter()
            .take(GROUP_SIZE)
            .map(|s| s.entry)
            .collect();
        let s = &self.settings;
        if s.duels > 0 {
            let mut number = 0;
            for a in 0..GROUP_SIZE {
                for b in a + 1..GROUP_SIZE {
                    self.queue.push_back(Match {
                        stage: Stage::CircleDuels,
                        robots: vec![self.circle[a], self.circle[b]],
                        battles: s.circle_duels(),
                        number,
                        of: 15,
                        ranks: (a + 1, b + 1),
                    });
                    number += 1;
                }
            }
        }
        if s.groups > 0 {
            self.queue.push_back(Match {
                stage: Stage::CircleGroup,
                robots: self.circle.clone(),
                battles: CIRCLE_GROUP_BATTLES * s.groups,
                number: 0,
                of: 1,
                ranks: (0, 0),
            });
        }
    }

    /// The points each robot of the current match scored over its battles,
    /// in the match's order.
    pub fn record(&mut self, scores: &[i32]) {
        let Some(m) = self.current.take() else {
            return;
        };
        for (k, (&entry, &score)) in m.robots.iter().zip(scores).enumerate() {
            let score = i64::from(score);
            match m.stage {
                Stage::Duels => self.solo[entry] += score,
                Stage::Groups => {
                    self.group_raw[entry] += score;
                    self.group_fights[entry] += 1;
                }
                Stage::CircleDuels => {
                    let rank = if k == 0 { m.ranks.0 } else { m.ranks.1 };
                    self.circle_solo[rank - 1] += score;
                }
                Stage::CircleGroup => self.circle_group[k] += score,
            }
        }
    }

    /// A robot's group score, scaled so group rounds weigh like the duels
    /// (VB's "Camden's formula"), rounded as VB's `CLng` does.
    fn group_score(&self, entry: usize) -> i64 {
        let fights = self.group_fights[entry];
        if fights == 0 {
            return 0;
        }
        let per = if self.settings.duels != 0 {
            self.settings.duels
        } else {
            self.settings.groups
        };
        let scaled = self.group_raw[entry] as f64 * f64::from(per) / (12.0 * f64::from(fights))
            * (self.n as f64 - 1.0);
        scaled.round_ties_even() as i64
    }

    /// Standings after the duels and group rounds, best first (ties keep
    /// entry order, as VB's pick-the-highest loop did).
    fn main_standings(&self) -> Vec<Standing> {
        let mut standings: Vec<Standing> = (0..self.n)
            .map(|entry| {
                let group = self.group_score(entry);
                Standing {
                    entry,
                    solo: self.solo[entry],
                    group,
                    total: self.solo[entry] + group,
                    circle: None,
                }
            })
            .collect();
        standings.sort_by_key(|s| std::cmp::Reverse(s.total));
        standings
    }

    /// The results so far (complete once `next_match` has returned `None`).
    pub fn results(&self) -> Results {
        let mut standings = self.main_standings();
        if self.circle_planned && !self.circle.is_empty() {
            let n1 = self.n as i64 - 1;
            let s = &self.settings;
            let (duels, groups) = (i64::from(s.duels), i64::from(s.groups));
            let group_circle = |score: i64| -> i64 {
                if groups == 0 {
                    0
                } else if duels != 0 {
                    score * n1 * duels / (384 * groups)
                } else {
                    score * n1 * groups / (384 * groups)
                }
            };
            for standing in standings.iter_mut().take(GROUP_SIZE) {
                let rank = self
                    .circle
                    .iter()
                    .position(|&e| e == standing.entry)
                    .expect("in the circle");
                let solo = self.circle_solo[rank] * n1 * 3 / 80;
                let group = group_circle(self.circle_group[rank]);
                standing.circle = Some(CircleScore {
                    solo,
                    group,
                    final_score: standing.total + solo + group,
                });
            }
            // The top six are re-ranked by their final scores.
            let final_of = |s: &Standing| s.circle.map_or(0, |c| c.final_score);
            standings[..GROUP_SIZE].sort_by_key(|s| std::cmp::Reverse(final_of(s)));
        }
        Results {
            settings: self.settings.clone(),
            standings,
        }
    }
}

/// What a `Runner` is doing.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// Fighting: the battle's caption, and battles finished of the total.
    Running {
        label: String,
        battles_done: u64,
        total: u64,
    },
    Done(Results),
}

/// Fights a tournament's battles.
pub struct Runner {
    tournament: Tournament,
    robots: Vec<Robot>,
    rng: Rng,
    /// The match being fought, its arena, and its battles started.
    current: Option<(Match, Arena, u32)>,
    battles_done: u64,
    total: u64,
    label: String,
}

impl Runner {
    /// A tournament between `robots`, drawn from `seed`.
    pub fn new(robots: Vec<Robot>, settings: Settings, seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let tournament = Tournament::new(robots.len(), settings, &mut rng);
        let total = tournament.total_battles();
        Self {
            tournament,
            robots,
            rng,
            current: None,
            battles_done: 0,
            total,
            label: String::new(),
        }
    }

    pub fn robots(&self) -> &[Robot] {
        &self.robots
    }

    /// The arena of the battle being fought, if any.
    pub fn arena(&self) -> Option<&Arena> {
        self.current.as_ref().map(|(_, a, _)| a)
    }

    fn arena_for(&self, m: &Match) -> Arena {
        let s = self.tournament.settings();
        let mut arena = Arena::new();
        for &entry in &m.robots {
            arena.add_robot(&self.robots[entry]);
        }
        // VB turned the 1500-chronon limit on for tournaments.
        arena.chronon_limit = true;
        arena.overloading = !s.allow_low_energy;
        arena.move_and_shoot = s.move_and_shoot;
        arena.standard_scoring = !s.mac_scoring;
        // DEBUG never stops a tournament.
        arena.debug_instruction = false;
        arena
    }

    /// Fights for about `budget`, then says where it got to.
    pub fn work(&mut self, budget: Duration) -> Status {
        let start = Instant::now();
        loop {
            if self.current.is_none() {
                let Some(m) = self.tournament.next_match() else {
                    return Status::Done(self.tournament.results());
                };
                let arena = self.arena_for(&m);
                self.current = Some((m, arena, 0));
            }
            let (m, arena, started) = self.current.as_mut().expect("a match");
            if !arena.running {
                if *started > 0 {
                    self.battles_done += 1;
                }
                if *started == m.battles {
                    let scores: Vec<i32> = arena.robots.iter().map(|r| r.score).collect();
                    self.tournament.record(&scores);
                    self.current = None;
                    continue;
                }
                let seed = (self.rng.next_f64() * f64::from(1u32 << 24)) as u32;
                arena.start_with_seed(seed);
                *started += 1;
                self.label = m.label(*started);
            }
            for _ in 0..64 {
                arena.step();
                if !arena.running {
                    break;
                }
            }
            arena.sounds.clear();
            if start.elapsed() >= budget {
                return Status::Running {
                    label: self.label.clone(),
                    battles_done: self.battles_done,
                    total: self.total,
                };
            }
        }
    }

    /// Fights the whole tournament (for tests and scripts).
    pub fn run(&mut self) -> Results {
        loop {
            if let Status::Done(results) = self.work(Duration::from_secs(1)) {
                return results;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(duels: u32, groups: u32, winners_circle: bool) -> Settings {
        Settings {
            duels,
            groups,
            winners_circle,
            ..Settings::default()
        }
    }

    /// All the matches a tournament plans, with every robot scoring
    /// `score(entry, stage)` in each.
    fn play(n: usize, s: Settings, score: impl Fn(usize, Stage) -> i32) -> (Vec<Match>, Results) {
        let mut t = Tournament::new(n, s, &mut Rng::new(1));
        let mut matches = Vec::new();
        while let Some(m) = t.next_match() {
            let scores: Vec<i32> = m.robots.iter().map(|&e| score(e, m.stage)).collect();
            t.record(&scores);
            matches.push(m);
        }
        (matches, t.results())
    }

    #[test]
    fn every_robot_duels_every_other() {
        let (matches, results) = play(3, settings(2, 0, false), |e, _| e as i32);
        let pairs: Vec<Vec<usize>> = matches.iter().map(|m| m.robots.clone()).collect();
        assert_eq!(pairs, vec![vec![0, 1], vec![0, 2], vec![1, 2]]);
        assert!(matches.iter().all(|m| m.battles == 2));
        assert_eq!(matches[1].label(2), "Duel 2 of 3 - Round 2 of 2");
        // Robot 2 scored 2 in both its duels.
        let top = &results.standings[0];
        assert_eq!((top.entry, top.solo, top.group, top.total), (2, 4, 0, 4));
        assert_eq!(
            results
                .standings
                .iter()
                .map(|s| s.entry)
                .collect::<Vec<_>>(),
            vec![2, 1, 0]
        );
    }

    #[test]
    fn group_rounds_draw_six_different_robots() {
        let (matches, _) = play(8, settings(0, 2, false), |_, _| 0);
        assert_eq!(matches.len(), 16);
        for m in &matches {
            assert_eq!(m.battles, 6);
            let mut r = m.robots.clone();
            r.sort();
            r.dedup();
            assert_eq!(r.len(), 6);
            assert!(r.iter().all(|&e| e < 8));
        }
        assert_eq!(matches[2].label(4), "Group Round 16 of 96");
    }

    #[test]
    fn group_scores_are_scaled_like_vbs() {
        let s = settings(10, 6, false);
        let mut t = Tournament::new(7, s, &mut Rng::new(3));
        while let Some(m) = t.next_match() {
            let scores = vec![5; m.robots.len()];
            t.record(&scores);
        }
        let results = t.results();
        for st in &results.standings {
            let fights = t.group_fights[st.entry];
            // 5 points a group, scaled by duels / (12 * groups fought) * (n - 1).
            let expected = (5.0 * fights as f64 * 10.0 / (12.0 * fights as f64) * 6.0)
                .round_ties_even() as i64;
            assert_eq!(st.group, expected);
            assert_eq!(st.solo, 6 * 5);
            assert_eq!(st.total, st.solo + st.group);
        }
    }

    #[test]
    fn the_winners_circle_reranks_the_top_six() {
        // Robot 6 does worst in the main rounds but best in the circle.
        let score = |e: usize, stage: Stage| match stage {
            Stage::Duels | Stage::Groups => 10 - e as i32,
            Stage::CircleDuels | Stage::CircleGroup => e as i32 * 10,
        };
        let (matches, results) = play(8, settings(3, 1, true), score);
        let circle: Vec<&Match> = matches
            .iter()
            .filter(|m| matches!(m.stage, Stage::CircleDuels | Stage::CircleGroup))
            .collect();
        assert_eq!(circle.len(), 16);
        assert!(circle[..15].iter().all(|m| m.battles == 8));
        assert_eq!(circle[15].battles, 96);
        assert_eq!(
            circle[0].label(1),
            "Winners' Circle - Robot 1 vs Robot 2 - Round 1 of 8"
        );
        // The top six after the main rounds are robots 0-5; 6 and 7 stay
        // out and keep their places.
        let order: Vec<usize> = results.standings.iter().map(|s| s.entry).collect();
        assert_eq!(order, vec![5, 4, 3, 2, 1, 0, 6, 7]);
        assert!(results.standings[6].circle.is_none());
        let top = results.standings[0].circle.unwrap();
        // Robot 5 scored 50 in each of its 5 circle duels: 250 * 7 * 3 / 80.
        assert_eq!(top.solo, 250 * 7 * 3 / 80);
        assert_eq!(top.group, 50 * 7 * 3 / 384);
        assert_eq!(
            top.final_score,
            results.standings[0].total + top.solo + top.group
        );
        assert!(
            results
                .table(&vec!["x".into(); 8])
                .starts_with("Name\t\t\tSolo\tGroup\tTotal\tWC Solo\tWC Group\tFinal\nx")
        );
    }

    #[test]
    fn a_small_field_skips_the_circle() {
        let (matches, results) = play(6, settings(1, 1, true), |_, _| 1);
        assert!(
            matches
                .iter()
                .all(|m| matches!(m.stage, Stage::Duels | Stage::Groups))
        );
        assert!(!results.has_circle());
        let t = Tournament::new(6, settings(1, 1, true), &mut Rng::new(1));
        assert_eq!(t.total_battles(), 15 + 36);
    }

    #[test]
    fn settings_are_checked_like_vbs() {
        assert!(settings(0, 0, false).check(8).is_err());
        assert!(settings(1, 0, false).check(1).is_err());
        assert!(settings(1, 1, false).check(5).is_err());
        assert!(settings(1, 0, false).check(2).is_ok());
    }

    #[test]
    fn rules_check_hardware_and_weapons() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/robots");
        let standard = crate::arena::read_robot_file(&root.join("Standard.RWR")).unwrap();
        // Standard.RWR is a 9-point Mortal.
        let rules = Rules::default();
        assert_eq!(rules.check(&standard), None);
        let mut big = standard.clone();
        big.hardware.missiles = 1;
        let breach = rules.check(&big).unwrap();
        assert_eq!(
            breach,
            Breach::TooManyPoints {
                points: 10,
                limit: 9
            }
        );
        let (titan, label) = rules.fix(breach);
        assert_eq!((titan.hardware_limit, label), (Some(23), "Change to Titan"));
        assert_eq!(titan.check(&big), None);
        let mut droned = standard.clone();
        droned.hardware.drones = 2;
        assert_eq!(rules.check(&droned), Some(Breach::Drones));
        // Allowed, its drones still cost a point too many.
        assert!(matches!(
            rules.fix(Breach::Drones).0.check(&droned),
            Some(Breach::TooManyPoints { points: 10, .. })
        ));
        let mut odd = standard;
        odd.hardware.energy = 77;
        assert_eq!(rules.check(&odd), Some(Breach::DisallowedValues));
        let unlimited = Rules {
            hardware_limit: None,
            ..rules
        };
        assert_eq!(unlimited.check(&odd), None);
    }

    #[test]
    fn a_runner_fights_real_battles_to_the_end() {
        // Two robots that crash at once and one that idles: the idler
        // wins every duel.
        use crate::arena::vm::Instruction;
        let crash = Robot {
            name: "Crash".into(),
            code: vec![1, 0, Instruction::Division.to_magic()],
            ..Robot::default()
        };
        let idle = Robot {
            name: "Idle".into(),
            code: vec![
                Instruction::Sync.to_magic(),
                0,
                Instruction::Jump.to_magic(),
            ],
            ..Robot::default()
        };
        let robots = vec![crash.clone(), idle, crash];
        let mut runner = Runner::new(robots, settings(2, 0, false), 7);
        let results = runner.run();
        assert_eq!(results.standings[0].entry, 1);
        assert!(results.standings[0].total > results.standings[1].total);
        let names: Vec<String> = runner.robots().iter().map(|r| r.name.clone()).collect();
        let text = results.file_text(&names, "1/1/2027, 12:00:00", 0.1);
        assert!(text.starts_with("Name\t\t\t\t\tSolo\tGroup\tTotal\nIdle "));
        assert!(text.contains("Duels 2 - Groups 0\nScoring: Standard\nRoboWar Version "));
    }

    #[test]
    fn names_are_padded_or_cut_like_vbs() {
        assert_eq!(pad_name("Bot").len(), 25);
        assert_eq!(pad_name(&"x".repeat(30)), "x".repeat(20));
    }
}
