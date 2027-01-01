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
use crate::arena::engine::{Arena, LogKiller, LogLine};
use crate::arena::hardware::{self, Points};
use crate::arena::rng::Rng;

/// What a robot's team tag says (the first line of a master's code, as
/// VB's team tournament read it): `#!!Master\First Servant\Second Servant\`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamTag {
    NotMaster,
    /// The servants' robot names; a missing second servant means the
    /// first one twice, as in VB.
    Master(String, String),
    /// It starts `#!!Master` but names no servant.
    Malformed,
}

/// VB's advice for a bad tag.
pub const TEAM_TAG_HELP: &str = "The team tag should be the first line of the master robot, \
    like this:\n    #!!Master\\Name of first Servant\\Name of second Servant\\";

/// Reads a robot's team tag.
pub fn team_tag(source: &str) -> TeamTag {
    let first = source.lines().next().unwrap_or("");
    let mut parts = first.split('\\');
    if parts.next().map(str::trim) != Some("#!!Master") {
        return TeamTag::NotMaster;
    }
    // Names are robot names; VB wanted them without `.RWR`.
    let name = |s: &str| {
        let s = s.trim();
        let stem = s.len().checked_sub(4).filter(|&i| s.is_char_boundary(i));
        match stem {
            Some(i) if s[i..].eq_ignore_ascii_case(".rwr") => s[..i].to_string(),
            _ => s.to_string(),
        }
    };
    let first_servant = parts.next().map(name).unwrap_or_default();
    if first_servant.is_empty() {
        return TeamTag::Malformed;
    }
    let second = parts.next().map(name).filter(|s| !s.is_empty());
    let second = second.unwrap_or_else(|| first_servant.clone());
    TeamTag::Master(first_servant, second)
}

/// A team's robot files: the master, then its two servants.
pub type TeamFiles = [std::path::PathBuf; 3];

fn robot_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| crate::arena::is_robot_file(p))
        .collect();
    files.sort();
    files
}

fn file_stem(p: &std::path::Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The team led by the robot in `master`, its servants looked up by name
/// (ignoring case) in the same folder. `None` if it isn't a master (or
/// won't load); an error says what is wrong with its team.
pub fn team_of(master: &std::path::Path) -> Option<Result<TeamFiles, String>> {
    let robot = crate::arena::read_robot_file(master).ok()?;
    let name = file_stem(master);
    let (a, b) = match team_tag(&robot.source) {
        TeamTag::NotMaster => return None,
        TeamTag::Malformed => {
            return Some(Err(format!(
                "The master '{name}' has a team tag that isn't correctly written."
            )));
        }
        TeamTag::Master(a, b) => (a, b),
    };
    let files = robot_files(master.parent().unwrap_or(std::path::Path::new(".")));
    let find = |servant: &str| {
        files
            .iter()
            .find(|p| file_stem(p).eq_ignore_ascii_case(servant))
            .cloned()
            .ok_or_else(|| format!("The master '{name}' is missing its servant '{servant}'."))
    };
    Some(find(&a).and_then(|pa| Ok([master.to_path_buf(), pa, find(&b)?])))
}

/// The teams in `dir`: every master robot with its servants' files.
/// Masters whose servants are missing, or whose tags are bad, are
/// described in the second list.
pub fn find_teams(dir: &std::path::Path) -> (Vec<TeamFiles>, Vec<String>) {
    let (mut teams, mut problems) = (Vec::new(), Vec::new());
    for master in robot_files(dir) {
        match team_of(&master) {
            Some(Ok(team)) => teams.push(team),
            Some(Err(problem)) => problems.push(problem),
            None => {}
        }
    }
    (teams, problems)
}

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

    /// Why a team tournament of `teams` teams can't run.
    pub fn check_teams(&self, teams: usize) -> Result<(), &'static str> {
        if self.duels == 0 {
            Err("You need at least 1 round between each pair of teams to run a team tournament.")
        } else if teams < 2 {
            Err("You need to choose at least 2 teams to run a tournament.")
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

    pub fn scoring_caption(&self) -> &'static str {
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
    /// Teams of a master and two servants (see `find_teams`).
    Team,
    AustralianRules,
    Custom,
}

impl Class {
    pub const ALL: [Class; 6] = [
        Class::Mortal,
        Class::Titan,
        Class::LittleLeague,
        Class::Team,
        Class::AustralianRules,
        Class::Custom,
    ];

    /// Hardware points allowed each servant in a team tournament (masters
    /// get the class limit, 12).
    pub const SERVANT_LIMIT: u32 = 9;

    pub fn label(self) -> &'static str {
        match self {
            Class::Mortal => "Mortal",
            Class::Titan => "Titan",
            Class::LittleLeague => "Little League",
            Class::Team => "Team",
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
            Class::Team => Some((Some(12), false)),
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
    /// Two teams of three (master and two servants).
    Teams,
    /// Testing one robot: a duel with an opponent, a group round with five
    /// of them, or (teams) a fight with an opposing team.
    TestDuels,
    TestGroups,
    TestTeams,
}

impl Stage {
    /// Whether its robots fight as two teams of three.
    pub fn teams(self) -> bool {
        matches!(self, Stage::Teams | Stage::TestTeams)
    }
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
    pub(crate) ranks: (usize, usize),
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
            Stage::Teams => format!(
                "Team {} vs Team {} - Duel {round} of {}",
                self.ranks.0, self.ranks.1, self.battles
            ),
            Stage::TestDuels | Stage::TestTeams => format!(
                "Against {} {} of {} - Duel {round} of {}",
                if self.stage == Stage::TestTeams {
                    "Team"
                } else {
                    "Robot"
                },
                self.number + 1,
                self.of,
                self.battles
            ),
            Stage::TestGroups => format!(
                "Group Round {} of {} - Bout {round} of {}",
                self.number + 1,
                self.of,
                self.battles
            ),
        }
    }
}

