//! The code the Drafting Board's Macros and Beginners menus insert
//! (RoboWar 5's `DraftingBoard.frm`), kept apart from GTK so it can be
//! tested.

use std::path::{Path, PathBuf};

/// The most custom macros the menu shows (F6–F9, F11, F12).
pub const MAX_MACRO_FILES: usize = 6;

/// Insert Aim Loop: every `step` degrees, twelve aims 30° apart at a time.
pub fn aim_loop(step: i32) -> Result<String, String> {
    check_degrees(step)?;
    let mut out = String::new();
    let mut aim = 0;
    while aim < 30 {
        for k in 0..12 {
            out.push_str(&format!("{} aim' store\n", aim + 30 * k));
        }
        aim += step;
    }
    Ok(out)
}

/// Insert Custom Aim Loop: aims from `from` to `to`, `step` apart.
pub fn custom_aim_loop(step: i32, from: i32, to: i32) -> Result<String, String> {
    check_degrees(step)?;
    let mut out = String::new();
    let mut aim = from;
    while aim <= to {
        out.push_str(&format!("{aim} aim' store\n"));
        aim += step;
    }
    Ok(out)
}

/// Insert Look Routine: looks either side, `step` apart, out to `max`.
pub fn look_routine(step: i32, max: i32) -> Result<String, String> {
    check_degrees(step)?;
    let mut out = String::new();
    let mut look = step;
    while look <= max {
        out.push_str(&format!("{look} look' store\n-{look} look' store\n"));
        look += step;
    }
    Ok(out)
}

/// Insert Animated Aim Loop: an aim loop that steps through icons 2–9, one
/// every `chronons_per_icon` chronons for a robot with this `processor`
/// speed. `random_aim` gives the extra aims (0–359) that finish the
/// animation.
pub fn animated_aim_loop(
    step: i32,
    chronons_per_icon: i32,
    processor: i32,
    mut random_aim: impl FnMut() -> i32,
) -> Result<String, String> {
    check_degrees(step)?;
    if !(1..=5).contains(&chronons_per_icon) {
        return Err("The speed must range from 1 to 5".into());
    }
    let every = (processor * chronons_per_icon).max(1);
    let mut out = String::new();
    let mut since_icon = 0;
    let mut icon = 2;
    // Each token is one instruction; after every `every` of them comes an
    // icon change. In the loop the icons wrap round from 9 to 2.
    let mut token = |out: &mut String, text: &str, icon: &mut i32, wrap: bool| {
        out.push_str(text);
        since_icon += 1;
        if since_icon >= every && *icon < 10 {
            out.push_str(&format!("\n icon{icon}\n"));
            since_icon = 0;
            *icon += 1;
            if wrap && *icon >= 10 {
                *icon = 2;
            }
        }
    };
    let mut aim = 0;
    while aim < 180 {
        for a in [aim, aim + 180] {
            token(&mut out, &a.to_string(), &mut icon, true);
            token(&mut out, " aim'", &mut icon, true);
            token(&mut out, " store ", &mut icon, true);
        }
        aim += step;
    }
    while icon < 10 {
        token(&mut out, &random_aim().to_string(), &mut icon, false);
        token(&mut out, " aim'", &mut icon, false);
        token(&mut out, " store ", &mut icon, false);
    }
    Ok(out)
}

/// Set Edge Interrupts Limits to: the wall interrupts, `margin` from each
/// edge.
pub fn edge_limits(margin: i32) -> String {
    format!(
        "{} right' setparam\n{margin} left' setparam\n{} bot' setparam\n{margin} top' setparam\n\n",
        300 - margin,
        300 - margin
    )
}

