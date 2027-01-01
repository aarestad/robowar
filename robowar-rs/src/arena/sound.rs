//! The sounds a battle makes. The engine only records them; the UI plays
//! them (see `crate::audio`). As in RoboWar 5, a robot's own sounds 0–3
//! replace the stock death, collision, block and hit sounds, and SND0–9
//! play its sounds 0–9 (nothing if it has none in that slot).

/// A robot's sound slots for events (the rest are for SND4–9).
pub const DEATH: u8 = 0;
pub const COLLISION: u8 = 1;
pub const BLOCK: u8 = 2;
pub const HIT: u8 = 3;

/// Names for the Recording Studio's slots.
pub fn slot_name(slot: usize) -> String {
    match slot {
        0 => "Death".into(),
        1 => "Collision".into(),
        2 => "Block".into(),
        3 => "Hit".into(),
        n => format!("Sound {n}"),
    }
}

/// The sounds that come with the game, from `resources/sounds`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stock {
    Bullet,
    Missile,
    Hellbore,
    Mine,
    Laser,
    Drone,
    /// An explosive bullet or a nuke going off.
    Blast,
    /// A shot hitting (or a shield blocking it).
    Hit,
    Death,
    Collision,
    Beep,
}

impl Stock {
    pub const ALL: [Stock; 11] = [
        Stock::Bullet,
        Stock::Missile,
        Stock::Hellbore,
        Stock::Mine,
        Stock::Laser,
        Stock::Drone,
        Stock::Blast,
        Stock::Hit,
        Stock::Death,
        Stock::Collision,
        Stock::Beep,
    ];

    /// The file in `resources/sounds` (VB's `miscdata`).
    pub fn file_name(self) -> &'static str {
        match self {
            Stock::Bullet => "Gun.wav",
            Stock::Missile => "Missile.wav",
            Stock::Hellbore => "Hellbore.wav",
            Stock::Mine => "Mine.wav",
            Stock::Laser => "Laser.wav",
            Stock::Drone => "drone.wav",
            Stock::Blast => "Nukebang.wav",
            Stock::Hit => "shothit.wav",
            Stock::Death => "Death.wav",
            Stock::Collision => "collision.wav",
            Stock::Beep => "Sosumi.wav",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Stock(Stock),
    /// One of a robot's own sounds.
    Robot {
        robot: usize,
        slot: u8,
    },
}

impl Sound {
    /// Robot `robot`'s own sound in `slot` if it has one (`own`), else the
    /// stock sound.
    pub fn event(robot: usize, own: &[bool], slot: u8, stock: Stock) -> Sound {
        if own.get(usize::from(slot)).copied().unwrap_or(false) {
            Sound::Robot { robot, slot }
        } else {
            Sound::Stock(stock)
        }
    }
}

/// The sounds since the UI last took them. Each sound cuts off the one
/// before (VB's `sndPlaySound` with `SND_ASYNC`), so only the latest few
/// matter, and the list never grows past `Sounds::MAX`.
#[derive(Debug, Clone, Default)]
pub struct Sounds(Vec<Sound>);

impl Sounds {
    pub const MAX: usize = 16;

    pub fn push(&mut self, sound: Sound) {
        if self.0.len() == Self::MAX {
            self.0.remove(0);
        }
        self.0.push(sound);
    }

    /// Takes the sounds made so far, oldest first.
    pub fn take(&mut self) -> Vec<Sound> {
        std::mem::take(&mut self.0)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn iter(&self) -> impl Iterator<Item = &Sound> {
        self.0.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_robots_own_sound_replaces_the_stock_one() {
        let own = [
            false, true, false, false, false, false, false, false, false, false,
        ];
        assert_eq!(
            Sound::event(2, &own, COLLISION, Stock::Collision),
            Sound::Robot { robot: 2, slot: 1 }
        );
        assert_eq!(
            Sound::event(2, &own, HIT, Stock::Hit),
            Sound::Stock(Stock::Hit)
        );
    }

    #[test]
    fn only_the_latest_sounds_are_kept() {
        let mut sounds = Sounds::default();
        for _ in 0..Sounds::MAX {
            sounds.push(Sound::Stock(Stock::Hit));
        }
        sounds.push(Sound::Stock(Stock::Beep));
        let taken = sounds.take();
        assert_eq!(taken.len(), Sounds::MAX);
        assert_eq!(taken.last(), Some(&Sound::Stock(Stock::Beep)));
        assert!(sounds.is_empty());
    }

    #[test]
    fn every_stock_sound_is_in_the_resources() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/sounds");
        for s in Stock::ALL {
            let bytes = std::fs::read(dir.join(s.file_name())).unwrap();
            assert!(bytes.starts_with(b"RIFF"), "{}", s.file_name());
        }
    }
}