/// Results laid out for showing: sections of rows under column headings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub title: String,
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// Shown above the table when there is more than one section.
    pub heading: String,
    /// The first column is the name; the rest are numbers.
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// A line under the table, such as the win record.
    pub footer: Option<String>,
    /// The row to pick out (the tested robot).
    pub highlight: Option<usize>,
}

/// What a finished tournament or test gives: a table to show and a file.
pub trait Outcome {
    /// `names` are the entries' names, as `Plan::entry_names` gives them.
    fn report(&self, names: &[String]) -> Report;
    /// `completed` is the date and time, `minutes` how long it took.
    fn file_text(&self, names: &[String], completed: &str, minutes: f64) -> String;
}

/// A schedule of matches that keeps their scores: a tournament or a test.
pub trait Plan {
    type Output: Outcome;
    fn settings(&self) -> &Settings;
    fn total_battles(&self) -> u64;
    fn next_match(&mut self) -> Option<Match>;
    /// The scores of the match `next_match` last gave, robot by robot.
    fn record(&mut self, scores: &[i32]);
    fn results(&self) -> Self::Output;
    /// The names of the entries the results list, from the robots.
    fn entry_names(&self, robots: &[Robot]) -> Vec<String>;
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
    /// A team tournament: each standing is a team (named by its master),
    /// and only `total` counts.
    pub teams: bool,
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
        if self.teams {
            let mut text = String::from("Team\t\t\t\tScore");
            for s in &self.standings {
                let name = names.get(s.entry).map_or("", String::as_str);
                text.push_str(&format!("\n{}\t\t{}", pad_name(name), s.total));
            }
            return text;
        }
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
        let rounds = if self.teams {
            format!("Rounds {}", self.settings.duels)
        } else {
            format!(
                "Duels {} - Groups {}",
                self.settings.duels, self.settings.groups
            )
        };
        format!(
            "{table}\n\n\n********\n\nTournament completed {completed}\nCompleted in {minutes:.1} minutes\n{rounds}\n{}\nRoboWar Version {}\n",
            self.settings.scoring_caption(),
            env!("CARGO_PKG_VERSION"),
        )
    }
}

