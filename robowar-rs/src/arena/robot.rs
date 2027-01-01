use std::io::{Error, ErrorKind};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RobotHardware {
    pub energy: i16,
    pub damage: i16,
    pub shield: i16,
    pub processor: u8,
    pub nne: u8,
    pub turret: u8,
    pub bullets: u8,
    pub missiles: u8,
    pub tac_nukes: u8,
    pub hellbores: u8,
    pub mines: u8,
    pub stunners: u8,
    pub drones: u8,
    pub lasers: u8,
    pub probes: u8,
    pub reserved: i32,
    pub shield_icon: u8,
    pub death_icon: u8,
    pub hit_icon: u8,
    pub block_icon: u8,
    pub collision_icon: u8,
}

impl Default for RobotHardware {
    fn default() -> Self {
        // `Standard.RWR`'s hardware.
        Self {
            energy: 100,
            damage: 100,
            shield: 50,
            processor: 15,
            nne: 0,
            turret: 1,
            bullets: 1,
            missiles: 0,
            tac_nukes: 0,
            hellbores: 0,
            mines: 0,
            stunners: 0,
            drones: 0,
            lasers: 0,
            probes: 0,
            reserved: 0,
            // The automatic-icon flags (0 or 1), as in `Standard.RWR`.
            shield_icon: 1,
            death_icon: 0,
            hit_icon: 0,
            block_icon: 0,
            collision_icon: 0,
        }
    }
}

/// Number of icon and sound slots a robot has.
pub const SLOTS: usize = 10;
/// Most instructions a robot may have, including the final `END`.
pub const MAX_INSTRUCTIONS: usize = 5000;
const END: i16 = 20110;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Robot {
    pub name: String,
    pub hardware: RobotHardware,
    /// Raw `.ico` file contents for icons 0-9.
    pub icons: [Option<Vec<u8>>; SLOTS],
    /// Raw `.wav` file contents for sounds 0-9.
    pub sounds: [Option<Vec<u8>>; SLOTS],
    /// Compiled machine code, ending with `END`.
    pub code: Vec<i16>,
    /// RoboTalk source text exactly as stored, including its line endings
    /// and trailing terminator.
    pub source: String,
    /// Drafting Board cursor position saved with the robot.
    pub cursor_position: i32,
    /// Whether the source is a "C Robot" rather than RoboTalk.
    pub c_robot: bool,
    /// The Drafting Board's "Recompile Lock" setting.
    pub recompile_lock: bool,
}

impl Default for Robot {
    fn default() -> Self {
        Self {
            name: "New Robot".to_string(),
            hardware: RobotHardware::default(),
            icons: Default::default(),
            sounds: Default::default(),
            code: vec![END],
            source: String::new(),
            cursor_position: 0,
            c_robot: false,
            recompile_lock: false,
        }
    }
}

// Layout of a RoboWar 5 `.RWR` file. RoboWar 5 addresses the file with
// 1-based VB `Get`/`Put` positions (`MainWindow.frm`: sndrec = 32,
// iconrec = 72, MCrec = 112, Crec = 116, soundspresent = 120,
// zeroexists = 130, recsoundstartzero = 142; `DraftingBoard.frm`:
// CPosrec = 28, RLock = 140, CRobotRec = 141). The offsets below are 0-based, and the
// offsets stored *in* the file are 1-based VB positions too.
const HEADER_LEN: usize = 27;
const CURSOR_POS: usize = 27;
const SOUND_STARTS: usize = 31;
const ICON_STARTS: usize = 71;
const CODE_START: usize = 111;
const SOURCE_START: usize = 115;
const SOUNDS_PRESENT: usize = 119;
const ICONS_PRESENT: usize = 129;
const RECOMPILE_LOCK: usize = 139;
const C_ROBOT: usize = 140;
/// 0-based offset where sound 0 (the first variable-length data) begins.
const DATA_START: usize = 141;

fn invalid(msg: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidData, msg.into())
}

fn i32_at(bytes: &[u8], offset: usize) -> std::io::Result<i32> {
    bytes
        .get(offset..offset + 4)
        .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| invalid(format!("file too short to hold offset {offset}")))
}