/// Debugging - Always start at x,y: code that drives the robot to (x, y)
/// at the start of each battle, then carries on.
pub fn always_start_at(x: i32, y: i32) -> String {
    format!(
        "x {x} < dbgori ifg x {x15} < dstp ifg {x15} left' setparam dstp left' setint inton -10 speedx' store dlp rti\n\
         dbgori: x {xm} > dstp ifg {xm} right' setparam dstp right' setint inton 10 speedx' store dlp: dlp jump\n\
         dstp: 0 speedx' store {x} x - movex' store y {y} < dbgwd ifg y {y15} < dbgd ifg {y15} top' setparam dbgd top' setint inton -10 speedy' store dlp rti\n\
         dbgwd: y {ym} > dbgd ifg {ym} bot' setparam dbgd bot' setint inton 10 speedy' store dlp rti\n\
         dbgd: 0 speedy' store {y} y - movey' store -1 left' setint -1 top' setint -1 bot' setint -1 right' setint\n\
         280 bot' setparam 20 top' setparam 280 right' setparam 20 left' setparam 97 chronon' setparam dbrgo chronon' setint dlp rti dbrgo: sync intoff dropall sync -1 chronon' setint sync",
        x15 = x + 15,
        xm = x - 15,
        y15 = y + 15,
        ym = y - 15,
    )
}

/// Debugging - Insert Dead Loop: loops forever (reusing `loop:` if the
/// code has one).
pub fn dead_loop(text: &str) -> &'static str {
    if text.contains("loop:") {
        "loop jump"
    } else {
        "loop: loop jump"
    }
}

/// The macros that insert a fixed piece of code: (action name, menu label,
/// VB's shortcut, code).
pub const SNIPPETS: [(&str, &str, &str, &str); 4] = [
    (
        "print",
        "Debugging - Insert Print Sequence",
        "<Primary>u",
        "1 print drop",
    ),
    (
        "doppler-bullets",
        "Doppler for Bullets",
        "<Primary>b",
        "doppler 5 * aim + aim' store",
    ),
    (
        "doppler-stunners",
        "Doppler for Stunners",
        "<Primary><Shift>s",
        "doppler 3 * aim + aim' store",
    ),
    (
        "reset-look",
        "Reset Look",
        "<Primary>l",
        "aim look + aim' store\n0 look' store",
    ),
];

/// The History submenu: each setting's number, menu label and comment.
pub const HISTORY: [(i32, &str, &str); 11] = [
    (2, "Kills (last battle)", "Kills made in previous battle"),
    (3, "Kills (total)", "Kills made in all battles"),
    (
        4,
        "Survival (last battle)",
        "Survival points in previous battle",
    ),
    (5, "Survival (total)", "Survival points from all battles"),
    (6, "TimeOut", "1 if last battle timed out"),
    (
        7,
        "TeamMates (last battle)",
        "Teammates alive at end of last battle (excluding self)",
    ),
    (
        8,
        "TeamMates (total)",
        "Teammates alive at end of all battle",
    ),
    (9, "Damage", "Damage at end of last battle (0 if dead)"),
    (
        10,
        "Chronons (last battle)",
        "Chronons elapsed at end of last battle",
    ),
    (
        11,
        "Chronons (total)",
        "Chronons elapsed in all previous battles",
    ),
    (1, "Battles", "Number of battles fought"),
];

/// The code for History setting `n` (from [`HISTORY`]).
pub fn history(n: i32) -> String {
    let comment = HISTORY
        .iter()
        .find(|(k, _, _)| *k == n)
        .map_or("", |(_, _, c)| c);
    let mut out = format!("{n} History' setparam\t\t# {comment}\n");
    if n == 1 {
        out.push_str(
            "{Note that this is the default setting and usually doesn't have to be set}\n",
        );
    }
    out
}

fn check_degrees(step: i32) -> Result<(), String> {
    if (1..=359).contains(&step) {
        Ok(())
    } else {
        Err("How many degrees between each check must range from 1 to 359".into())
    }
}

/// The custom macros: up to six `.txt` files in `dir`, in name order, each
/// with its menu label (the file name without `.txt`).
pub fn macro_files(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(String, PathBuf)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter_map(|p| {
            let name = p.file_name()?.to_str()?;
            let stem = name
                .len()
                .checked_sub(4)
                .filter(|&i| name.is_char_boundary(i) && name[i..].eq_ignore_ascii_case(".txt"))
                .map(|i| name[..i].to_string())?;
            Some((stem, p))
        })
        .collect();
    files.sort_by_key(|(name, _)| name.to_lowercase());
    files.truncate(MAX_MACRO_FILES);
    files
}