impl Outcome for Results {
    fn report(&self, names: &[String]) -> Report {
        let name = |s: &Standing| names.get(s.entry).cloned().unwrap_or_default();
        let (columns, rows): (Vec<&str>, Vec<Vec<String>>) = if self.teams {
            (
                vec!["Team", "Score"],
                self.standings
                    .iter()
                    .map(|s| vec![name(s), s.total.to_string()])
                    .collect(),
            )
        } else {
            let mut columns = vec!["Name", "Solo", "Group", "Total"];
            if self.has_circle() {
                columns.extend(["WC Solo", "WC Group", "Final"]);
            }
            let rows = self
                .standings
                .iter()
                .map(|s| {
                    let mut row = vec![
                        name(s),
                        s.solo.to_string(),
                        s.group.to_string(),
                        s.total.to_string(),
                    ];
                    if let Some(c) = s.circle {
                        row.extend([
                            c.solo.to_string(),
                            c.group.to_string(),
                            c.final_score.to_string(),
                        ]);
                    }
                    row
                })
                .collect();
            (columns, rows)
        };
        Report {
            title: if self.teams {
                "Team Results"
            } else {
                "Tournament Results"
            }
            .into(),
            sections: vec![Section {
                heading: String::new(),
                columns: columns.into_iter().map(String::from).collect(),
                rows,
                footer: None,
                highlight: None,
            }],
        }
    }

    fn file_text(&self, names: &[String], completed: &str, minutes: f64) -> String {
        Results::file_text(self, names, completed, minutes)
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
    /// For a team tournament: each team's score (and `n` counts teams).
    team_scores: Option<Vec<i64>>,
}

impl Tournament {
    /// A team tournament between `teams` teams of three: every team fights
    /// every other `settings.duels` times (VB's `InizTeamTournament`).
    /// Team `t` is entries `3t` (the master), `3t + 1` and `3t + 2`.
    pub fn new_teams(teams: usize, settings: Settings) -> Self {
        let mut t = Self::new(0, settings, &mut Rng::new(0));
        t.n = teams;
        let pairs = (teams * teams.saturating_sub(1) / 2) as u32;
        let mut number = 0;
        for a in 0..teams {
            for b in a + 1..teams {
                let robots = (0..3).map(|k| 3 * a + k).chain((0..3).map(|k| 3 * b + k));
                t.queue.push_back(Match {
                    stage: Stage::Teams,
                    robots: robots.collect(),
                    battles: t.settings.duels,
                    number,
                    of: pairs,
                    ranks: (a + 1, b + 1),
                });
                number += 1;
            }
        }
        t.team_scores = Some(vec![0; teams]);
        t
    }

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
            team_scores: None,
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    fn circle_runs(&self) -> bool {
        self.team_scores.is_none()
            && self.settings.winners_circle
            && Settings::circle_possible(self.n)
    }

    /// How many battles the whole tournament fights.
    pub fn total_battles(&self) -> u64 {
        let n = self.n as u64;
        let s = &self.settings;
        if self.team_scores.is_some() {
            return n * n.saturating_sub(1) / 2 * u64::from(s.duels);
        }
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
        if let (Stage::Teams, Some(teams)) = (m.stage, self.team_scores.as_mut()) {
            // VB set each team's score to this pairing's, so only its last
            // counted; here every pairing adds up.
            let (a, b) = (m.ranks.0 - 1, m.ranks.1 - 1);
            let sum = |r: std::ops::Range<usize>| -> i64 {
                scores
                    .get(r)
                    .map_or(0, |s| s.iter().map(|&v| i64::from(v)).sum())
            };
            teams[a] += sum(0..3);
            teams[b] += sum(3..6);
            return;
        }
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
                // A tournament never plans these.
                Stage::Teams | Stage::TestDuels | Stage::TestGroups | Stage::TestTeams => {}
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
        if let Some(teams) = &self.team_scores {
            let mut standings: Vec<Standing> = teams
                .iter()
                .enumerate()
                .map(|(entry, &score)| Standing {
                    entry,
                    solo: score,
                    group: 0,
                    total: score,
                    circle: None,
                })
                .collect();
            standings.sort_by_key(|s| std::cmp::Reverse(s.total));
            return Results {
                settings: self.settings.clone(),
                teams: true,
                standings,
            };
        }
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
            teams: false,
            standings,
        }
    }
}