/// Converts a 1-based VB file position stored in the file to a 0-based
/// index, checking it lies within the file.
fn vb_position(value: i32, len: usize, what: &str) -> std::io::Result<usize> {
    if value < 1 || value as usize > len + 1 {
        return Err(invalid(format!(
            "{what} position {value} is outside the file"
        )));
    }
    Ok(value as usize - 1)
}

fn slice<'a>(bytes: &'a [u8], start: usize, end: usize, what: &str) -> std::io::Result<&'a [u8]> {
    bytes.get(start..end).ok_or_else(|| {
        invalid(format!(
            "{what} spans bytes {start}..{end} outside the file"
        ))
    })
}

/// Decodes the source text. RoboWar 5 stored it as Windows ANSI; bytes are
/// mapped one-to-one to the first 256 code points so saving is lossless.
fn decode_source(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

fn encode_source(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect()
}

/// Parses the contents of a RoboWar 5 `.RWR` file.
pub fn parse_robot(name: &str, bytes: &[u8]) -> std::io::Result<Robot> {
    let header = slice(bytes, 0, DATA_START, "header")?;
    let hardware = RobotHardware {
        energy: i16::from_le_bytes([header[0], header[1]]),
        damage: i16::from_le_bytes([header[2], header[3]]),
        shield: i16::from_le_bytes([header[4], header[5]]),
        processor: header[6],
        nne: header[7],
        turret: header[8],
        bullets: header[9],
        missiles: header[10],
        tac_nukes: header[11],
        hellbores: header[12],
        mines: header[13],
        stunners: header[14],
        drones: header[15],
        lasers: header[16],
        probes: header[17],
        reserved: i32_at(header, 18)?,
        shield_icon: header[22],
        death_icon: header[23],
        hit_icon: header[24],
        block_icon: header[25],
        collision_icon: header[26],
    };

    let len = bytes.len();
    // Positions are read as stored and checked only when used: VB read an
    // icon or sound only if its "present" flag was set, so the positions of
    // empty slots can hold anything (the tutorial's Nearest Wall has 3408
    // in a 1296-byte file).
    let mut sound_starts = [0i32; SLOTS];
    let mut icon_starts = [0i32; SLOTS];
    for c in 0..SLOTS {
        sound_starts[c] = i32_at(bytes, SOUND_STARTS + 4 * c)?;
        icon_starts[c] = i32_at(bytes, ICON_STARTS + 4 * c)?;
    }
    let code_start_raw = i32_at(bytes, CODE_START)?;
    let code_start = vb_position(code_start_raw, len, "machine code")?;
    let source_start = vb_position(i32_at(bytes, SOURCE_START)?, len, "source")?;

    // Each blob runs to the start of the next one: sounds 0-9, icons 0-9,
    // machine code, then source text (see RoboWar 5's Convert writer).
    let blob =
        |present: u8, start: i32, end: i32, what: &str| -> std::io::Result<Option<Vec<u8>>> {
            if present == 0 {
                return Ok(None);
            }
            let start = vb_position(start, len, what)?;
            let end = vb_position(end, len, what)?;
            Ok(Some(slice(bytes, start, end, what)?.to_vec()))
        };
    let mut sounds: [Option<Vec<u8>>; SLOTS] = Default::default();
    let mut icons: [Option<Vec<u8>>; SLOTS] = Default::default();
    for c in 0..SLOTS {
        let sound_end = if c + 1 < SLOTS {
            sound_starts[c + 1]
        } else {
            icon_starts[0]
        };
        let icon_end = if c + 1 < SLOTS {
            icon_starts[c + 1]
        } else {
            code_start_raw
        };
        sounds[c] = blob(
            header[SOUNDS_PRESENT + c],
            sound_starts[c],
            sound_end,
            "sound",
        )?;
        icons[c] = blob(header[ICONS_PRESENT + c], icon_starts[c], icon_end, "icon")?;
    }

    // Read instructions up to and including END, as RoboWar 5 does.
    let code_bytes = slice(
        bytes,
        code_start,
        source_start.max(code_start),
        "machine code",
    )?;
    let mut code = Vec::new();
    for pair in code_bytes.chunks_exact(2).take(MAX_INSTRUCTIONS) {
        let instr = i16::from_le_bytes([pair[0], pair[1]]);
        code.push(instr);
        if instr == END {
            break;
        }
    }
    if code.last() != Some(&END) {
        return Err(invalid("machine code does not end with END"));
    }

    let source = decode_source(&bytes[source_start..]);

    Ok(Robot {
        name: name.to_string(),
        hardware,
        icons,
        sounds,
        code,
        source,
        cursor_position: i32_at(bytes, CURSOR_POS)?,
        c_robot: header[C_ROBOT] != 0,
        recompile_lock: header[RECOMPILE_LOCK] != 0,
    })
}

/// Serializes a robot in the RoboWar 5 `.RWR` layout.
pub fn robot_to_bytes(robot: &Robot) -> Vec<u8> {
    let hw = &robot.hardware;
    let mut out = vec![0u8; DATA_START];
    out[0..2].copy_from_slice(&hw.energy.to_le_bytes());
    out[2..4].copy_from_slice(&hw.damage.to_le_bytes());
    out[4..6].copy_from_slice(&hw.shield.to_le_bytes());
    out[6..18].copy_from_slice(&[
        hw.processor,
        hw.nne,
        hw.turret,
        hw.bullets,
        hw.missiles,
        hw.tac_nukes,
        hw.hellbores,
        hw.mines,
        hw.stunners,
        hw.drones,
        hw.lasers,
        hw.probes,
    ]);
    out[18..22].copy_from_slice(&hw.reserved.to_le_bytes());
    out[22..HEADER_LEN].copy_from_slice(&[
        hw.shield_icon,
        hw.death_icon,
        hw.hit_icon,
        hw.block_icon,
        hw.collision_icon,
    ]);
    out[CURSOR_POS..CURSOR_POS + 4].copy_from_slice(&robot.cursor_position.to_le_bytes());
    out[C_ROBOT] = robot.c_robot as u8;
    out[RECOMPILE_LOCK] = robot.recompile_lock as u8;

    // Offsets are stored as 1-based VB positions.
    let put_position = |out: &mut Vec<u8>, at: usize, index: usize| {
        out[at..at + 4].copy_from_slice(&((index + 1) as i32).to_le_bytes());
    };
    for (c, sound) in robot.sounds.iter().enumerate() {
        let start = out.len();
        put_position(&mut out, SOUND_STARTS + 4 * c, start);
        if let Some(data) = sound {
            out[SOUNDS_PRESENT + c] = 1;
            out.extend_from_slice(data);
        }
    }
    for (c, icon) in robot.icons.iter().enumerate() {
        let start = out.len();
        put_position(&mut out, ICON_STARTS + 4 * c, start);
        if let Some(data) = icon {
            out[ICONS_PRESENT + c] = 1;
            out.extend_from_slice(data);
        }
    }

    let code_start = out.len();
    put_position(&mut out, CODE_START, code_start);
    for instr in &robot.code {
        out.extend_from_slice(&instr.to_le_bytes());
    }

    let source_start = out.len();
    put_position(&mut out, SOURCE_START, source_start);
    out.extend_from_slice(&encode_source(&robot.source));
    // RoboWar 5 reads one byte less than the rest of the file, so the text
    // must end with a line terminator (its writers always add one).
    if !robot.source.ends_with(['\r', '\n']) {
        out.extend_from_slice(b"\r\n");
    }
    out
}

/// Reads a RoboWar 5 `.RWR` file. The robot is named after the file.
pub fn read_robot_file(path: &Path) -> std::io::Result<Robot> {
    let bytes = std::fs::read(path)?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown");
    parse_robot(name, &bytes)
}

pub fn save_robot_file(path: &Path, robot: &Robot) -> std::io::Result<()> {
    std::fs::write(path, robot_to_bytes(robot))
}

/// Whether `path` names a robot file. RoboWar 5 robots use `.RWR`, but
/// any capitalisation is accepted.
pub fn is_robot_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("rwr"))
}

