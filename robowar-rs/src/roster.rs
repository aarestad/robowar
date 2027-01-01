//! The robots in the main window's roster and the file operations of
//! RoboWar 5's File menu (`MainWindow.frm`: `NewRobot_Click`,
//! `LoadRobot_Click`, `Duplicate_Click`, `SaveAs_Click`, `Close_Click`,
//! `RenameRobot_Click`, `DelateRobot_Click`), kept free of GTK so they can
//! be tested.

use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

use crate::arena::robot::{Robot, RobotHardware, SLOTS, read_robot_file, save_robot_file};

/// RoboWar 5 battles hold up to six robots.
pub const MAX_ROBOTS: usize = 6;

/// Characters RoboWar 5 refuses in a new robot name (`RenameRobot_Click`).
const FORBIDDEN_NAME_CHARS: &[char] = &['?', '/', '\\', ':', '*', '"'];

/// A robot in the roster and the file it came from. A robot added from the
/// bundled samples has no path: it lives only in memory until saved with
/// Save As, so compiling it never changes the bundled files.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub robot: Robot,
    pub path: Option<PathBuf>,
}

impl Entry {
    pub fn unsaved(robot: Robot) -> Self {
        Self { robot, path: None }
    }

    /// Loads a robot file; the robot is named after the file.
    pub fn load(path: &Path) -> std::io::Result<Self> {
        Ok(Self {
            robot: read_robot_file(path)?,
            path: Some(path.to_path_buf()),
        })
    }
}

/// The robots in the main window, in roster order, plus the selection.
#[derive(Debug, Clone, Default)]
pub struct Roster {
    pub entries: Vec<Entry>,
    pub selected: Option<usize>,
}

impl Roster {
    pub fn is_full(&self) -> bool {
        self.entries.len() >= MAX_ROBOTS
    }

    pub fn robots(&self) -> impl Iterator<Item = &Robot> {
        self.entries.iter().map(|e| &e.robot)
    }

    pub fn selected_entry(&self) -> Option<&Entry> {
        self.entries.get(self.selected?)
    }

    /// Adds a robot at the end and selects it. Returns its index, or `None`
    /// if the roster is full.
    pub fn add(&mut self, entry: Entry) -> Option<usize> {
        if self.is_full() {
            return None;
        }
        self.entries.push(entry);
        let i = self.entries.len() - 1;
        self.selected = Some(i);
        Some(i)
    }

    /// Close: takes robot `i` out of the roster; the robots below move up.
    pub fn close(&mut self, i: usize) -> Option<Entry> {
        if i >= self.entries.len() {
            return None;
        }
        let entry = self.entries.remove(i);
        self.selected = match self.selected {
            Some(s) if s == i => None,
            Some(s) if s > i => Some(s - 1),
            s => s,
        };
        Some(entry)
    }

    /// Duplicate: another copy of the selected robot, sharing its file.
    pub fn duplicate_selected(&mut self) -> Option<usize> {
        let entry = self.selected_entry()?.clone();
        self.add(entry)
    }

    /// Gives robot `i` new hardware from the Hardware Store and saves it to
    /// its file. Every other copy of the same file gets the same hardware
    /// (VB's `SkrivHardware` and `RefreshHW`). Returns whether the robot was
    /// written to a file.
    pub fn store_hardware(&mut self, i: usize, hardware: RobotHardware) -> std::io::Result<bool> {
        let Some(entry) = self.entries.get_mut(i) else {
            return Ok(false);
        };
        entry.robot.hardware = hardware.clone();
        let Some(path) = entry.path.clone() else {
            return Ok(false);
        };
        for other in &mut self.entries {
            if other.path.as_deref() == Some(path.as_path()) {
                other.robot.hardware = hardware.clone();
            }
        }
        save_robot_file(&path, &self.entries[i].robot)?;
        Ok(true)
    }

    /// The Icon Factory's changes: the icons, and the hardware that holds
    /// the automatic-icon flags and turret shape. Saved to the robot's file,
    /// and every copy of the same file picks them up (VB's `SkrivIcon`).
    /// Returns whether the robot was written to a file.
    pub fn store_icons(
        &mut self,
        i: usize,
        icons: [Option<Vec<u8>>; SLOTS],
        hardware: RobotHardware,
    ) -> std::io::Result<bool> {
        let Some(entry) = self.entries.get_mut(i) else {
            return Ok(false);
        };
        entry.robot.icons = icons.clone();
        entry.robot.hardware = hardware.clone();
        let Some(path) = entry.path.clone() else {
            return Ok(false);
        };
        for other in &mut self.entries {
            if other.path.as_deref() == Some(path.as_path()) {
                other.robot.icons = icons.clone();
                other.robot.hardware = hardware.clone();
            }
        }
        save_robot_file(&path, &self.entries[i].robot)?;
        Ok(true)
    }

