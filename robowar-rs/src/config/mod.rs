use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid config file: {0}")]
    Invalid(String),
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Preferences {
    pub sounds: bool,
    pub scoring_system: bool,
    pub chronon_limit: bool,
    /// The Test Robot window's "Ask before overwriting" (non-zero asks).
    #[serde(alias = "tournament_rounds")]
    pub test_value: i32,
    pub tournament_value: i32,
    pub drafting_board_window_state: bool,
    pub main_window_window_state: bool,
    pub move_and_shoot: bool,
    pub reset_cursor_position: bool,
    pub overload_enabled: bool,
    pub first_time_startup: bool,
    pub ultra_warning: u8,
    pub auto_recompile: bool,
    pub debugger_window_x: i32,
    pub print_instruction_numbers: bool,
    pub syntax_coloring: bool,
    pub battle_speed: i32,
    pub change_resolution: bool,
    pub speed_constant: f32,
    pub auto_no_sound: bool,
    /// The Drafting Board's font, as a Pango font description such as
    /// "Monospace 11" (VB kept it in `DraftPrefs.cfg`). `None` is the
    /// default monospace font.
    #[serde(default)]
    pub draft_font: Option<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            sounds: true,
            scoring_system: true,
            chronon_limit: false,
            test_value: 1,
            tournament_value: 0,
            drafting_board_window_state: true,
            main_window_window_state: true,
            move_and_shoot: true,
            reset_cursor_position: true,
            overload_enabled: true,
            first_time_startup: true,
            ultra_warning: 0,
            auto_recompile: true,
            debugger_window_x: 0,
            print_instruction_numbers: false,
            syntax_coloring: true,
            battle_speed: 50,
            change_resolution: false,
            speed_constant: 1.0,
            auto_no_sound: false,
            draft_font: None,
        }
    }
}

pub fn read_bool(file: &mut File, offset: u64) -> Result<bool, ConfigError> {
    let mut buffer = [0u8; 2];
    file.seek(SeekFrom::Start(offset))?;
    match file.read_exact(&mut buffer) {
        Ok(()) => {
            let value = u16::from_le_bytes(buffer);
            Ok(value != 0)
        }
        Err(_) => Ok(false),
    }
}

pub fn read_i32(file: &mut File, offset: u64) -> Result<i32, ConfigError> {
    let mut buffer = [0u8; 4];
    file.seek(SeekFrom::Start(offset))?;
    match file.read_exact(&mut buffer) {
        Ok(()) => Ok(i32::from_le_bytes(buffer)),
        Err(_) => Ok(0),
    }
}

pub fn read_u8(file: &mut File, offset: u64) -> Result<u8, ConfigError> {
    let mut buffer = [0u8; 1];
    file.seek(SeekFrom::Start(offset))?;
    match file.read_exact(&mut buffer) {
        Ok(()) => Ok(buffer[0]),
        Err(_) => Ok(0),
    }
}

pub fn read_f32(file: &mut File, offset: u64) -> Result<f32, ConfigError> {
    let mut buffer = [0u8; 4];
    file.seek(SeekFrom::Start(offset))?;
    match file.read_exact(&mut buffer) {
        Ok(()) => Ok(f32::from_le_bytes(buffer)),
        Err(_) => Ok(1.0),
    }
}

pub fn convert_cfg_to_json(cfg_path: &Path, json_path: &Path) -> Result<Preferences, ConfigError> {
    let mut file = File::open(cfg_path)?;

    let prefs = Preferences {
        sounds: read_bool(&mut file, 1000)?,
        scoring_system: read_bool(&mut file, 2500)?,
        chronon_limit: read_bool(&mut file, 3000)?,
        test_value: read_i32(&mut file, 3250)?,
        tournament_value: read_i32(&mut file, 3500)?,
        drafting_board_window_state: read_bool(&mut file, 4000)?,
        main_window_window_state: read_bool(&mut file, 4500)?,
        move_and_shoot: read_bool(&mut file, 5000)?,
        reset_cursor_position: read_bool(&mut file, 5500)?,
        overload_enabled: read_bool(&mut file, 6000)?,
        first_time_startup: read_bool(&mut file, 7000)?,
        ultra_warning: read_u8(&mut file, 7500)?,
        auto_recompile: read_bool(&mut file, 8000)?,
        debugger_window_x: read_i32(&mut file, 9000)?,
        print_instruction_numbers: read_bool(&mut file, 10000)?,
        syntax_coloring: read_bool(&mut file, 10500)?,
        battle_speed: read_i32(&mut file, 11000)?,
        change_resolution: read_bool(&mut file, 12000)?,
        speed_constant: read_f32(&mut file, 12500)?,
        auto_no_sound: read_bool(&mut file, 13000)?,
        draft_font: None,
    };

    let json =
        serde_json::to_string_pretty(&prefs).map_err(|e| ConfigError::Invalid(e.to_string()))?;

    if let Some(parent) = json_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut out_file = File::create(json_path)?;
    out_file.write_all(json.as_bytes())?;

    Ok(prefs)
}