/// Loads every robot file in `robots_dir`, sorted by file name. Files that
/// fail to parse are skipped.
pub fn load_sample_robots(robots_dir: &Path) -> Vec<Robot> {
    let mut paths: Vec<_> = std::fs::read_dir(robots_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| is_robot_file(path))
        .collect();
    paths.sort();

    paths
        .iter()
        .filter_map(|path| match read_robot_file(path) {
            Ok(robot) => Some(robot),
            Err(err) => {
                log::warn!("Skipping {}: {err}", path.display());
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn sample(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources/robots")
            .join(name)
    }

    fn temp_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("robowar-robot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    fn sample_robot() -> Robot {
        let mut robot = Robot {
            name: "Tester".to_string(),
            code: vec![20142, 4982, -5, END],
            source: "# test\r\nmain:\r\n  main jump\r\n caf\u{e9}\r\n".to_string(),
            cursor_position: 17,
            c_robot: false,
            recompile_lock: true,
            ..Robot::default()
        };
        robot.hardware.energy = 150;
        robot.hardware.damage = 60;
        robot.hardware.processor = 50;
        robot.hardware.reserved = -7;
        robot.hardware.collision_icon = 1;
        robot.icons[0] = Some(vec![0, 0, 1, 0, 9, 9]);
        robot.icons[9] = Some(vec![0, 0, 1, 0]);
        robot.sounds[3] = Some(b"RIFF1234".to_vec());
        robot
    }

    #[test]
    fn test_default_robot() {
        let robot = Robot::default();
        assert_eq!(robot.name, "New Robot");
        assert_eq!(robot.hardware.energy, 100);
        assert_eq!(robot.code, vec![END]);
    }

    #[test]
    fn save_then_read_round_trips() {
        let robot = sample_robot();
        let path = temp_path("Tester.RWR");
        save_robot_file(&path, &robot).unwrap();
        let loaded = read_robot_file(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(loaded, robot);
    }

    #[test]
    fn writer_uses_vb_one_based_positions() {
        let bytes = robot_to_bytes(&sample_robot());
        // Sound 0 starts at VB position 142 (byte 141).
        assert_eq!(i32_at(&bytes, SOUND_STARTS).unwrap(), 142);
        assert_eq!(bytes[SOUNDS_PRESENT + 3], 1);
        assert_eq!(bytes[ICONS_PRESENT], 1);
        assert_eq!(bytes[ICONS_PRESENT + 1], 0);
        assert_eq!(bytes[RECOMPILE_LOCK], 1);
        let code_pos = i32_at(&bytes, CODE_START).unwrap() as usize;
        assert_eq!(&bytes[code_pos - 1..code_pos + 1], &20142i16.to_le_bytes());
        let source_pos = i32_at(&bytes, SOURCE_START).unwrap() as usize;
        assert_eq!(source_pos - code_pos, 4 * 2);
        assert!(bytes.ends_with(b"caf\xe9\r\n"));
    }

    #[test]
    fn reads_dialectix_sample() {
        let robot = read_robot_file(&sample("Dialectix.RWR")).unwrap();
        assert_eq!(robot.name, "Dialectix");
        let hw = &robot.hardware;
        assert_eq!(
            (hw.energy, hw.damage, hw.shield, hw.processor),
            (150, 60, 0, 50)
        );
        // DEBUG CHRONON' RECALL 4982 40 RADAR' SETPARAM IFG
        assert_eq!(
            &robot.code[..8],
            &[20142, 20346, 20109, 4982, 40, 20343, 20157, 20140]
        );
        assert_eq!(robot.code.len(), 4985);
        assert!(robot.source.starts_with("+-----"));
        assert_eq!(robot.icons.iter().flatten().count(), 10);
        assert_eq!(robot.sounds.iter().flatten().count(), 6);
        for sound in robot.sounds.iter().flatten() {
            assert!(sound.starts_with(b"RIFF"));
        }
        for icon in robot.icons.iter().flatten() {
            assert!(icon.starts_with(&[0, 0, 1, 0]));
        }
    }

    #[test]
    fn reads_empty_standard_robot() {
        let robot = read_robot_file(&sample("Standard.RWR")).unwrap();
        assert_eq!(robot.code, vec![END]);
        assert_eq!(robot.source, "\r\n");
        assert!(robot.icons.iter().all(Option::is_none));
        assert_eq!(robot.hardware.shield, 50);
    }

    #[test]
    fn every_sample_robot_loads_and_round_trips() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/robots");
        let mut count = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let robot =
                read_robot_file(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert_eq!(robot.code.last(), Some(&END), "{}", path.display());
            assert!(robot.code.len() <= MAX_INSTRUCTIONS);
            let original = std::fs::read(&path).unwrap();
            assert!(
                robot_to_bytes(&robot) == original,
                "{} does not round-trip",
                path.display()
            );
            count += 1;
        }
        assert_eq!(count, 13);
    }

    #[test]
    fn writer_terminates_unterminated_source() {
        let mut robot = sample_robot();
        robot.source = "main jump".to_string();
        assert!(robot_to_bytes(&robot).ends_with(b"main jump\r\n"));
        robot.source = "main jump\r".to_string();
        assert!(robot_to_bytes(&robot).ends_with(b"main jump\r"));
    }

    #[test]
    fn robot_file_extension_is_case_insensitive() {
        for name in ["a.RWR", "a.rwr", "a.Rwr", "dir/b.rWr"] {
            assert!(is_robot_file(Path::new(name)), "{name}");
        }
        for name in ["a.txt", "a.rwrx", "rwr", "a.RWR.bak"] {
            assert!(!is_robot_file(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn load_sample_robots_finds_all_bundled_robots() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/robots");
        let robots = load_sample_robots(&dir);
        assert_eq!(robots.len(), 13);
        assert_eq!(robots[0].name, "5 drop 5");
        assert!(robots.iter().any(|r| r.name == "Dialectix"));
    }

    #[test]
    fn load_sample_robots_filters_and_skips_bad_files() {
        let dir = temp_path("mixed");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bytes = robot_to_bytes(&sample_robot());
        std::fs::write(dir.join("Upper.RWR"), &bytes).unwrap();
        std::fs::write(dir.join("lower.rwr"), &bytes).unwrap();
        std::fs::write(dir.join("notes.txt"), &bytes).unwrap();
        std::fs::write(dir.join("Broken.RWR"), b"junk").unwrap();

        let names: Vec<_> = load_sample_robots(&dir)
            .into_iter()
            .map(|r| r.name)
            .collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(names, vec!["Upper", "lower"]);
    }

    #[test]
    fn load_sample_robots_on_missing_dir_is_empty() {
        assert!(load_sample_robots(Path::new("/nonexistent/robowar")).is_empty());
    }

    #[test]
    fn truncated_file_is_an_error() {
        let bytes = robot_to_bytes(&sample_robot());
        assert!(parse_robot("x", &bytes[..100]).is_err());
    }

    #[test]
    fn out_of_range_offset_is_an_error() {
        let mut bytes = robot_to_bytes(&sample_robot());
        bytes[CODE_START..CODE_START + 4].copy_from_slice(&999_999i32.to_le_bytes());
        assert!(parse_robot("x", &bytes).is_err());
    }

    #[test]
    fn code_without_end_is_an_error() {
        let mut robot = sample_robot();
        robot.code = vec![1, 2, 3];
        assert!(parse_robot("x", &robot_to_bytes(&robot)).is_err());
    }

    #[test]
    fn positions_of_empty_slots_are_ignored() {
        // RoboWar 5 only read an icon whose "present" flag was set, so an
        // empty slot's position can be anything (the tutorial's Nearest
        // Wall has one past the end of its file).
        let robot = Robot {
            code: vec![END],
            ..Robot::default()
        };
        let mut bytes = robot_to_bytes(&robot);
        assert_eq!(bytes[ICONS_PRESENT + 1], 0);
        let stray = (bytes.len() as i32 + 2000).to_le_bytes();
        bytes[ICON_STARTS + 4..ICON_STARTS + 8].copy_from_slice(&stray);
        let loaded = parse_robot("Stray", &bytes).unwrap();
        assert!(loaded.icons.iter().all(Option::is_none));
        // A present icon with such a position is still an error.
        bytes[ICONS_PRESENT + 1] = 1;
        assert!(parse_robot("Stray", &bytes).is_err());
    }
}
