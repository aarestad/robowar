//! Testing one robot (or team) against chosen opponents: RoboWar 5's Test
//! Robot window (`TestTourney.frm`, run by `InizTestTournament` and
//! `InizTeamTestTournament` in `MainWindow.frm`).
//!
//! The tested robot duels each opponent in turn, then fights group rounds
//! with five opponents drawn at random. In a team test, the tested team
//! (a master and its servants) fights each opposing team.

use std::collections::VecDeque;

use crate::arena::Robot;
use crate::arena::rng::Rng;
use crate::tournament::{Match, Outcome, Plan, Report, Section, Settings, Stage};

/// Robots besides the tested one in each group round.
pub const GROUP_OPPONENTS: usize = 5;
/// Bouts in each group round.
pub const GROUP_BATTLES: u32 = 6;

/// Why a test can't run. `opponents` counts robots, or teams in a team test.
pub fn check(settings: &Settings, opponents: usize, teams: bool) -> Result<(), &'static str> {
    if opponents == 0 {
        Err("Choose at least one opponent to test against.")
    } else if settings.duels == 0 && (teams || settings.groups == 0) {
        Err("You need at least 1 duel (or group round) to run a test.")
    } else if !teams && settings.groups > 0 && opponents < GROUP_OPPONENTS {
        Err(
            "You need to choose at least 5 opponents if you want to test your robot in group rounds.",
        )
    } else {
        Ok(())
    }
}

/// A test's battles and scores. Entry 0 is the tested robot (or team);
/// the opponents are entries 1 to `opponents`.
#[derive(Debug, Clone)]
pub struct Test {
    settings: Settings,
    teams: bool,
    opponents: usize,
    queue: VecDeque<Match>,
    current: Option<Match>,
    /// Per opponent: its duel score and the tested robot's against it.
    duel_theirs: Vec<i64>,
    duel_ours: Vec<i64>,
    /// Per opponent: group score and group rounds fought.
    group_theirs: Vec<i64>,
    group_rounds: Vec<u32>,
    group_ours: i64,
}

impl Test {
    /// A test against `opponents` robots, or teams if `teams`; group
    /// rounds are drawn from `rng`.
    pub fn new(opponents: usize, teams: bool, settings: Settings, rng: &mut Rng) -> Self {
        let size = if teams { 3 } else { 1 };
        // Robot indexes: the tested robot (or team) first, then each
        // opponent's one (or three).
        let members = |entry: usize| (entry * size..entry * size + size).collect::<Vec<_>>();
        let stage = if teams {
            Stage::TestTeams
        } else {
            Stage::TestDuels
        };
        let mut queue = VecDeque::new();
        if settings.duels > 0 {
            for o in 0..opponents {
                let mut robots = members(0);
                robots.extend(members(o + 1));
                queue.push_back(Match {
                    stage,
                    robots,
                    battles: settings.duels,
                    number: o as u32,
                    of: opponents as u32,
                    ranks: (0, o + 1),
                });
            }
        }
        if !teams && opponents >= GROUP_OPPONENTS {
            for g in 0..settings.groups {
                // Five different opponents, drawn as VB's Int(n * Rnd).
                let mut robots = vec![0];
                while robots.len() < 1 + GROUP_OPPONENTS {
                    let pick =
                        1 + ((opponents as f64 * rng.next_f64()) as usize).min(opponents - 1);
                    if !robots.contains(&pick) {
                        robots.push(pick);
                    }
                }
                queue.push_back(Match {
                    stage: Stage::TestGroups,
                    robots,
                    battles: GROUP_BATTLES,
                    number: g,
                    of: settings.groups,
                    ranks: (0, 0),
                });
            }
        }
        Self {
            settings,
            teams,
            opponents,
            queue,
            current: None,
            duel_theirs: vec![0; opponents],
            duel_ours: vec![0; opponents],
            group_theirs: vec![0; opponents],
            group_rounds: vec![0; opponents],
            group_ours: 0,
        }
    }
}