/// A change to the code: text to insert at byte positions of the old text
/// (in order), and where the cursor goes in the new text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub inserts: Vec<(usize, String)>,
    pub cursor: usize,
}

impl Edit {
    /// The text with the edit made.
    pub fn apply(&self, text: &str) -> String {
        let mut out = text.to_string();
        for (pos, s) in self.inserts.iter().rev() {
            out.insert_str(*pos, s);
        }
        out
    }
}

/// The Beginners menu's items, in menu order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beginner {
    About,
    MainLoop,
    Move,
    Walls,
    RotateTurret,
    RotateFast,
    Range,
    Collision,
}

impl Beginner {
    pub const ALL: [Beginner; 8] = [
        Beginner::About,
        Beginner::MainLoop,
        Beginner::Move,
        Beginner::Walls,
        Beginner::RotateTurret,
        Beginner::RotateFast,
        Beginner::Range,
        Beginner::Collision,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Beginner::About => "About This Menu",
            Beginner::MainLoop => "Insert Main Loop (start with this)",
            Beginner::Move => "Start moving",
            Beginner::Walls => "Turn when too near walls",
            Beginner::RotateTurret => "Rotate Turret",
            Beginner::RotateFast => "Rotate Turret fast",
            Beginner::Range => "Check for opponents to shoot at",
            Beginner::Collision => "Insert Collision Checking and Loop",
        }
    }

    pub fn action_name(self) -> &'static str {
        match self {
            Beginner::About => "beginners-about",
            Beginner::MainLoop => "beginners-main",
            Beginner::Move => "beginners-move",
            Beginner::Walls => "beginners-walls",
            Beginner::RotateTurret => "beginners-rotate",
            Beginner::RotateFast => "beginners-rotate-fast",
            Beginner::Range => "beginners-range",
            Beginner::Collision => "beginners-collision",
        }
    }

    /// The edit this item makes to `text` with the cursor at byte
    /// `cursor`, or why it can't.
    pub fn edit(self, text: &str, cursor: usize) -> Result<Edit, String> {
        const MAIN: &str = "MainLoop:";
        let main = text.find(MAIN);
        match self {
            Beginner::About => {
                let header = "# A B O U T   T H E   B E G I N N E R S   M E N U\n\
                    # In beginners menu you can select different things that\n\
                    # your robot shall do. With help of the commands\n\
                    # in the beginners menu, you can create your own robot very fast.\n\
                    # Then you can go back to the manual and find ways to improve the bot.\n\n";
                Ok(Edit {
                    inserts: vec![(0, header.into())],
                    cursor: cursor + header.len(),
                })
            }
            Beginner::MainLoop => {
                if main.is_some() {
                    return Err("You already have a main loop. If you would like to create a new \
                        loop, type in\n\nMyLoopsName:\n# Put the things you want your loop to do here\n\
                        MyLoopsName jump\n\nat the bottom of the code."
                        .into());
                }
                let head = "\nMainLoop:\n";
                let body =
                    format!("{head}\nmainloop jump\t\t# Jumps back to the \"MainLoop\" label");
                // The cursor goes on the empty line inside the loop.
                Ok(Edit {
                    inserts: vec![(cursor, body)],
                    cursor: cursor + head.len(),
                })
            }
            Beginner::Move => {
                let lines = "3 speedx' store\t\t# Set speed in x direction to 3\n\
                             3 speedy' store\t\t# Set speed in y direction to 3\n";
                Ok(match main {
                    None => Edit {
                        inserts: vec![(0, lines.into())],
                        cursor: cursor + lines.len(),
                    },
                    Some(at) => Edit {
                        inserts: vec![(at, format!("\n{lines}\n"))],
                        cursor: at + 1 + lines.len(),
                    },
                })
            }
            Beginner::RotateTurret => in_main_loop(
                text,
                "aim 9 + aim' store\t\t# Adds 9 degrees to the present aim angle\n",
                &[],
            ),
            Beginner::RotateFast => in_main_loop(
                text,
                "aim 45 + aim' store\t\t# Adds 45 degrees to the present aim angle\n",
                &[],
            ),
            Beginner::Range => in_main_loop(
                text,
                "range 0 > shoot if\t\t# If Range is above zero then go to \"Shoot\"\n",
                &[(
                    "Shoot:",
                    "Shoot:\nenergy fire' store\t\t# Use all energy to shoot\n\
                     Return\t\t\t# Return to where we came from",
                )],
            ),
            Beginner::Walls => in_main_loop(
                text,
                "x 275 > GoLeft if\t\t# If x > 275 then jump to \"GoLeft\"\n\
                 x 25 < GoRight if\t\t# If x < 25 then jump to \"GoRight\"\n\
                 y 275 > GoUp if\t\t# If y > 275 then jump to \"GoUp\"\n\
                 y 25 < GoDown if\t\t# If y < 25 then jump to \"GoDown\"\n",
                &[
                    (
                        "GoLeft:",
                        "GoLeft:\n-4 speedx' store\t\t# Set speed in x direction to -4\n\
                         Return\t\t\t# Return to where we came from",
                    ),
                    (
                        "GoRight:",
                        "GoRight:\n4 speedx' store\t\t# Set speed in x direction to 4\n\
                         Return\t\t\t# Return to where we came from",
                    ),
                    (
                        "GoDown:",
                        "GoDown:\n4 speedy' store\t\t# Set speed in y direction to 4\n\
                         Return\t\t\t# Return to where we came from",
                    ),
                    (
                        "GoUp:",
                        "GoUp:\n-4 speedy' store\t\t# Set speed in y direction to -4\n\
                         Return\t\t\t# Return to where we came from",
                    ),
                ],
            ),
            Beginner::Collision => in_main_loop(
                text,
                "collision kill if\n",
                &[
                    (
                        "Kill:",
                        "Kill:\naim 45 + aim' store\nrange strongshot if\n\
                         collision not goback if\nkill jump",
                    ),
                    ("GoBack:", "GoBack:\ndrop\nreturn"),
                    (
                        "StrongShot:",
                        "StrongShot:\n100 fire' store\n50 fire' store\nreturn",
                    ),
                ],
            ),
        }
    }
}