/// Loads `preferences.json` from `config_dir`, or failing that the bundled
/// `MainPrefs.json` (converted from RoboWar 5's `MainPrefs.cfg`), or the
/// defaults.
#[allow(dead_code)] // The binary compiles this module too, without the UI.
pub fn load_preferences(config_dir: &Path) -> Preferences {
    ["preferences.json", "MainPrefs.json"]
        .iter()
        .find_map(|name| {
            let content = fs::read_to_string(config_dir.join(name)).ok()?;
            serde_json::from_str(&content).ok()
        })
        .unwrap_or_default()
}

#[allow(dead_code)]
pub fn save_preferences(config_dir: &Path, prefs: &Preferences) -> Result<(), ConfigError> {
    let json_path = config_dir.join("preferences.json");

    if let Some(parent) = json_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let json =
        serde_json::to_string_pretty(prefs).map_err(|e| ConfigError::Invalid(e.to_string()))?;
    fs::write(json_path, json)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A fresh, empty directory under the system temp dir for one test.
    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("robowar-config-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_preferences_default() {
        let prefs = Preferences::default();
        assert!(prefs.sounds);
        assert!(prefs.scoring_system);
        assert_eq!(prefs.battle_speed, 50);
    }

    #[test]
    fn read_helpers_decode_little_endian_values() {
        let dir = temp_dir("read-helpers");
        let path = dir.join("values.bin");
        let mut bytes = vec![0u8; 16];
        bytes[0..2].copy_from_slice(&1u16.to_le_bytes());
        bytes[2..6].copy_from_slice(&(-1234i32).to_le_bytes());
        bytes[6] = 7;
        bytes[8..12].copy_from_slice(&2.5f32.to_le_bytes());
        fs::write(&path, &bytes).unwrap();

        let mut file = File::open(&path).unwrap();
        assert!(read_bool(&mut file, 0).unwrap());
        assert!(!read_bool(&mut file, 12).unwrap());
        assert_eq!(read_i32(&mut file, 2).unwrap(), -1234);
        assert_eq!(read_u8(&mut file, 6).unwrap(), 7);
        assert_eq!(read_f32(&mut file, 8).unwrap(), 2.5);
    }

    #[test]
    fn read_helpers_past_end_of_file_return_defaults() {
        let dir = temp_dir("read-past-end");
        let path = dir.join("short.bin");
        fs::write(&path, [1u8]).unwrap();

        let mut file = File::open(&path).unwrap();
        assert!(!read_bool(&mut file, 100).unwrap());
        assert_eq!(read_i32(&mut file, 100).unwrap(), 0);
        assert_eq!(read_u8(&mut file, 100).unwrap(), 0);
        assert_eq!(read_f32(&mut file, 100).unwrap(), 1.0);
    }

    #[test]
    fn preferences_save_and_load_round_trip() {
        let dir = temp_dir("round-trip");
        let prefs = Preferences {
            sounds: false,
            battle_speed: 77,
            debugger_window_x: -5,
            ..Preferences::default()
        };
        save_preferences(&dir, &prefs).unwrap();

        let loaded = load_preferences(&dir);
        assert!(!loaded.sounds);
        assert_eq!(loaded.battle_speed, 77);
        assert_eq!(loaded.debugger_window_x, -5);
    }

    #[test]
    fn load_preferences_falls_back_to_defaults() {
        let dir = temp_dir("fallback");
        assert_eq!(load_preferences(&dir).battle_speed, 50);

        fs::write(dir.join("preferences.json"), "not json").unwrap();
        assert_eq!(load_preferences(&dir).battle_speed, 50);
    }

    #[test]
    fn convert_cfg_to_json_writes_json_file() {
        let dir = temp_dir("convert");
        let cfg = dir.join("MainPrefs.cfg");
        let mut bytes = vec![0u8; 13002];
        bytes[11000..11004].copy_from_slice(&42i32.to_le_bytes());
        fs::write(&cfg, &bytes).unwrap();

        let json_path = dir.join("out").join("prefs.json");
        let prefs = convert_cfg_to_json(&cfg, &json_path).unwrap();
        assert_eq!(prefs.battle_speed, 42);

        let written: Preferences =
            serde_json::from_str(&fs::read_to_string(&json_path).unwrap()).unwrap();
        assert_eq!(written.battle_speed, 42);
    }
}