impl Plan for Test {
    type Output = TestResults;

    fn settings(&self) -> &Settings {
        &self.settings
    }

    fn total_battles(&self) -> u64 {
        self.queue
            .iter()
            .chain(&self.current)
            .map(|m| u64::from(m.battles))
            .sum()
    }

    fn next_match(&mut self) -> Option<Match> {
        self.current = self.queue.pop_front();
        self.current.clone()
    }

    fn record(&mut self, scores: &[i32]) {
        let Some(m) = self.current.take() else {
            return;
        };
        let score = |k: usize| scores.get(k).map_or(0, |&s| i64::from(s));
        match m.stage {
            Stage::TestDuels | Stage::TestTeams => {
                let size = if self.teams { 3 } else { 1 };
                let sum = |from: usize| (from..from + size).map(score).sum::<i64>();
                let o = m.ranks.1 - 1;
                self.duel_ours[o] += sum(0);
                self.duel_theirs[o] += sum(size);
            }
            Stage::TestGroups => {
                self.group_ours += score(0);
                for (k, &entry) in m.robots.iter().enumerate().skip(1) {
                    // VB added each group's scores when the next began, so
                    // the last group never counted; here every one does.
                    self.group_theirs[entry - 1] += score(k);
                    self.group_rounds[entry - 1] += 1;
                }
            }
            _ => {}
        }
    }

    fn results(&self) -> TestResults {
        let duels = (self.settings.duels > 0).then(|| {
            (0..self.opponents)
                .map(|o| DuelRow {
                    opponent: o + 1,
                    theirs: self.duel_theirs[o],
                    ours: self.duel_ours[o],
                })
                .collect()
        });
        // VB's win record: the tested robot's score as a share of the
        // most it could get, 2 a battle.
        let win_record = match (&duels, self.teams) {
            (Some(_), false) => {
                let total: i64 = self.duel_ours.iter().sum();
                let most = (self.opponents as f64) * 2.0 * f64::from(self.settings.duels);
                Some((total as f64 / most * 100.0).round_ties_even() as i64)
            }
            _ => None,
        };
        let groups = (!self.teams && self.group_rounds.iter().any(|&n| n > 0)).then(|| {
            // Opponents' scores scaled to the rounds the tested robot
            // fought (it fought them all), rounded as VB's CLng does.
            let mut rows: Vec<GroupRow> = (0..self.opponents)
                .map(|o| GroupRow {
                    entry: o + 1,
                    score: match self.group_rounds[o] {
                        0 => 0,
                        n => (self.group_theirs[o] as f64 * f64::from(self.settings.groups)
                            / f64::from(n))
                        .round_ties_even() as i64,
                    },
                })
                .collect();
            rows.sort_by_key(|r| std::cmp::Reverse(r.score));
            // The tested robot goes above the first opponent it beats.
            let at = rows
                .iter()
                .position(|r| self.group_ours > r.score)
                .unwrap_or(rows.len());
            rows.insert(
                at,
                GroupRow {
                    entry: 0,
                    score: self.group_ours,
                },
            );
            rows
        });
        TestResults {
            settings: self.settings.clone(),
            teams: self.teams,
            duels,
            win_record,
            groups,
        }
    }

    fn entry_names(&self, robots: &[Robot]) -> Vec<String> {
        let names = robots.iter().map(|r| r.name.clone());
        if self.teams {
            names.step_by(3).collect()
        } else {
            names.collect()
        }
    }
}

/// The duels with one opponent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DuelRow {
    pub opponent: usize,
    /// The opponent's score, then the tested robot's.
    pub theirs: i64,
    pub ours: i64,
}

/// One robot's group-round score (entry 0 is the tested robot).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupRow {
    pub entry: usize,
    pub score: i64,
}

