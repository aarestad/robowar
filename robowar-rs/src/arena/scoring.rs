//! End-of-battle scoring, following RoboWar 5's `KillPoints` and
//! `RewardPoints` (`MainWindow.frm`): kill points, with kills taken back
//! depending on when the killer died, plus survival points that depend on
//! the kind of battle.

/// Who a dead robot's death is put down to (VB's `LastHiter` after death:
/// a robot index, or 253, 254 or 255).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Killer {
    /// Killed by this robot, or (as in VB) hit by it after dying.
    Robot(usize),
    /// Went below -200 energy (253).
    Overloaded,
    /// Crashed (254).
    Buggy,
    /// A wall, a collision, a suicide or a teammate: nobody gets the kill
    /// (255).
    NoCredit,
}

/// How one robot's battle went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    pub team: u8,
    /// The chronon it died and who the death is put down to, or `None` if
    /// it is still alive.
    pub death: Option<(i32, Killer)>,
    /// Whether it died of overloading (its status reads "Overloaded").
    pub overloaded: bool,
}

impl Outcome {
    fn alive(&self) -> bool {
        self.death.is_none()
    }
}

/// VB's death time for a robot still alive.
const STILL_ALIVE: i32 = 32767;

/// The kills each robot loses (`KillPoints`).
///
/// Standard scoring takes a kill back from a robot that died more than 20
/// chronons before its victim, or that overloaded before its victim died.
/// Mac 4.5.2 scoring takes a kill back unless the killer outlived its
/// victim by at least 20 chronons; it also counts bug and overload deaths
/// 1 and 2 chronons early.
pub fn kills_taken_back(outcomes: &[Outcome], standard: bool) -> Vec<i32> {
    let time = |o: &Outcome| match o.death {
        None => STILL_ALIVE,
        Some((t, killer)) if !standard => match killer {
            Killer::Overloaded => t - 2,
            Killer::Buggy => t - 1,
            _ => t,
        },
        Some((t, _)) => t,
    };
    let mut lost = vec![0; outcomes.len()];
    for victim in outcomes {
        let Some((_, Killer::Robot(k))) = victim.death else {
            continue;
        };
        let (killer_time, victim_time) = (time(&outcomes[k]), time(victim));
        let killer_overloaded = matches!(outcomes[k].death, Some((_, Killer::Overloaded)));
        let take_back = if !standard {
            killer_time - victim_time < 20
        } else if killer_overloaded {
            killer_time < victim_time
        } else {
            killer_time - victim_time < -20
        };
        if take_back {
            lost[k] += 1;
        }
    }
    lost
}

/// Survival points and teammates left alive, as `RewardPoints` gives them.
pub struct Survival {
    pub points: Vec<i32>,
    /// For team battles, each robot's living teammates (HISTORY 7).
    pub teammates_alive: Option<Vec<i32>>,
}

/// Survival points (`RewardPoints`).
///
/// - Team battles: 1 point for each robot alive. With six robots, robots
///   1–3 and 4–6 are the teams, and a leader (robot 1 or 4) alive while the
///   other leader is dead gets 10. A team with an overloaded robot gets
///   nothing, and, as in VB, an overload in the first team also costs the
///   second team its points. With fewer robots, robots 1–2 and 3–4 are the
///   teams.
/// - Duels and free-for-alls of 3–5 robots: 1 point if alive.
/// - Group rounds (six robots, no teams): 3, 2 and 1 points by death time,
///   with ties sharing a place and pushing the next places down.
pub fn survival(outcomes: &[Outcome]) -> Survival {
    let n = outcomes.len();
    let alive: Vec<bool> = outcomes.iter().map(Outcome::alive).collect();
    let is_alive = |i: usize| alive.get(i).copied().unwrap_or(false);
    let point = |i: usize| i32::from(is_alive(i));
    let mut points = vec![0; n];

    if outcomes.iter().any(|o| o.team != 0) {
        let teammates_alive = (0..n)
            .map(|d| {
                (0..n)
                    .filter(|&c| c != d && outcomes[c].team == outcomes[d].team && alive[c])
                    .count() as i32
            })
            .collect();
        let overloaded = |i: usize| outcomes.get(i).is_some_and(|o| o.overloaded);
        let mut set = |i: usize, v: i32| {
            if let Some(p) = points.get_mut(i) {
                *p = v;
            }
        };
        let (teams, leaders): ([[usize; 3]; 2], bool) = if n == 6 {
            ([[0, 1, 2], [3, 4, 5]], true)
        } else {
            ([[0, 1, usize::MAX], [2, 3, usize::MAX]], false)
        };
        // VB never clears its overload flag between the two teams.
        let mut did_overload = false;
        for (t, team) in teams.iter().enumerate() {
            did_overload |= team.iter().any(|&i| overloaded(i));
            if did_overload {
                continue;
            }
            for &i in team {
                set(i, point(i));
            }
            if leaders {
                let (me, other) = if t == 0 { (0, 3) } else { (3, 0) };
                if is_alive(me) && !is_alive(other) {
                    set(me, 10);
                }
            }
        }
        return Survival {
            points,
            teammates_alive: Some(teammates_alive),
        };
    }

    if n == 6 {
        points = group_round_points(outcomes);
    } else {
        for (i, p) in points.iter_mut().enumerate() {
            *p = point(i);
        }
    }
    Survival {
        points,
        teammates_alive: None,
    }
}