    /// New sounds from the Recording Studio for the robot in slot `i`,
    /// saved to its file and shared with every other copy of it. Returns
    /// whether it was saved (an unsaved robot just keeps them).
    pub fn store_sounds(
        &mut self,
        i: usize,
        sounds: [Option<Vec<u8>>; SLOTS],
    ) -> std::io::Result<bool> {
        let Some(entry) = self.entries.get_mut(i) else {
            return Ok(false);
        };
        entry.robot.sounds = sounds.clone();
        let Some(path) = entry.path.clone() else {
            return Ok(false);
        };
        for other in &mut self.entries {
            if other.path.as_deref() == Some(path.as_path()) {
                other.robot.sounds = sounds.clone();
            }
        }
        save_robot_file(&path, &self.entries[i].robot)?;
        Ok(true)
    }

    /// Puts a freshly compiled robot in slot `i` and saves it to its file,
    /// as RoboWar 5's Drafting Board does. Every other copy of the same
    /// file picks up the new code and source, as `RefreshCode` does.
    /// Returns whether the robot was written to a file.
    pub fn store_compiled(&mut self, i: usize, robot: Robot) -> std::io::Result<bool> {
        let Some(entry) = self.entries.get_mut(i) else {
            return Ok(false);
        };
        entry.robot = robot;
        let Some(path) = entry.path.clone() else {
            return Ok(false);
        };
        let saved = entry.robot.clone();
        for other in &mut self.entries {
            if other.path.as_deref() == Some(path.as_path()) {
                other.robot.code = saved.code.clone();
                other.robot.source = saved.source.clone();
            }
        }
        save_robot_file(&path, &saved)?;
        Ok(true)
    }

    /// Save Robot As: writes the selected robot to `target` and adds that
    /// copy to the roster (VB copies the file, then duplicates the robot
    /// and points the copy at the new file). The copy is named after the
    /// file. Returns its index.
    pub fn save_selected_as(&mut self, target: &Path) -> std::io::Result<usize> {
        let entry = self.selected_entry().ok_or_else(no_robot)?;
        if self.is_full() {
            return Err(Error::other("The roster is full"));
        }
        let mut robot = entry.robot.clone();
        robot.name = name_from_path(target);
        save_robot_file(target, &robot)?;
        Ok(self
            .add(Entry {
                robot,
                path: Some(target.to_path_buf()),
            })
            .expect("roster has room"))
    }

    /// Rename Robot: renames the selected robot's file to `new_name.RWR` in
    /// the same folder. The caller asks before replacing an existing file
    /// (see [`rename_target`]). A robot with no file is only renamed in
    /// memory. Every copy of the same file follows the rename.
    pub fn rename_selected(&mut self, new_name: &str) -> std::io::Result<()> {
        let i = self.selected.ok_or_else(no_robot)?;
        let entry = &self.entries[i];
        let new_path = match &entry.path {
            Some(old) => {
                let new = rename_target(old, new_name)?;
                std::fs::rename(old, &new)?;
                Some((old.clone(), new))
            }
            None => {
                check_name(new_name)?;
                None
            }
        };
        match new_path {
            Some((old, new)) => {
                for e in &mut self.entries {
                    if e.path.as_deref() == Some(old.as_path()) {
                        e.path = Some(new.clone());
                        e.robot.name = new_name.to_string();
                    }
                }
            }
            None => self.entries[i].robot.name = new_name.to_string(),
        }
        Ok(())
    }

    /// Delete Robot: deletes the selected robot's file and closes it. The
    /// caller asks for confirmation first.
    pub fn delete_selected(&mut self) -> std::io::Result<Entry> {
        let i = self.selected.ok_or_else(no_robot)?;
        if let Some(path) = &self.entries[i].path {
            std::fs::remove_file(path)?;
        }
        Ok(self.close(i).expect("selected robot exists"))
    }
}

/// New Robot: copies the template robot (RoboWar 5's `Standard.RWR`) to
/// `target` and loads it.
pub fn new_robot(template: &Path, target: &Path) -> std::io::Result<Entry> {
    std::fs::copy(template, target)?;
    Entry::load(target)
}

/// A robot's name: its file name without the extension.
pub fn name_from_path(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown")
        .to_string()
}