impl Plan for Tournament {
    type Output = Results;
    fn settings(&self) -> &Settings {
        Tournament::settings(self)
    }
    fn total_battles(&self) -> u64 {
        Tournament::total_battles(self)
    }
    fn next_match(&mut self) -> Option<Match> {
        Tournament::next_match(self)
    }
    fn record(&mut self, scores: &[i32]) {
        Tournament::record(self, scores)
    }
    fn results(&self) -> Results {
        Tournament::results(self)
    }
    fn entry_names(&self, robots: &[Robot]) -> Vec<String> {
        let names = robots.iter().map(|r| r.name.clone());
        if self.team_scores.is_some() {
            names.step_by(3).collect()
        } else {
            names.collect()
        }
    }
}

/// VB's `TFixTabs3`: names padded to 25 characters, or cut to 23 and
/// two spaces.
fn log_name(name: &str) -> String {
    let len = name.chars().count();
    if len < 25 {
        format!("{name}{}", " ".repeat(25 - len))
    } else {
        format!("{}  ", name.chars().take(23).collect::<String>())
    }
}

/// The tournament log (VB's `ProcessLog`): every battle, robot by robot,
/// with who killed it and when, and its kill and survival points.
pub fn log_text(battles: &[Vec<LogLine>]) -> String {
    let mut text =
        String::from("Name\t\t\t\t Killer\t\t\t\tDeath Time\tKill Points\tSurvival Points\n");
    for battle in battles {
        for line in battle {
            let (killer, time) = match &line.death {
                None => ("-\t\t\t\t".to_string(), "-".to_string()),
                Some((chronon, killer)) => (
                    match killer {
                        LogKiller::Robot(name) => log_name(name),
                        LogKiller::Overloaded => "Overloaded\t\t\t".into(),
                        LogKiller::Bugged => "Bugged\t\t\t".into(),
                        LogKiller::NoCredit => "Collision/Suicide\t".into(),
                    },
                    chronon.to_string(),
                ),
            };
            text.push_str(&format!(
                "{}{killer}\t{time}\t\t{}\t\t{}\n",
                log_name(&line.name),
                line.kills,
                line.survival
            ));
        }
        text.push('\n');
    }
    text
}

/// What a `Runner` is doing.
#[derive(Debug, Clone, PartialEq)]
pub enum Status<R = Results> {
    /// Fighting: the battle's caption, and battles finished of the total.
    Running {
        label: String,
        battles_done: u64,
        total: u64,
    },
    Done(R),
}

/// Fights the battles of a tournament (or another plan, such as a test).
pub struct Runner<P: Plan = Tournament> {
    tournament: P,
    robots: Vec<Robot>,
    rng: Rng,
    /// The match being fought, its arena, and its battles started.
    current: Option<(Match, Arena, u32)>,
    battles_done: u64,
    total: u64,
    label: String,
    /// Each finished battle's log lines, when keeping a log.
    log: Option<Vec<Vec<LogLine>>>,
}

impl Runner<Tournament> {
    /// A tournament between `robots`, drawn from `seed`.
    pub fn new(robots: Vec<Robot>, settings: Settings, seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let tournament = Tournament::new(robots.len(), settings, &mut rng);
        Self::with(tournament, robots, rng)
    }

    /// A team tournament: `teams` are each a master and its two servants.
    pub fn new_teams(teams: Vec<[Robot; 3]>, settings: Settings, seed: u32) -> Self {
        let tournament = Tournament::new_teams(teams.len(), settings);
        let robots = teams.into_iter().flatten().collect();
        Self::with(tournament, robots, Rng::new(seed))
    }
}

impl<P: Plan> Runner<P> {
    /// Fights `plan` between `robots`; `rng` seeds each battle.
    pub fn with(tournament: P, robots: Vec<Robot>, rng: Rng) -> Self {
        let total = tournament.total_battles();
        Self {
            tournament,
            robots,
            rng,
            current: None,
            battles_done: 0,
            total,
            label: String::new(),
            log: None,
        }
    }

    /// Keeps a log of every battle (VB's Print Log), for `log`.
    pub fn keep_log(mut self) -> Self {
        self.log = Some(Vec::new());
        self
    }

    /// The battles logged so far, if keeping a log.
    pub fn log(&self) -> Option<&[Vec<LogLine>]> {
        self.log.as_deref()
    }