/// VB's 3-2-1 ranking for six-robot group rounds, step by step: the last to
/// die (or the survivors) get 3; each later place's points drop by the
/// number of robots that tied in the places above it, beyond the first.
fn group_round_points(outcomes: &[Outcome]) -> Vec<i32> {
    let mut time: Vec<i32> = outcomes
        .iter()
        .map(|o| o.death.map_or(STILL_ALIVE, |(t, _)| t))
        .collect();
    let mut points = vec![0; time.len()];
    let max = |time: &[i32]| *time.iter().max().unwrap_or(&0);
    let ties = |time: &[i32], m: i32| time.iter().filter(|&&t| t == m).count() as i32 - 1;

    let first = max(&time);
    let mut tie_flag = ties(&time, first);
    for (t, p) in time.iter_mut().zip(&mut points) {
        if *t == first {
            *p = 3;
            *t = -3;
        }
    }
    let second = max(&time);
    if second != -3 {
        tie_flag += ties(&time, second);
        for (t, p) in time.iter_mut().zip(&mut points) {
            if *t == second {
                *p = (2 - tie_flag).max(0);
                *t = -2;
            }
        }
        let third = max(&time);
        tie_flag += ties(&time, third);
        for (t, p) in time.iter().zip(&mut points) {
            if *t == third {
                *p = (1 - tie_flag).max(0);
            }
        }
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alive(team: u8) -> Outcome {
        Outcome {
            team,
            death: None,
            overloaded: false,
        }
    }

    fn dead(team: u8, at: i32, killer: Killer) -> Outcome {
        Outcome {
            team,
            death: Some((at, killer)),
            overloaded: killer == Killer::Overloaded,
        }
    }

    #[test]
    fn standard_scoring_keeps_kills_made_up_to_20_chronons_after_dying() {
        let o = [
            dead(0, 100, Killer::NoCredit),
            dead(0, 120, Killer::Robot(0)),
            dead(0, 121, Killer::Robot(0)),
        ];
        assert_eq!(kills_taken_back(&o, true), vec![1, 0, 0]);
    }

    #[test]
    fn standard_scoring_drops_kills_after_an_overload() {
        let o = [
            dead(0, 100, Killer::Overloaded),
            dead(0, 101, Killer::Robot(0)),
            alive(0),
        ];
        assert_eq!(kills_taken_back(&o, true), vec![1, 0, 0]);
        let o = [
            dead(0, 100, Killer::Overloaded),
            dead(0, 100, Killer::Robot(0)),
        ];
        assert_eq!(kills_taken_back(&o, true), vec![0, 0]);
    }

    #[test]
    fn mac_scoring_needs_the_killer_to_outlive_its_victim_by_20() {
        let o = [
            dead(0, 119, Killer::NoCredit),
            dead(0, 100, Killer::Robot(0)),
        ];
        assert_eq!(kills_taken_back(&o, false), vec![1, 0]);
        let o = [
            dead(0, 120, Killer::NoCredit),
            dead(0, 100, Killer::Robot(0)),
        ];
        assert_eq!(kills_taken_back(&o, false), vec![0, 0]);
        // A bug death counts a chronon early.
        let o = [dead(0, 120, Killer::Buggy), dead(0, 100, Killer::Robot(0))];
        assert_eq!(kills_taken_back(&o, false), vec![1, 0]);
        assert_eq!(
            kills_taken_back(&[alive(0), dead(0, 5, Killer::Robot(0))], false),
            vec![0, 0]
        );
    }

    #[test]
    fn duels_and_free_for_alls_give_a_point_for_surviving() {
        let s = survival(&[alive(0), dead(0, 50, Killer::Robot(0))]);
        assert_eq!(s.points, vec![1, 0]);
        assert!(s.teammates_alive.is_none());
        let s = survival(&[alive(0), alive(0), dead(0, 9, Killer::Buggy), alive(0)]);
        assert_eq!(s.points, vec![1, 1, 0, 1]);
    }

    #[test]
    fn group_rounds_rank_by_death_time() {
        let d = |t| dead(0, t, Killer::NoCredit);
        let s = survival(&[d(10), alive(0), d(300), d(200), d(250), d(20)]);
        assert_eq!(s.points, vec![0, 3, 2, 0, 1, 0]);
        // Two survivors tie for first: second place is worth 1, third 0.
        let s = survival(&[d(10), alive(0), alive(0), d(200), d(250), d(20)]);
        assert_eq!(s.points, vec![0, 3, 3, 0, 1, 0]);
        // Two tie for second: both get 1 and third gets nothing.
        let s = survival(&[d(10), alive(0), d(250), d(200), d(250), d(20)]);
        assert_eq!(s.points, vec![0, 3, 1, 0, 1, 0]);
    }

    #[test]
    fn six_robot_teams_reward_the_surviving_leader() {
        let d = |team| dead(team, 50, Killer::NoCredit);
        let s = survival(&[alive(1), alive(1), d(1), d(2), alive(2), d(2)]);
        assert_eq!(s.points, vec![10, 1, 0, 0, 1, 0]);
        assert_eq!(s.teammates_alive, Some(vec![1, 1, 2, 1, 0, 1]));
        // Both leaders alive: a point each.
        let s = survival(&[alive(1), d(1), d(1), alive(2), d(2), d(2)]);
        assert_eq!(s.points, vec![1, 0, 0, 1, 0, 0]);
    }

    #[test]
    fn an_overload_costs_its_team_and_the_next_one() {
        let s = survival(&[
            alive(1),
            dead(1, 9, Killer::Overloaded),
            alive(1),
            alive(2),
            alive(2),
            alive(2),
        ]);
        assert_eq!(s.points, vec![0; 6]);
        let s = survival(&[alive(1), alive(1), alive(2), dead(2, 9, Killer::Overloaded)]);
        assert_eq!(s.points, vec![1, 1, 0, 0]);
    }
}
