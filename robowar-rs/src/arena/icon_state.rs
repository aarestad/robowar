//! Which of its ten icons a robot shows, following RoboWar 5's
//! `RobotIconNumber` bookkeeping (`MainWindow.frm`). Slots: 0 standard,
//! 1 shield, 2 death, 3 collision, 4 block, 5 hit, 6–9 the robot's own.

pub const STANDARD: u8 = 0;
pub const SHIELD: u8 = 1;
pub const DEATH: u8 = 2;
pub const COLLISION: u8 = 3;
pub const BLOCK: u8 = 4;
pub const HIT: u8 = 5;

/// VB keeps 10 for an ICON1 the robot chose, so a dropping shield doesn't
/// switch it back to icon 0.
const CHOSEN_SHIELD: i32 = 10;
/// Added while a collision, block or hit icon shows for one chronon.
const FLASHING: i32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IconState {
    /// VB's icon number: 0–9, `CHOSEN_SHIELD`, plus `FLASHING`.
    number: i32,
    /// The icon slot drawn.
    pub shown: u8,
}

impl IconState {
    /// ICON0–ICON9.
    pub fn set_by_code(&mut self, n: u8) {
        self.number = if n == SHIELD {
            CHOSEN_SHIELD
        } else {
            i32::from(n)
        };
        self.shown = n;
    }

    /// The automatic shield icon, checked each chronon for a robot that
    /// isn't stunned. `shield_was` is the shield before this chronon's
    /// decay: VB switches to icon 0 only if it was already down, and to
    /// icon 1 (if the robot asks for it) while it is up.
    pub fn update_shield(&mut self, shield_was: i32, auto_icon: bool) {
        if shield_was == 0 {
            if self.number == i32::from(SHIELD) {
                self.number = 0;
                self.shown = STANDARD;
            }
        } else if self.number == 0 && auto_icon {
            self.number = i32::from(SHIELD);
            self.shown = SHIELD;
        }
    }

    /// Shows a collision, block or hit icon until the next chronon.
    pub fn flash(&mut self, slot: u8) {
        if self.number < FLASHING {
            self.number += FLASHING;
        }
        self.shown = slot;
    }

    /// Ends a flash: back to the icon the robot had.
    pub fn end_flash(&mut self) {
        if self.number >= FLASHING {
            self.number -= FLASHING;
            self.shown = self.base();
        }
    }

    /// At death: the death icon if the robot asks for one, else the icon it
    /// had (a flash ends).
    pub fn die(&mut self, death_icon: bool) {
        if death_icon {
            self.shown = DEATH;
        } else {
            self.end_flash();
        }
    }

    fn base(&self) -> u8 {
        if self.number == CHOSEN_SHIELD {
            SHIELD
        } else {
            self.number as u8
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shield_icon_follows_the_shield_unless_chosen() {
        let mut s = IconState::default();
        s.update_shield(10, false);
        assert_eq!(s.shown, STANDARD);
        s.update_shield(10, true);
        assert_eq!(s.shown, SHIELD);
        // The shield must already be down when the chronon starts.
        s.update_shield(0, true);
        assert_eq!(s.shown, STANDARD);

        s.set_by_code(1);
        s.update_shield(0, true);
        assert_eq!(s.shown, SHIELD);
        s.set_by_code(6);
        s.update_shield(10, true);
        assert_eq!(s.shown, 6);
    }

    #[test]
    fn flashes_last_one_chronon_and_restore_the_icon() {
        let mut s = IconState::default();
        s.set_by_code(1);
        s.flash(HIT);
        s.flash(BLOCK);
        assert_eq!(s.shown, BLOCK);
        // No shield switching while flashing.
        s.update_shield(0, true);
        s.end_flash();
        assert_eq!(s.shown, SHIELD);
        s.end_flash();
        assert_eq!(s.shown, SHIELD);
    }

    #[test]
    fn death_icon() {
        let mut s = IconState::default();
        s.set_by_code(7);
        s.flash(HIT);
        s.die(false);
        assert_eq!(s.shown, 7);
        s.die(true);
        assert_eq!(s.shown, DEATH);
    }
}
