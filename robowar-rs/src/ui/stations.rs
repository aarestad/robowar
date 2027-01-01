//! Moving between the arena and the robot's stations with F1–F5 (VB's View
//! menu). Leaving a station saves it, as VB did when its form unloaded.

use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gio, glib};
use gtk4 as gtk;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Station {
    Arena,
    DraftingBoard,
    HardwareStore,
    IconFactory,
    RecordingStudio,
}

impl Station {
    pub const ALL: [Station; 5] = [
        Station::Arena,
        Station::DraftingBoard,
        Station::HardwareStore,
        Station::IconFactory,
        Station::RecordingStudio,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Station::Arena => "Arena",
            Station::DraftingBoard => "Drafting Board",
            Station::HardwareStore => "Hardware Store",
            Station::IconFactory => "Icon Factory",
            Station::RecordingStudio => "Recording Studio",
        }
    }

    /// Its action in the `view` group.
    pub fn action_name(self) -> &'static str {
        match self {
            Station::Arena => "arena",
            Station::DraftingBoard => "drafting-board",
            Station::HardwareStore => "hardware-store",
            Station::IconFactory => "icon-factory",
            Station::RecordingStudio => "recording-studio",
        }
    }

    /// F1–F5, as in VB.
    pub fn accel(self) -> &'static str {
        match self {
            Station::Arena => "F1",
            Station::DraftingBoard => "F2",
            Station::HardwareStore => "F3",
            Station::IconFactory => "F4",
            Station::RecordingStudio => "F5",
        }
    }
}

/// Opens a station for the selected robot (the main window does this).
pub type Switch = Rc<dyn Fn(Station)>;

/// The View menu's actions and F-keys on `window`, with the View menu to
/// show. `go` runs when one is chosen; `here`, if any, is the window's own
/// station, which can't be chosen.
pub fn add_view_actions(
    window: &impl IsA<gtk::Widget>,
    here: Option<Station>,
    go: impl Fn(Station) + 'static,
) -> (gio::SimpleActionGroup, gio::Menu) {
    let group = gio::SimpleActionGroup::new();
    let menu = gio::Menu::new();
    let shortcuts = gtk::ShortcutController::new();
    let go = Rc::new(go);
    for station in Station::ALL {
        let action = gio::SimpleAction::new(station.action_name(), None);
        action.set_enabled(Some(station) != here);
        let go = go.clone();
        action.connect_activate(move |_, _| go(station));
        group.add_action(&action);
        let name = format!("view.{}", station.action_name());
        let item = gio::MenuItem::new(Some(station.label()), Some(&name));
        item.set_attribute_value("accel", Some(&station.accel().to_variant()));
        menu.append_item(&item);
        shortcuts.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string(station.accel()),
            Some(gtk::NamedAction::new(&name)),
        ));
    }
    window.insert_action_group("view", Some(&group));
    window.add_controller(shortcuts);
    (group, menu)
}

/// The View keys for a station window: choosing another station runs
/// `leave` (which saves and closes the window), then opens that station.
/// F1 only leaves.
pub fn add_station_keys(
    window: &impl IsA<gtk::Widget>,
    here: Station,
    switch: Switch,
    leave: impl Fn() + 'static,
) -> gio::Menu {
    let (_, menu) = add_view_actions(window, Some(here), move |station| {
        leave();
        if station != Station::Arena {
            let switch = switch.clone();
            // After the window has closed and its save gone through.
            glib::idle_add_local_once(move || switch(station));
        }
    });
    menu
}