    pub fn robots(&self) -> &[Robot] {
        &self.robots
    }

    /// The names the results use: each robot's, or in a team tournament
    /// each team's master's.
    pub fn entry_names(&self) -> Vec<String> {
        self.tournament.entry_names(&self.robots)
    }

    /// The arena of the battle being fought, if any.
    pub fn arena(&self) -> Option<&Arena> {
        self.current.as_ref().map(|(_, a, _)| a)
    }

    fn arena_for(&self, m: &Match) -> Arena {
        let s = self.tournament.settings();
        let mut arena = Arena::new();
        for (k, &entry) in m.robots.iter().enumerate() {
            arena.add_robot(&self.robots[entry]);
            if m.stage.teams() {
                // The first team's three on team 1, the other's on team 2.
                arena.robots[k].team = if k < 3 { 1 } else { 2 };
            }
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
    pub fn work(&mut self, budget: Duration) -> Status<P::Output> {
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
                    if let Some(log) = &mut self.log {
                        log.push(std::mem::take(&mut arena.log));
                    }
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
    pub fn run(&mut self) -> P::Output {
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
            Stage::Duels | Stage::Groups | Stage::Teams => 10 - e as i32,
            Stage::TestDuels | Stage::TestGroups | Stage::TestTeams => 0,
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
    fn team_tags_are_read_like_vbs() {
        assert_eq!(
            team_tag("#!!Master\\Left\\Right\\\nmain: jump"),
            TeamTag::Master("Left".into(), "Right".into())
        );
        // No second servant: the first one twice.
        assert_eq!(
            team_tag("#!!Master\\Twin\\\\\n"),
            TeamTag::Master("Twin".into(), "Twin".into())
        );
        assert_eq!(
            team_tag("#!!Master\\A.RWR\\B\n"),
            TeamTag::Master("A".into(), "B".into())
        );
        assert_eq!(team_tag("#!!Master\\\\\n"), TeamTag::Malformed);
        assert_eq!(team_tag("#!Master\\A\\B\\\n"), TeamTag::NotMaster);
        assert_eq!(team_tag("main: jump"), TeamTag::NotMaster);
    }

    /// Robots that idle, or crash at once, with `source` as their code.
    fn bot(name: &str, idle: bool, source: &str) -> Robot {
        use crate::arena::vm::Instruction;
        let mut code = if idle {
            vec![
                Instruction::Sync.to_magic(),
                0,
                Instruction::Jump.to_magic(),
            ]
        } else {
            vec![1, 0, Instruction::Division.to_magic()]
        };
        // Compiled code always ends with END; robot files insist on it.
        code.push(Instruction::End.to_magic());
        Robot {
            name: name.into(),
            code,
            source: source.into(),
            ..Robot::default()
        }
    }

    #[test]
    fn teams_are_found_in_a_folder() {
        let dir = std::env::temp_dir().join(format!("robowar-teams-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let save = |name: &str, source: &str| {
            crate::arena::save_robot_file(
                &dir.join(format!("{name}.RWR")),
                &bot(name, true, source),
            )
            .unwrap();
        };
        save("Alpha", "#!!Master\\alpha one\\Alpha Two\\\n");
        save("Alpha One", "");
        save("Alpha Two", "");
        save("Beta", "#!!Master\\Beta One\\\n");
        save("Beta One", "");
        save("Gamma", "#!!Master\\Nobody\\\n");
        let (teams, problems) = find_teams(&dir);
        let names: Vec<Vec<String>> = teams
            .iter()
            .map(|t| {
                t.iter()
                    .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
                    .collect()
            })
            .collect();
        assert_eq!(
            names,
            vec![
                vec!["Alpha", "Alpha One", "Alpha Two"],
                vec!["Beta", "Beta One", "Beta One"],
            ]
        );
        assert_eq!(
            problems,
            vec!["The master 'Gamma' is missing its servant 'Nobody'."]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_team_fights_every_other_and_scores_add_up() {
        let mut t = Tournament::new_teams(3, settings(2, 6, true));
        let mut matches = Vec::new();
        while let Some(m) = t.next_match() {
            // Each robot scores its team number.
            let scores: Vec<i32> = m.robots.iter().map(|&e| (e / 3) as i32 + 1).collect();
            t.record(&scores);
            matches.push(m);
        }
        let teams: Vec<(usize, usize)> = matches.iter().map(|m| m.ranks).collect();
        assert_eq!(teams, vec![(1, 2), (1, 3), (2, 3)]);
        assert_eq!(matches[0].robots, vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(matches[2].label(1), "Team 2 vs Team 3 - Duel 1 of 2");
        assert!(matches.iter().all(|m| m.battles == 2));
        assert_eq!(t.total_battles(), 6);
        let results = t.results();
        assert!(results.teams && !results.has_circle());
        // Team 3 scored 3 per robot in each of its two pairings.
        let totals: Vec<(usize, i64)> = results
            .standings
            .iter()
            .map(|s| (s.entry, s.total))
            .collect();
        assert_eq!(totals, vec![(2, 18), (1, 12), (0, 6)]);
        let names = vec!["A".to_string(), "B".into(), "C".into()];
        assert!(results.table(&names).starts_with("Team\t\t\t\tScore\nC "));
        assert!(
            results
                .file_text(&names, "now", 1.0)
                .contains("\nRounds 2\nScoring: Standard\n")
        );
        assert!(settings(0, 0, false).check_teams(3).is_err());
        assert!(settings(1, 0, false).check_teams(1).is_err());
        assert!(settings(1, 0, false).check_teams(2).is_ok());
    }

    #[test]
    fn a_team_runner_puts_each_side_on_its_own_team() {
        let team = |name: &str, idle: bool| {
            [
                bot(name, idle, ""),
                bot("s1", idle, ""),
                bot("s2", idle, ""),
            ]
        };
        let mut runner = Runner::new_teams(
            vec![team("Crashers", false), team("Idlers", true)],
            settings(2, 0, false),
            3,
        );
        assert_eq!(runner.entry_names(), vec!["Crashers", "Idlers"]);
        let results = runner.run();
        assert_eq!(results.standings[0].entry, 1);
        assert!(results.standings[0].total > 0);
        assert_eq!(results.standings[1].total, 0);
    }

    #[test]
    fn the_log_lists_every_battle_like_vbs() {
        let mut runner = Runner::new_teams(
            vec![
                [
                    bot("Crasher", false, ""),
                    bot("s1", false, ""),
                    bot("s2", false, ""),
                ],
                [
                    bot("Idler", true, ""),
                    bot("s3", true, ""),
                    bot("s4", true, ""),
                ],
            ],
            settings(2, 0, false),
            3,
        )
        .keep_log();
        runner.run();
        let log = runner.log().unwrap();
        assert_eq!(log.len(), 2);
        assert!(log.iter().all(|battle| battle.len() == 6));
        let crasher = log[0].iter().find(|l| l.name == "Crasher").unwrap();
        assert!(matches!(crasher.death, Some((_, LogKiller::Bugged))));
        let idler = log[0].iter().find(|l| l.name == "Idler").unwrap();
        assert_eq!(idler.death, None);
        assert!(idler.survival > 0);
        let text = log_text(log);
        assert!(
            text.starts_with(
                "Name\t\t\t\t Killer\t\t\t\tDeath Time\tKill Points\tSurvival Points\n"
            )
        );
        assert!(text.contains(&format!(
            "Idler{}-\t\t\t\t\t-\t\t0\t\t{}\n",
            " ".repeat(20),
            idler.survival
        )));
        assert!(text.contains(&format!("Crasher{}Bugged\t\t\t\t", " ".repeat(18))));
        // A blank line after each battle.
        assert_eq!(text.matches("\n\n").count(), 2);
        assert_eq!(log_name(&"x".repeat(30)), format!("{}  ", "x".repeat(23)));
        // Without keep_log, nothing is kept.
        let mut quiet = Runner::new(
            vec![bot("a", true, ""), bot("b", true, "")],
            settings(1, 0, false),
            1,
        );
        quiet.run();
        assert!(quiet.log().is_none());
    }

    #[test]
    fn names_are_padded_or_cut_like_vbs() {
        assert_eq!(pad_name("Bot").len(), 25);
        assert_eq!(pad_name(&"x".repeat(30)), "x".repeat(20));
    }
}