/// A finished test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestResults {
    pub settings: Settings,
    pub teams: bool,
    /// Each opponent's duels, in the order they were chosen.
    pub duels: Option<Vec<DuelRow>>,
    /// The percentage VB called the WinRecord (not for teams).
    pub win_record: Option<i64>,
    /// Everyone's group-round scores, best first.
    pub groups: Option<Vec<GroupRow>>,
}

fn pad_name(name: &str) -> String {
    let len = name.chars().count();
    if len < 25 {
        format!("{name}{}", " ".repeat(25 - len))
    } else {
        name.chars().take(20).collect()
    }
}

impl TestResults {
    fn name(names: &[String], entry: usize) -> &str {
        names.get(entry).map_or("", String::as_str)
    }

    /// The duel table as VB saved it: each opponent's score, then the
    /// tested robot's.
    fn duel_text(&self, names: &[String]) -> Option<String> {
        let rows = self.duels.as_ref()?;
        let mut text = format!("\t\t\tOpponent\t{}", Self::name(names, 0));
        for r in rows {
            text.push_str(&format!(
                "\n{}\t{}\t\t{}",
                pad_name(Self::name(names, r.opponent)),
                r.theirs,
                r.ours
            ));
        }
        if let Some(w) = self.win_record {
            text.push_str(&format!("\n\n\n{w}% WinRecord"));
        }
        Some(text)
    }

    fn group_text(&self, names: &[String]) -> Option<String> {
        let rows = self.groups.as_ref()?;
        let lines: Vec<String> = rows
            .iter()
            .map(|r| format!("{}\t{}", pad_name(Self::name(names, r.entry)), r.score))
            .collect();
        Some(lines.join("\n"))
    }
}

impl Outcome for TestResults {
    fn report(&self, names: &[String]) -> Report {
        let tested = Self::name(names, 0).to_string();
        let mut sections = Vec::new();
        if let Some(rows) = &self.duels {
            sections.push(Section {
                heading: if self.teams { "Teams" } else { "Duels" }.into(),
                columns: vec![
                    if self.teams {
                        "Opposing Team"
                    } else {
                        "Opponent"
                    }
                    .into(),
                    "Their Score".into(),
                    format!("{tested}'s Score"),
                ],
                rows: rows
                    .iter()
                    .map(|r| {
                        vec![
                            Self::name(names, r.opponent).to_string(),
                            r.theirs.to_string(),
                            r.ours.to_string(),
                        ]
                    })
                    .collect(),
                footer: self.win_record.map(|w| format!("Win record: {w}%")),
                highlight: None,
            });
        }
        if let Some(rows) = &self.groups {
            sections.push(Section {
                heading: "Group Rounds".into(),
                columns: vec!["Name".into(), "Score".into()],
                rows: rows
                    .iter()
                    .map(|r| vec![Self::name(names, r.entry).to_string(), r.score.to_string()])
                    .collect(),
                footer: None,
                highlight: rows.iter().position(|r| r.entry == 0),
            });
        }
        Report {
            title: format!("Testing Results - {tested}"),
            sections,
        }
    }