/// Gives `path` the `.RWR` extension if it has none (save dialogs return
/// whatever the user typed).
pub fn with_robot_extension(path: PathBuf) -> PathBuf {
    if crate::arena::robot::is_robot_file(&path) {
        path
    } else {
        let mut name = path.into_os_string();
        name.push(".RWR");
        PathBuf::from(name)
    }
}

/// Checks a new robot name the way RoboWar 5 does.
pub fn check_name(name: &str) -> std::io::Result<()> {
    if name.trim().is_empty() {
        return Err(Error::new(ErrorKind::InvalidInput, "The name is empty"));
    }
    if name.contains(FORBIDDEN_NAME_CHARS) {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "The name contains a character that can't be used in file names: ? / \\ : * \"",
        ));
    }
    Ok(())
}

/// Where renaming the robot file at `old` to `new_name` puts it, after
/// checking the name.
pub fn rename_target(old: &Path, new_name: &str) -> std::io::Result<PathBuf> {
    check_name(new_name)?;
    Ok(old.with_file_name(format!("{new_name}.RWR")))
}

fn no_robot() -> Error {
    Error::new(ErrorKind::NotFound, "No robot is selected")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standard() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/robots/Standard.RWR")
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("robowar-roster-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn named(name: &str) -> Entry {
        Entry::unsaved(Robot {
            name: name.into(),
            ..Robot::default()
        })
    }

    #[test]
    fn add_selects_and_stops_at_six() {
        let mut r = Roster::default();
        for i in 0..MAX_ROBOTS {
            assert_eq!(r.add(named("a")), Some(i));
            assert_eq!(r.selected, Some(i));
        }
        assert_eq!(r.add(named("a")), None);
        assert_eq!(r.entries.len(), MAX_ROBOTS);
    }

    #[test]
    fn close_moves_the_selection_with_its_robot() {
        let mut r = Roster::default();
        for n in ["a", "b", "c"] {
            r.add(named(n));
        }
        r.selected = Some(2);
        r.close(0);
        assert_eq!(r.selected, Some(1));
        assert_eq!(r.selected_entry().unwrap().robot.name, "c");
        r.close(1);
        assert_eq!(r.selected, None);
        assert_eq!(r.close(5), None);
    }

    #[test]
    fn new_robot_copies_the_template() {
        let dir = temp_dir("new");
        let target = dir.join("Fresh.RWR");
        let entry = new_robot(&standard(), &target).unwrap();
        assert_eq!(entry.robot.name, "Fresh");
        assert_eq!(entry.path.as_deref(), Some(target.as_path()));
        assert_eq!(
            std::fs::read(&target).unwrap(),
            std::fs::read(standard()).unwrap()
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn compiling_saves_the_file_and_updates_duplicates() {
        let dir = temp_dir("compile");
        let path = dir.join("Bot.RWR");
        let mut r = Roster::default();
        r.add(new_robot(&standard(), &path).unwrap());
        r.duplicate_selected();
        r.add(named("other"));

        let mut robot = r.entries[0].robot.clone();
        robot.code = vec![1, 2, 20110];
        robot.source = "1 2\r\n".into();
        assert!(r.store_compiled(0, robot).unwrap());

        assert_eq!(r.entries[1].robot.code, vec![1, 2, 20110]);
        assert_eq!(r.entries[1].robot.source, "1 2\r\n");
        assert_ne!(r.entries[2].robot.code, vec![1, 2, 20110]);
        assert_eq!(read_robot_file(&path).unwrap().code, vec![1, 2, 20110]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn new_icons_are_saved_and_shared_with_duplicates() {
        let dir = temp_dir("icons");
        let path = dir.join("Bot.RWR");
        let mut r = Roster::default();
        r.add(new_robot(&standard(), &path).unwrap());
        r.duplicate_selected();
        r.add(named("other"));
        let mut icons: [Option<Vec<u8>>; SLOTS] = Default::default();
        icons[0] = Some(vec![0, 0, 1, 0, 7]);
        icons[9] = Some(vec![0, 0, 1, 0, 9, 9]);
        let hw = RobotHardware {
            death_icon: 1,
            turret: 2,
            ..RobotHardware::default()
        };
        assert!(r.store_icons(0, icons.clone(), hw.clone()).unwrap());
        assert_eq!(r.entries[1].robot.icons, icons);
        assert_eq!(r.entries[1].robot.hardware, hw);
        assert_ne!(r.entries[2].robot.icons, icons);
        let saved = read_robot_file(&path).unwrap();
        assert_eq!((saved.icons, saved.hardware), (icons, hw));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn new_sounds_are_saved_and_shared_with_duplicates() {
        let dir = temp_dir("sounds");
        let path = dir.join("Bot.RWR");
        let mut r = Roster::default();
        r.add(new_robot(&standard(), &path).unwrap());
        r.duplicate_selected();
        r.add(named("other"));
        let mut sounds: [Option<Vec<u8>>; SLOTS] = Default::default();
        sounds[0] = Some(b"RIFF death".to_vec());
        sounds[7] = Some(b"RIFF seven".to_vec());
        assert!(r.store_sounds(0, sounds.clone()).unwrap());
        assert_eq!(r.entries[1].robot.sounds, sounds);
        assert_ne!(r.entries[2].robot.sounds, sounds);
        let saved = read_robot_file(&path).unwrap();
        assert_eq!(saved.sounds, sounds);
        // The rest of the robot survives the longer file.
        let template = read_robot_file(&standard()).unwrap();
        assert_eq!(saved.code, template.code);
        assert_eq!(saved.icons, template.icons);
        assert!(!r.store_sounds(2, sounds).unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn new_hardware_is_saved_and_shared_with_duplicates() {
        let dir = temp_dir("hardware");
        let path = dir.join("Bot.RWR");
        let mut r = Roster::default();
        r.add(new_robot(&standard(), &path).unwrap());
        r.duplicate_selected();
        r.add(named("other"));
        let hw = RobotHardware {
            energy: 150,
            lasers: 1,
            ..RobotHardware::default()
        };
        assert!(r.store_hardware(0, hw.clone()).unwrap());
        assert_eq!(r.entries[1].robot.hardware, hw);
        assert_ne!(r.entries[2].robot.hardware, hw);
        let saved = read_robot_file(&path).unwrap();
        assert_eq!(saved.hardware, hw);
        assert_eq!(saved.code, r.entries[0].robot.code);

        // A robot with no file only changes in memory.
        assert!(!r.store_hardware(2, hw.clone()).unwrap());
        assert_eq!(r.entries[2].robot.hardware, hw);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn compiling_an_unsaved_robot_writes_nothing() {
        let mut r = Roster::default();
        r.add(named("a"));
        let robot = Robot {
            code: vec![5, 20110],
            ..Robot::default()
        };
        assert!(!r.store_compiled(0, robot).unwrap());
        assert_eq!(r.entries[0].robot.code, vec![5, 20110]);
    }

    #[test]
    fn save_as_adds_a_copy_named_after_the_file() {
        let dir = temp_dir("saveas");
        let mut r = Roster::default();
        r.add(Entry::unsaved(read_robot_file(&standard()).unwrap()));
        let target = dir.join("Copy.RWR");
        let i = r.save_selected_as(&target).unwrap();
        assert_eq!(i, 1);
        assert_eq!(r.entries[1].robot.name, "Copy");
        assert_eq!(r.entries[1].path.as_deref(), Some(target.as_path()));
        assert_eq!(
            read_robot_file(&target).unwrap().code,
            r.entries[0].robot.code
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rename_moves_the_file_for_every_copy() {
        let dir = temp_dir("rename");
        let old = dir.join("Old.RWR");
        let mut r = Roster::default();
        r.add(new_robot(&standard(), &old).unwrap());
        r.duplicate_selected();
        r.rename_selected("New").unwrap();
        let new = dir.join("New.RWR");
        assert!(!old.exists() && new.exists());
        for e in &r.entries {
            assert_eq!(e.robot.name, "New");
            assert_eq!(e.path.as_deref(), Some(new.as_path()));
        }
        assert!(r.rename_selected("bad/name").is_err());
        assert!(r.rename_selected("").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rename_unsaved_robot_only_changes_its_name() {
        let mut r = Roster::default();
        r.add(named("a"));
        r.rename_selected("b").unwrap();
        assert_eq!(r.entries[0].robot.name, "b");
    }

    #[test]
    fn delete_removes_the_file_and_closes_the_robot() {
        let dir = temp_dir("delete");
        let path = dir.join("Gone.RWR");
        let mut r = Roster::default();
        r.add(new_robot(&standard(), &path).unwrap());
        r.delete_selected().unwrap();
        assert!(!path.exists());
        assert!(r.entries.is_empty());
        assert_eq!(r.selected, None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_dialog_names_get_the_robot_extension() {
        assert_eq!(
            with_robot_extension("a/Bot".into()),
            PathBuf::from("a/Bot.RWR")
        );
        assert_eq!(
            with_robot_extension("a/Bot.rwr".into()),
            PathBuf::from("a/Bot.rwr")
        );
    }
}