/// Puts `lines` at the start of the main loop (the line after
/// `MainLoop:`), and adds each routine whose label the code lacks at the
/// end. The cursor goes after `lines`.
fn in_main_loop(text: &str, lines: &str, routines: &[(&str, &str)]) -> Result<Edit, String> {
    let Some(at) = text.find("MainLoop:") else {
        return Err("Insert the main loop first (Beginners ▸ Insert Main Loop).".into());
    };
    // After "MainLoop:" and the line break that follows it.
    let mut pos = at + "MainLoop:".len();
    if let Some(c) = text[pos..].chars().next() {
        pos += c.len_utf8();
    }
    let mut inserts = vec![(pos, lines.to_string())];
    for (label, body) in routines {
        if !text.contains(label) {
            inserts.push((text.len(), format!("\n\n{body}")));
        }
    }
    Ok(Edit {
        inserts,
        cursor: pos + lines.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::compiler;

    #[test]
    fn aim_loop_covers_the_circle() {
        let code = aim_loop(10).unwrap();
        let aims: Vec<i32> = code
            .lines()
            .map(|l| l.split(' ').next().unwrap().parse().unwrap())
            .collect();
        assert_eq!(aims.len(), 36);
        assert_eq!(&aims[..3], &[0, 30, 60]);
        assert_eq!(aims[12], 10);
        let mut sorted = aims.clone();
        sorted.sort();
        assert_eq!(sorted, (0..36).map(|i| i * 10).collect::<Vec<_>>());
        assert!(aim_loop(0).is_err());
        assert!(aim_loop(360).is_err());
    }

    #[test]
    fn look_and_custom_loops() {
        assert_eq!(
            look_routine(3, 6).unwrap(),
            "3 look' store\n-3 look' store\n6 look' store\n-6 look' store\n"
        );
        assert_eq!(
            custom_aim_loop(40, -10, 80).unwrap(),
            "-10 aim' store\n30 aim' store\n70 aim' store\n"
        );
    }

    #[test]
    fn animated_aim_loop_steps_through_icons_two_to_nine() {
        let code = animated_aim_loop(30, 1, 5, || 7).unwrap();
        let icons: Vec<&str> = code
            .split_whitespace()
            .filter(|t| t.starts_with("icon"))
            .collect();
        assert_eq!(
            &icons[..8],
            &[
                "icon2", "icon3", "icon4", "icon5", "icon6", "icon7", "icon8", "icon9"
            ]
        );
        assert_eq!(icons.last(), Some(&"icon9"));
        assert!(compiler::compile(&code).is_ok(), "{code}");
        // One icon every instruction never runs past icon 9.
        let fast = animated_aim_loop(90, 1, 1, || 0).unwrap();
        assert!(!fast.contains("icon10"));
        assert!(animated_aim_loop(10, 6, 5, || 0).is_err());
    }

    #[test]
    fn generated_code_compiles() {
        for code in [
            aim_loop(7).unwrap(),
            look_routine(3, 24).unwrap(),
            edge_limits(15),
            always_start_at(100, 200),
            history(4),
            history(1),
        ] {
            assert!(compiler::compile(&code).is_ok(), "{code}");
        }
        assert!(edge_limits(15).starts_with("285 right' setparam\n15 left' setparam"));
        for (_, _, _, code) in SNIPPETS {
            assert!(compiler::compile(code).is_ok(), "{code}");
        }
        assert_eq!(dead_loop("main: loop: 1"), "loop jump");
        assert_eq!(dead_loop("main:"), "loop: loop jump");
    }

    #[test]
    fn beginners_build_a_working_robot() {
        let mut text = String::new();
        let mut cursor = 0;
        for item in Beginner::ALL {
            let edit = item.edit(&text, cursor).unwrap();
            text = edit.apply(&text);
            cursor = edit.cursor;
            assert!(cursor <= text.len());
        }
        let compiled = compiler::compile(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert!(compiled.code.len() > 20);
        // Each routine is added once.
        assert_eq!(text.matches("Shoot:").count(), 1);
        assert_eq!(text.matches("GoBack:").count(), 1);
        // The last item's lines come right after "MainLoop:".
        let main = text.find("MainLoop:\n").unwrap();
        assert!(text[main + 10..].starts_with("collision kill if\n"));
        assert_eq!(
            &text[cursor - "collision kill if\n".len()..cursor],
            "collision kill if\n"
        );
    }

    #[test]
    fn beginners_need_a_main_loop_and_only_one() {
        assert!(Beginner::Range.edit("1 2 +", 0).is_err());
        assert!(Beginner::MainLoop.edit("MainLoop:\n", 0).is_err());
        let edit = Beginner::Move.edit("a\nMainLoop:\nx", 2).unwrap();
        assert!(
            edit.apply("a\nMainLoop:\nx")
                .starts_with("a\n\n3 speedx' store")
        );
        let edit = Beginner::Move.edit("abc", 1).unwrap();
        assert_eq!(edit.cursor, 1 + edit.inserts[0].1.len());
    }

    #[test]
    fn macro_files_are_the_first_six_txt_files_by_name() {
        let dir = std::env::temp_dir().join(format!("robowar-macros-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in [
            "b.txt", "A.TXT", "c.rtf", "d.txt", "e.txt", "f.txt", "g.txt", "h.txt",
        ] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        let names: Vec<String> = macro_files(&dir).into_iter().map(|(n, _)| n).collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(names, ["A", "b", "d", "e", "f", "g"]);
        let bundled =
            macro_files(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/macros"));
        assert_eq!(
            bundled.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
            ["About custom Macros", "Dash", "Dodge"]
        );
    }
}