    /// VB's test results file: the duels, the group rounds, and when and
    /// how the test ran.
    fn file_text(&self, names: &[String], completed: &str, minutes: f64) -> String {
        let s = &self.settings;
        let mut text = String::new();
        let rounds = if self.teams {
            text.push_str(&self.duel_text(names).unwrap_or_default());
            format!("Rounds {}", s.duels)
        } else {
            text.push_str("\n DUEL\n\n");
            text.push_str(&self.duel_text(names).unwrap_or_default());
            if let Some(g) = self.group_text(names) {
                text.push_str(&format!("\n\n\n GROUP\n\n{g}"));
            }
            format!("Duels {} - Groups {}", s.duels, s.groups)
        };
        format!(
            "{text}\n\n\n********\n\nTest run {completed}\nCompleted in {minutes:.1} minutes\n{rounds}\n{}\nRoboWar Version {}\n",
            s.scoring_caption(),
            env!("CARGO_PKG_VERSION"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::vm::Instruction;
    use crate::tournament::Runner;

    fn settings(duels: u32, groups: u32) -> Settings {
        Settings {
            duels,
            groups,
            winners_circle: false,
            ..Settings::default()
        }
    }

    /// Plays a whole test, each robot scoring `score(robot index)`.
    fn play(
        opponents: usize,
        teams: bool,
        s: Settings,
        score: impl Fn(usize) -> i32,
    ) -> (Vec<Match>, TestResults) {
        let mut t = Test::new(opponents, teams, s, &mut Rng::new(7));
        let mut matches = Vec::new();
        while let Some(m) = t.next_match() {
            let scores: Vec<i32> = m.robots.iter().map(|&r| score(r)).collect();
            t.record(&scores);
            matches.push(m);
        }
        (matches, t.results())
    }

    #[test]
    fn the_tested_robot_duels_each_opponent_then_fights_groups_of_six() {
        let (matches, _) = play(6, false, settings(3, 4), |_| 0);
        let duels: Vec<&Match> = matches
            .iter()
            .filter(|m| m.stage == Stage::TestDuels)
            .collect();
        assert_eq!(duels.len(), 6);
        for (o, m) in duels.iter().enumerate() {
            assert_eq!(m.robots, vec![0, o + 1]);
            assert_eq!(m.battles, 3);
        }
        assert_eq!(duels[1].label(2), "Against Robot 2 of 6 - Duel 2 of 3");
        let groups: Vec<&Match> = matches
            .iter()
            .filter(|m| m.stage == Stage::TestGroups)
            .collect();
        assert_eq!(groups.len(), 4);
        for m in &groups {
            assert_eq!(m.robots[0], 0);
            let mut others = m.robots[1..].to_vec();
            others.sort();
            others.dedup();
            assert_eq!(others.len(), 5);
            assert!(others.iter().all(|&o| (1..=6).contains(&o)));
            assert_eq!(m.battles, 6);
        }
        assert_eq!(groups[3].label(6), "Group Round 4 of 4 - Bout 6 of 6");
        let t = Test::new(6, false, settings(3, 4), &mut Rng::new(7));
        assert_eq!(t.total_battles(), 6 * 3 + 4 * 6);
    }

    #[test]
    fn duel_scores_and_the_win_record_are_vbs() {
        // The tested robot scores 1 a match against each of 4 opponents
        // (who score their number), over 2 duels each: 4 of a possible 16.
        let (_, r) = play(4, false, settings(2, 0), |robot| robot as i32);
        let rows = r.duels.clone().unwrap();
        assert_eq!(
            rows[2],
            DuelRow {
                opponent: 3,
                theirs: 3,
                ours: 0
            }
        );
        assert_eq!(r.win_record, Some(0));
        let (_, r) = play(
            4,
            false,
            settings(2, 0),
            |robot| if robot == 0 { 1 } else { 0 },
        );
        // 4 matches, 1 each: 4 / (4 * 2 * 2) = 25%.
        assert_eq!(r.win_record, Some(25));
        assert!(r.groups.is_none());
        let names: Vec<String> = ["Me", "A", "B", "C", "D"].map(String::from).to_vec();
        let text = r.file_text(&names, "today", 0.5);
        assert!(text.starts_with("\n DUEL\n\n\t\t\tOpponent\tMe\nA "));
        assert!(text.contains("\n\n\n25% WinRecord\n\n\n********\n\nTest run today\n"));
        assert!(text.contains("\nDuels 2 - Groups 0\n"));
    }

    #[test]
    fn group_scores_are_scaled_and_the_tested_robot_placed_among_them() {
        // Everyone scores 1 a group round: the tested robot fights all 3
        // and has 3; each opponent's score scales to 3 too, so the tested
        // robot, tying, goes below them all.
        let (_, r) = play(5, false, settings(0, 3), |_| 1);
        let groups = r.groups.clone().unwrap();
        assert_eq!(groups.len(), 6);
        assert!(groups.iter().all(|g| g.score == 3));
        assert_eq!(groups.last().unwrap().entry, 0);
        assert!(r.duels.is_none() && r.win_record.is_none());
        // The tested robot scoring more goes on top.
        let (_, r) = play(
            5,
            false,
            settings(0, 3),
            |robot| if robot == 0 { 5 } else { 1 },
        );
        assert_eq!(
            r.groups.as_ref().unwrap()[0],
            GroupRow {
                entry: 0,
                score: 15
            }
        );
        let names: Vec<String> = ["Me", "A", "B", "C", "D", "E"].map(String::from).to_vec();
        let report = r.report(&names);
        assert_eq!(report.sections.len(), 1);
        assert_eq!(report.sections[0].highlight, Some(0));
        assert!(
            r.file_text(&names, "now", 1.0)
                .contains("\n\n\n GROUP\n\nMe ")
        );
    }

    #[test]
    fn a_team_test_fights_each_opposing_team() {
        // Robots score their index: the tested team (0, 1, 2) has 3 a
        // match; team 2 (robots 6, 7, 8) has 21.
        let (matches, r) = play(2, true, settings(2, 5), |robot| robot as i32);
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[1].robots, vec![0, 1, 2, 6, 7, 8]);
        assert!(matches.iter().all(|m| m.stage == Stage::TestTeams));
        assert_eq!(matches[1].label(1), "Against Team 2 of 2 - Duel 1 of 2");
        let rows = r.duels.clone().unwrap();
        assert_eq!(
            rows[1],
            DuelRow {
                opponent: 2,
                theirs: 21,
                ours: 3
            }
        );
        assert!(r.groups.is_none() && r.win_record.is_none());
        let names: Vec<String> = ["Us", "Them", "Others"].map(String::from).to_vec();
        let text = r.file_text(&names, "now", 1.0);
        assert!(text.starts_with("\t\t\tOpponent\tUs\nThem "));
        assert!(text.contains("\nRounds 2\n"));
    }

    #[test]
    fn tests_need_opponents_and_rounds() {
        assert!(check(&settings(1, 0), 0, false).is_err());
        assert!(check(&settings(0, 0), 3, false).is_err());
        assert!(check(&settings(0, 2), 3, true).is_err());
        assert!(check(&settings(1, 1), 4, false).is_err());
        assert!(check(&settings(1, 1), 5, false).is_ok());
        assert!(check(&settings(1, 0), 1, false).is_ok());
        assert!(check(&settings(1, 9), 1, true).is_ok());
    }

    fn bot(name: &str, idle: bool) -> Robot {
        let mut code = if idle {
            vec![
                Instruction::Sync.to_magic(),
                0,
                Instruction::Jump.to_magic(),
            ]
        } else {
            vec![1, 0, Instruction::Division.to_magic()]
        };
        code.push(Instruction::End.to_magic());
        Robot {
            name: name.into(),
            code,
            ..Robot::default()
        }
    }

    #[test]
    fn a_test_runs_real_battles() {
        // An idler outlasts robots that crash at once.
        let robots = vec![
            bot("Idler", true),
            bot("Crash 1", false),
            bot("Crash 2", false),
        ];
        let mut rng = Rng::new(5);
        let plan = Test::new(2, false, settings(2, 0), &mut rng);
        let mut runner = Runner::with(plan, robots, rng);
        assert_eq!(runner.entry_names(), vec!["Idler", "Crash 1", "Crash 2"]);
        let r = runner.run();
        let rows = r.duels.unwrap();
        assert!(rows.iter().all(|row| row.ours > 0 && row.theirs == 0));
        // Surviving is 1 of the 2 points a duel can give; a kill is the
        // other, and crashing by itself isn't one.
        assert_eq!(r.win_record, Some(50));
    }
}
