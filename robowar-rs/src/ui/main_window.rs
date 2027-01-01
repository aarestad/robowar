//! The main window: the arena, the robot roster and the battle controls
//! (RoboWar 5's `MainWindow.frm`).

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk::{gio, glib};
use gtk4 as gtk;

use crate::arena::engine::{Advance, Arena, Debugging, Pause};
use crate::arena::robot::load_sample_robots;
use crate::arena::sound::Sound;
use crate::config::{Preferences, load_preferences, save_preferences};
use crate::roster::{self, Entry, Roster};
use crate::ui::about::create_about_window;
use crate::ui::arena_view::{self, RobotIcons};
use crate::ui::debugger::{self, DebuggerWindow};
use crate::ui::dialogs;
use crate::ui::drafting_board::create_drafting_board;
use crate::ui::hardware::create_hardware_window;
use crate::ui::history_window::create_history_window;
use crate::ui::icon_factory::create_icon_factory;
use crate::ui::recording_studio::create_recording_studio;
use crate::ui::stations::{self, Station, Switch};
use crate::ui::tournament::create_tournament_window;
use crate::ui::tutorial::create_tutorial_window;

const ARENA_DRAW_SIZE: i32 = 450;

/// The `resources/` folder: next to the executable, or in the source tree
/// when run with `cargo run`.
pub fn get_resources_path() -> PathBuf {
    let mut path = std::env::current_exe().unwrap_or_default();
    path.pop();
    let beside_exe = path.join("resources");
    if beside_exe.is_dir() {
        return beside_exe;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources")
}

pub fn get_sounds_path() -> PathBuf {
    get_resources_path().join("sounds")
}

pub fn get_images_path() -> PathBuf {
    get_resources_path().join("images")
}

pub fn get_icons_path() -> PathBuf {
    get_resources_path().join("icons")
}

pub fn get_configs_path() -> PathBuf {
    get_resources_path().join("configs")
}

pub fn get_macros_path() -> PathBuf {
    get_resources_path().join("macros")
}

/// Where the user's preferences are saved.
fn user_config_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "RoboWar").map(|d| d.config_dir().to_path_buf())
}

/// The user's saved preferences, else the bundled ones.
fn initial_preferences() -> Preferences {
    match user_config_path() {
        Some(dir) if dir.join("preferences.json").is_file() => load_preferences(&dir),
        _ => load_preferences(&get_resources_path()),
    }
}

/// Battle speed (the Speed menu), stored as RoboWar 5's preference values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Speed {
    Slowest,
    Slower,
    Slow,
    Normal,
    Fast,
    NoDisplay,
    Ultra,
}

impl Speed {
    const ALL: [Speed; 7] = [
        Speed::Slowest,
        Speed::Slower,
        Speed::Slow,
        Speed::Normal,
        Speed::Fast,
        Speed::NoDisplay,
        Speed::Ultra,
    ];

    fn label(self) -> &'static str {
        match self {
            Speed::Slowest => "Slowest",
            Speed::Slower => "Slower",
            Speed::Slow => "Slow",
            Speed::Normal => "Normal",
            Speed::Fast => "Fast",
            Speed::NoDisplay => "No Display",
            Speed::Ultra => "Ultra",
        }
    }

    /// VB's `battle_speed` preference: 1–8 (6 is the redrawing Fast).
    fn from_preference(value: i32) -> Self {
        match value {
            1 => Speed::Slowest,
            2 => Speed::Slower,
            3 => Speed::Slow,
            5 | 6 => Speed::Fast,
            7 => Speed::NoDisplay,
            8 => Speed::Ultra,
            _ => Speed::Normal,
        }
    }

    fn to_preference(self) -> i32 {
        match self {
            Speed::Slowest => 1,
            Speed::Slower => 2,
            Speed::Slow => 3,
            Speed::Normal => 4,
            Speed::Fast => 5,
            Speed::NoDisplay => 7,
            Speed::Ultra => 8,
        }
    }

    /// Chronons per second, or `None` for as fast as possible.
    fn chronons_per_second(self) -> Option<u64> {
        match self {
            Speed::Slowest => Some(2),
            Speed::Slower => Some(12),
            Speed::Slow => Some(30),
            Speed::Normal => Some(70),
            _ => None,
        }
    }

    fn draws(self) -> bool {
        !matches!(self, Speed::NoDisplay | Speed::Ultra)
    }
}

/// Everything the window's controls share.
struct Battle {
    arena: Arena,
    /// The robots and the selected one, which Edit Code and the File menu
    /// act on.
    roster: Roster,
    /// Each roster robot's icons, decoded when the roster changes.
    icons: Vec<RobotIcons>,
    prefs: Preferences,
    speed: Speed,
    /// Whether the timer is running the battle (Battle pressed, not Halt).
    playing: bool,
    /// Whether a battle has been fought with this roster, so it can be
    /// repeated.
    fought: bool,
    repeat: bool,
    timer: Option<glib::SourceId>,
    /// The debugger, while it is open.
    debugger: Option<Rc<DebuggerWindow>>,
    /// Why the battle stopped for the debugger, if it did.
    pause: Option<Pause>,
    /// Whether a DEBUG instruction starts the debugger (the inverse of
    /// "Deactivate the DEBUG Instruction", which is on by default and not
    /// saved, as in VB).
    debug_instruction: bool,
    /// Chronons since `rate_since`, for the chronons-per-second readout.
    rate_count: u32,
    rate_since: Instant,
    rate: u32,
}

impl Battle {
    /// Plays the latest sound the battle made, if sounds are on. Like
    /// RoboWar 5, the fast speeds are silent; each sound cuts off the last,
    /// so of a frame's sounds only the latest would be heard anyway.
    fn play_sounds(&mut self) {
        let sounds = self.arena.sounds.take();
        if !self.prefs.sounds || self.speed.chronons_per_second().is_none() {
            return;
        }
        match sounds.last() {
            Some(Sound::Stock(stock)) => crate::audio::play_stock(&get_sounds_path(), *stock),
            Some(&Sound::Robot { robot, slot }) => {
                if let Some(wav) = self
                    .roster
                    .entries
                    .get(robot)
                    .and_then(|e| e.robot.sounds[usize::from(slot)].as_deref())
                {
                    crate::audio::play(wav.into());
                }
            }
            None => {}
        }
    }

    /// A fresh arena for the roster (VB resets the scores when robots change).
    fn rebuild_arena(&mut self) {
        let teams: Vec<u8> = self.arena.robots.iter().map(|r| r.team).collect();
        self.arena = Arena::new();
        self.arena.apply_preferences(&self.prefs);
        self.arena.debug_instruction = self.debug_instruction;
        // The robots may have changed: stop debugging.
        self.pause = None;
        if let Some(d) = self.debugger.take() {
            d.close_quietly();
        }
        for (i, robot) in self.roster.robots().enumerate() {
            self.arena.add_robot(robot);
            self.arena.robots[i].team = teams.get(i).copied().unwrap_or(0);
        }
        let icons_dir = get_icons_path();
        self.icons = self
            .roster
            .robots()
            .enumerate()
            .map(|(i, robot)| RobotIcons::load(robot, i, &icons_dir))
            .collect();
        self.fought = false;
    }

    /// Copies the roster's names into the arena, keeping the scores.
    fn sync_names(&mut self) {
        for (state, robot) in self.arena.robots.iter_mut().zip(self.roster.robots()) {
            state.name = robot.name.clone();
        }
    }

    fn save_preferences(&self) {
        if let Some(dir) = user_config_path()
            && let Err(e) = save_preferences(&dir, &self.prefs)
        {
            log::warn!("Could not save preferences: {e}");
        }
    }

    /// Starts a new battle, or repeats the last one if Repeat Battle is on.
    fn start(&mut self) {
        if self.repeat && self.fought {
            self.arena.repeat();
        } else {
            self.arena.start();
        }
        self.fought = true;
    }

    fn count_chronons(&mut self, n: u32) {
        self.rate_count += n;
        let elapsed = self.rate_since.elapsed();
        if elapsed >= Duration::from_secs(1) {
            self.rate = (f64::from(self.rate_count) / elapsed.as_secs_f64()).round() as u32;
            self.rate_count = 0;
            self.rate_since = Instant::now();
        }
    }
}

/// The widgets that show the battle.
struct View {
    area: gtk::DrawingArea,
    chronon: gtk::Label,
    rate: gtk::Label,
    status: gtk::Label,
    battle_btn: gtk::Button,
    roster_box: gtk::ListBox,
    rows: RefCell<Vec<Row>>,
    add_box: gtk::Box,
    edit_btn: gtk::Button,
    hardware_btn: gtk::Button,
    icons_btn: gtk::Button,
    sounds_btn: gtk::Button,
    history_btn: gtk::Button,
    file: FileActions,
    debug: DebugActions,
    /// The View menu's actions (F1–F5).
    view_actions: gio::SimpleActionGroup,
    window: glib::WeakRef<gtk::ApplicationWindow>,
}

/// The Debug menu's actions.
struct DebugActions {
    robot: gio::SimpleAction,
    before_crash: gio::SimpleAction,
    deactivate: gio::SimpleAction,
}

impl DebugActions {
    fn new(window: &gtk::ApplicationWindow, app: &gtk::Application) -> (Self, gio::Menu) {
        let menu = gio::Menu::new();
        let robot = gio::SimpleAction::new("debug-robot", None);
        let before_crash = gio::SimpleAction::new("debug-before-crash", None);
        let deactivate =
            gio::SimpleAction::new_stateful("deactivate-debug", None, &true.to_variant());
        for a in [&robot, &before_crash, &deactivate] {
            window.add_action(a);
        }
        let main = gio::Menu::new();
        main.append(Some("Debug Selected Robot"), Some("win.debug-robot"));
        main.append(
            Some("Repeat and Debug Before Crash…"),
            Some("win.debug-before-crash"),
        );
        menu.append_section(None, &main);
        let option = gio::Menu::new();
        option.append(
            Some("Deactivate the DEBUG Instruction"),
            Some("win.deactivate-debug"),
        );
        menu.append_section(None, &option);
        // VB's ^B and ^C (^C is Copy here).
        app.set_accels_for_action("win.debug-robot", &["<primary>b"]);
        app.set_accels_for_action("win.debug-before-crash", &["<primary><shift>b"]);
        (
            Self {
                robot,
                before_crash,
                deactivate,
            },
            menu,
        )
    }
}

/// RoboWar 5's File menu, as window actions.
struct FileActions {
    new: gio::SimpleAction,
    load: gio::SimpleAction,
    duplicate: gio::SimpleAction,
    save_as: gio::SimpleAction,
    close: gio::SimpleAction,
    rename: gio::SimpleAction,
    delete: gio::SimpleAction,
}

impl FileActions {
    /// The actions, their File menu labels and their shortcuts (VB's,
    /// except Save As and Rename, whose ^A and ^F mean Select All and Find
    /// in GTK).
    fn new(window: &gtk::ApplicationWindow, app: &gtk::Application) -> (Self, gio::Menu) {
        let menu = gio::Menu::new();
        let make = |name: &str, label: &str, accel: &str| {
            let action = gio::SimpleAction::new(name, None);
            window.add_action(&action);
            menu.append(Some(label), Some(&format!("win.{name}")));
            app.set_accels_for_action(&format!("win.{name}"), &[accel]);
            action
        };
        let actions = Self {
            new: make("new-robot", "New Robot", "<primary>n"),
            load: make("load-robot", "Load Robot…", "<primary>o"),
            duplicate: make("duplicate-robot", "Duplicate", "<primary>d"),
            save_as: make("save-robot-as", "Save Robot As…", "<primary><shift>s"),
            close: make("close-robot", "Close", "<primary>w"),
            rename: make("rename-robot", "Rename Robot…", "F2"),
            delete: make("delete-robot", "Delete Robot…", "<shift>Delete"),
        };
        (actions, menu)
    }
}

struct Row {
    status: gtk::Label,
    score: gtk::Label,
    team: gtk::DropDown,
    remove: gtk::Button,
}

type Shared = (Rc<RefCell<Battle>>, Rc<View>);

pub fn create_main_window(app: &gtk::Application) -> gtk::ApplicationWindow {
    let window = gtk::ApplicationWindow::new(app);
    window.set_title(Some("RoboWar 5 - Arena"));
    window.set_default_size(900, 560);

    let header = gtk::HeaderBar::new();
    header.set_title_widget(Some(&gtk::Label::new(Some("RoboWar 5"))));
    window.set_titlebar(Some(&header));

    let prefs = initial_preferences();
    let battle = Rc::new(RefCell::new(Battle {
        arena: Arena::new(),
        roster: Roster::default(),
        icons: Vec::new(),
        speed: Speed::from_preference(prefs.battle_speed),
        prefs,
        playing: false,
        fought: false,
        repeat: false,
        timer: None,
        debugger: None,
        pause: None,
        debug_instruction: false,
        rate_count: 0,
        rate_since: Instant::now(),
        rate: 0,
    }));
    battle.borrow_mut().rebuild_arena();

    // ---- Toolbar ----
    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    toolbar.set_margin_start(5);
    toolbar.set_margin_end(5);
    toolbar.set_margin_top(5);
    toolbar.set_margin_bottom(5);

    let battle_btn = gtk::Button::with_label("Battle");
    let step_btn = gtk::Button::with_label("Step");
    let end_btn = gtk::Button::with_label("End Battle");
    let repeat_check = gtk::CheckButton::with_label("Repeat Battle");
    let speed_names: Vec<&str> = Speed::ALL.iter().map(|s| s.label()).collect();
    let speed_drop = gtk::DropDown::from_strings(&speed_names);
    let current_speed = battle.borrow().speed;
    speed_drop.set_selected(
        Speed::ALL
            .iter()
            .position(|&s| s == current_speed)
            .unwrap_or(3) as u32,
    );
    let file_btn = gtk::MenuButton::builder().label("File").build();
    let (file_actions, file_menu) = FileActions::new(&window, app);
    let (debug_actions, debug_menu) = DebugActions::new(&window, app);
    // F2–F5 open the selected robot's stations (F1, the arena, is here).
    let view_shared: Rc<RefCell<Option<Shared>>> = Rc::default();
    let (view_actions, view_menu) = {
        let view_shared = view_shared.clone();
        stations::add_view_actions(&window, Some(Station::Arena), move |station| {
            if let Some(shared) = view_shared.borrow().as_ref() {
                open_station(shared, station);
            }
        })
    };
    let view_btn = gtk::MenuButton::builder()
        .label("View")
        .menu_model(&view_menu)
        .build();
    let debug_btn = gtk::MenuButton::builder()
        .label("Debug")
        .menu_model(&debug_menu)
        .build();
    file_btn.set_menu_model(Some(&file_menu));
    let options_btn = gtk::MenuButton::builder().label("Options").build();
    let tournament_btn = gtk::Button::with_label("Tournament");
    let test_btn = gtk::Button::with_label("Test Robot");
    test_btn.set_tooltip_text(Some("Test a robot against chosen opponents"));
    tournament_btn.set_tooltip_text(Some("Run a tournament between robot files"));
    let history_btn = gtk::Button::with_label("History");
    history_btn.set_tooltip_text(Some("Show History: kills and survival points so far"));
    let reset_history_btn = gtk::Button::with_label("Reset History");
    let tutorial_btn = gtk::Button::with_label("Tutorial");
    let hardware_btn = gtk::Button::with_label("Hardware");
    let icons_btn = gtk::Button::with_label("Icons");
    let sounds_btn = gtk::Button::with_label("Sounds");
    sounds_btn.set_tooltip_text(Some("Recording Studio: the selected robot's sounds"));
    let edit_btn = gtk::Button::with_label("Edit Code");
    let about_btn = gtk::Button::with_label("About");
    for w in [
        file_btn.upcast_ref::<gtk::Widget>(),
        battle_btn.upcast_ref(),
        step_btn.upcast_ref(),
        end_btn.upcast_ref(),
        repeat_check.upcast_ref(),
        speed_drop.upcast_ref(),
        options_btn.upcast_ref(),
        tournament_btn.upcast_ref(),
        test_btn.upcast_ref(),
        history_btn.upcast_ref(),
        reset_history_btn.upcast_ref(),
        tutorial_btn.upcast_ref(),
        hardware_btn.upcast_ref(),
        icons_btn.upcast_ref(),
        sounds_btn.upcast_ref(),
        view_btn.upcast_ref(),
        edit_btn.upcast_ref(),
        debug_btn.upcast_ref(),
        about_btn.upcast_ref(),
    ] {
        toolbar.append(w);
    }

    // Options: RoboWar 5's preference menu items.
    let options_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    options_box.set_margin_start(8);
    options_box.set_margin_end(8);
    options_box.set_margin_top(8);
    options_box.set_margin_bottom(8);
    let p = battle.borrow().prefs.clone();
    let option_checks = [
        ("1500 Chronon Limit", p.chronon_limit),
        ("Disallow Move and Shoot", p.move_and_shoot),
        ("Allow < -200 Energy", p.overload_enabled),
        ("Scoring: Mac (4.5.2)", p.scoring_system),
        ("Sounds", p.sounds),
    ]
    .map(|(label, on)| {
        let check = gtk::CheckButton::with_label(label);
        check.set_active(on);
        options_box.append(&check);
        check
    });
    let popover = gtk::Popover::new();
    popover.set_child(Some(&options_box));
    options_btn.set_popover(Some(&popover));

    // ---- Arena and sidebar ----
    let area = gtk::DrawingArea::new();
    area.set_content_width(ARENA_DRAW_SIZE);
    area.set_content_height(ARENA_DRAW_SIZE);
    area.set_hexpand(true);
    area.set_vexpand(true);

    let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 8);
    sidebar.set_margin_start(10);
    sidebar.set_margin_end(10);
    sidebar.set_margin_top(10);
    sidebar.set_margin_bottom(10);
    sidebar.set_width_request(320);

    let robots_label = gtk::Label::new(None);
    robots_label.set_markup("<b>Robots</b>");
    robots_label.set_halign(gtk::Align::Start);
    sidebar.append(&robots_label);
    // Click a robot to select it for Edit Code.
    let roster_box = gtk::ListBox::new();
    roster_box.set_selection_mode(gtk::SelectionMode::Single);
    roster_box.add_css_class("boxed-list");
    sidebar.append(&roster_box);

    // Adding one of the bundled robots, as an unsaved copy (Load Robot opens
    // a robot file).
    let samples = Rc::new(load_sample_robots(&get_resources_path().join("robots")));
    let add_box = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    let sample_names: Vec<String> = samples.iter().map(|r| r.name.clone()).collect();
    let sample_refs: Vec<&str> = sample_names.iter().map(String::as_str).collect();
    let sample_drop = gtk::DropDown::from_strings(&sample_refs);
    sample_drop.set_hexpand(true);
    let add_btn = gtk::Button::with_label("Add");
    add_box.append(&sample_drop);
    add_box.append(&add_btn);
    sidebar.append(&add_box);

    let info = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let chronon = gtk::Label::new(Some("Chronon: 0"));
    let rate = gtk::Label::new(Some(""));
    let status = gtk::Label::new(Some("Add robots, then press Battle"));
    status.set_wrap(true);
    for l in [&chronon, &rate, &status] {
        l.set_halign(gtk::Align::Start);
        info.append(l);
    }
    sidebar.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    sidebar.append(&info);

    let main_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    main_box.append(&area);
    main_box.append(&sidebar);
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 0);
    vbox.append(&toolbar);
    vbox.append(&main_box);
    window.set_child(Some(&vbox));

    let view = Rc::new(View {
        area: area.clone(),
        chronon,
        rate,
        status,
        battle_btn: battle_btn.clone(),
        roster_box: roster_box.clone(),
        rows: RefCell::new(Vec::new()),
        add_box,
        edit_btn: edit_btn.clone(),
        hardware_btn: hardware_btn.clone(),
        icons_btn: icons_btn.clone(),
        sounds_btn: sounds_btn.clone(),
        history_btn: history_btn.clone(),
        file: file_actions,
        debug: debug_actions,
        view_actions,
        window: window.downgrade(),
    });

    {
        let shared: Shared = (battle.clone(), view.clone());
        roster_box.connect_row_selected(move |_, row| {
            shared.0.borrow_mut().roster.selected = row.map(|r| r.index() as usize);
            refresh(&shared);
        });
    }
    let shared: Shared = (battle.clone(), view.clone());

    {
        let battle = battle.clone();
        area.set_draw_func(move |_, cr, w, h| {
            let b = battle.borrow();
            if b.speed.draws() || !b.playing {
                arena_view::draw(cr, &b.arena, &b.icons, w, h);
            }
        });
    }
    connect_robot_dragging(&shared);

    // ---- Controls ----
    {
        let shared = shared.clone();
        battle_btn.connect_clicked(move |_| {
            let playing = shared.0.borrow().playing;
            if playing {
                halt(&shared);
            } else {
                play(&shared);
            }
        });
    }
    {
        let shared = shared.clone();
        step_btn.connect_clicked(move |_| {
            halt(&shared);
            {
                let mut b = shared.0.borrow_mut();
                if b.roster.entries.is_empty() {
                    return;
                }
                if !b.arena.running {
                    b.start();
                }
                b.arena.step();
            }
            refresh(&shared);
        });
    }
    {
        let shared = shared.clone();
        end_btn.connect_clicked(move |_| {
            halt(&shared);
            {
                let mut b = shared.0.borrow_mut();
                b.arena.finish();
                b.pause = None;
            }
            show_debugger(&shared);
            refresh(&shared);
        });
    }
    {
        let battle = battle.clone();
        repeat_check.connect_toggled(move |c| battle.borrow_mut().repeat = c.is_active());
    }
    {
        let shared = shared.clone();
        speed_drop.connect_selected_notify(move |d| {
            let speed = Speed::ALL[d.selected() as usize % Speed::ALL.len()];
            let playing = {
                let mut b = shared.0.borrow_mut();
                b.speed = speed;
                b.prefs.battle_speed = speed.to_preference();
                b.save_preferences();
                b.playing
            };
            if playing {
                halt(&shared);
                play(&shared);
            }
            shared.1.area.queue_draw();
        });
    }
    for (i, check) in option_checks.iter().enumerate() {
        let battle = battle.clone();
        check.connect_toggled(move |c| {
            let mut b = battle.borrow_mut();
            let on = c.is_active();
            match i {
                0 => b.prefs.chronon_limit = on,
                1 => b.prefs.move_and_shoot = on,
                2 => b.prefs.overload_enabled = on,
                3 => b.prefs.scoring_system = on,
                _ => {
                    b.prefs.sounds = on;
                    if !on {
                        crate::audio::stop();
                    }
                }
            }
            let prefs = b.prefs.clone();
            b.arena.apply_preferences(&prefs);
            b.save_preferences();
        });
    }
    {
        let shared = shared.clone();
        let window = window.downgrade();
        tournament_btn.connect_clicked(move |_| {
            let Some(window) = window.upgrade() else {
                return;
            };
            let ask = shared.0.borrow().prefs.tournament_value != 0;
            let prefs_shared = shared.clone();
            create_tournament_window(
                &window,
                get_resources_path().join("robots"),
                crate::ui::tournament::default_results_path(),
                ask,
                move |on| {
                    let mut b = prefs_shared.0.borrow_mut();
                    b.prefs.tournament_value = i32::from(on);
                    b.save_preferences();
                },
            )
            .present();
        });
    }
    {
        let shared = shared.clone();
        let window = window.downgrade();
        test_btn.connect_clicked(move |_| {
            let Some(window) = window.upgrade() else {
                return;
            };
            // Start with the selected robot, if it has a file.
            let (tested, ask) = {
                let b = shared.0.borrow();
                let tested = b
                    .roster
                    .selected
                    .and_then(|i| b.roster.entries.get(i))
                    .and_then(|e| e.path.clone());
                (tested, b.prefs.test_value != 0)
            };
            let prefs_shared = shared.clone();
            crate::ui::test_robot::create_test_robot_window(
                &window,
                tested,
                get_resources_path().join("robots"),
                crate::ui::tournament::documents_dir(),
                get_icons_path(),
                ask,
                move |on| {
                    let mut b = prefs_shared.0.borrow_mut();
                    b.prefs.test_value = i32::from(on);
                    b.save_preferences();
                },
            )
            .present();
        });
    }
    {
        // VB's ^H; Cmd-H hides the app on macOS.
        let action = gio::SimpleAction::new("show-history", None);
        let button = history_btn.clone();
        action.connect_activate(move |_, _| {
            if button.is_sensitive() {
                button.emit_clicked();
            }
        });
        window.add_action(&action);
        app.set_accels_for_action("win.show-history", &["<primary><shift>h"]);
        history_btn.set_tooltip_text(Some(
            "Show History: kills and survival points so far (Ctrl/Cmd+Shift+H)",
        ));
    }
    {
        let shared = shared.clone();
        let window = window.downgrade();
        history_btn.connect_clicked(move |_| {
            let Some(window) = window.upgrade() else {
                return;
            };
            let b = shared.0.borrow();
            let icons: Vec<_> = b.icons.iter().map(|set| set.get(0).cloned()).collect();
            create_history_window(&window, &b.arena.history_summary(), &icons).present();
        });
    }
    {
        let shared = shared.clone();
        reset_history_btn.connect_clicked(move |_| {
            shared.0.borrow_mut().arena.reset_history();
            refresh(&shared);
        });
    }
    {
        let shared = shared.clone();
        let samples = samples.clone();
        add_btn.connect_clicked(move |_| {
            if let Some(robot) = samples.get(sample_drop.selected() as usize) {
                add_entry(&shared, Entry::unsaved(robot.clone()), 0);
            }
        });
    }
    connect_file_actions(&shared, &window);
    *view_shared.borrow_mut() = Some(shared.clone());
    connect_debug_actions(&shared);

    let app_clone = app.clone();
    tutorial_btn.connect_clicked(move |_| {
        create_tutorial_window(&app_clone).present();
    });
    for (button, station) in [
        (&edit_btn, Station::DraftingBoard),
        (&hardware_btn, Station::HardwareStore),
        (&icons_btn, Station::IconFactory),
        (&sounds_btn, Station::RecordingStudio),
    ] {
        let shared = shared.clone();
        button.connect_clicked(move |_| open_station(&shared, station));
    }
    about_btn.connect_clicked(move |_| {
        create_about_window().present();
    });

    rebuild_roster(&shared);
    window
}

/// Battle: starts a new battle if none is running, and runs it on a timer.
fn play(shared: &Shared) {
    let (battle, view) = shared;
    {
        let mut b = battle.borrow_mut();
        if b.roster.entries.is_empty() {
            view.status.set_text("Add robots first");
            return;
        }
        if !b.arena.running {
            b.start();
        }
        b.playing = true;
        b.pause = None;
        b.rate_count = 0;
        b.rate_since = Instant::now();
    }
    let speed = battle.borrow().speed;
    let interval = speed
        .chronons_per_second()
        .map_or(Duration::from_millis(16), |cps| {
            Duration::from_millis(1000 / cps)
        });
    let tick_shared = shared.clone();
    let id = glib::timeout_add_local(interval, move || {
        let (battle, _) = &tick_shared;
        {
            let mut b = battle.borrow_mut();
            if !b.playing {
                return glib::ControlFlow::Break;
            }
            let start = Instant::now();
            // Timed speeds run one chronon a tick; the others as many as
            // fit in the frame.
            let budget = match b.speed {
                s if s.chronons_per_second().is_some() => Duration::ZERO,
                Speed::Ultra => Duration::from_millis(40),
                _ => Duration::from_millis(12),
            };
            let mut n = 0;
            let mut paused = None;
            loop {
                match b.arena.advance() {
                    Advance::Chronon => {
                        n += 1;
                        if !b.arena.running || start.elapsed() >= budget {
                            break;
                        }
                    }
                    Advance::Paused(p) => {
                        paused = Some(p);
                        break;
                    }
                }
            }
            b.count_chronons(n);
            b.play_sounds();
            if let Some(p) = paused {
                // Stopped for the debugger (perhaps started by a DEBUG
                // instruction): hand over to it.
                b.pause = Some(p);
                b.playing = false;
                b.timer = None;
                drop(b);
                show_debugger(&tick_shared);
                refresh(&tick_shared);
                return glib::ControlFlow::Break;
            }
        }
        let ended = !battle.borrow().arena.running;
        if ended {
            {
                let mut b = battle.borrow_mut();
                b.playing = false;
                b.timer = None;
            }
            show_debugger(&tick_shared);
            refresh(&tick_shared);
            return glib::ControlFlow::Break;
        }
        refresh(&tick_shared);
        glib::ControlFlow::Continue
    });
    battle.borrow_mut().timer = Some(id);
    refresh(shared);
}

/// Halt: stops the timer; the battle stays where it is.
fn halt(shared: &Shared) {
    let mut b = shared.0.borrow_mut();
    b.playing = false;
    if let Some(id) = b.timer.take() {
        id.remove();
    }
    drop(b);
    refresh(shared);
}

/// Updates the arena drawing, the counters and each robot's line.
fn refresh(shared: &Shared) {
    let (battle, view) = shared;
    let b = battle.borrow();
    let a = &b.arena;
    if b.speed.draws() || !b.playing {
        view.area.queue_draw();
    }
    view.chronon.set_text(&format!("Chronon: {}", a.chronon));
    view.rate.set_text(&if b.playing && b.rate > 0 {
        format!("{} chronons/second", b.rate)
    } else {
        String::new()
    });
    view.battle_btn
        .set_label(if b.playing { "Halt" } else { "Battle" });
    let idle = !a.running;
    let room = idle && !b.roster.is_full();
    let selected = idle && b.roster.selected.is_some();
    let has_file = b.roster.selected_entry().is_some_and(|e| e.path.is_some());
    view.add_box.set_sensitive(room);
    view.edit_btn.set_sensitive(selected);
    view.hardware_btn.set_sensitive(selected);
    view.icons_btn.set_sensitive(selected);
    view.sounds_btn.set_sensitive(selected);
    view.history_btn.set_sensitive(!b.roster.entries.is_empty());
    for station in &Station::ALL[1..] {
        if let Some(action) = view
            .view_actions
            .lookup_action(station.action_name())
            .and_then(|a| a.downcast::<gio::SimpleAction>().ok())
        {
            action.set_enabled(selected);
        }
    }
    view.debug.robot.set_enabled(b.roster.selected.is_some());
    view.debug.before_crash.set_enabled(idle && b.fought);
    let f = &view.file;
    f.new.set_enabled(room);
    f.load.set_enabled(room);
    f.duplicate.set_enabled(room && selected);
    f.save_as.set_enabled(room && selected);
    f.close.set_enabled(selected);
    f.rename.set_enabled(selected);
    f.delete.set_enabled(selected && has_file);
    for (row, robot) in view.rows.borrow().iter().zip(&a.robots) {
        let r = &robot.registers;
        row.status.set_text(&match &robot.death {
            Some(d) => d.to_string(),
            None if a.running || b.fought => format!("Energy {}  Damage {}", r.energy, r.damage),
            None => String::new(),
        });
        row.score.set_text(&format!("Score {}", robot.score));
        row.team.set_sensitive(idle);
        row.remove.set_sensitive(idle);
    }
    if b.fought && idle {
        let text = match a.winner {
            Some(w) => format!("Winner: {}", a.robots[w].name),
            None => "No winner".into(),
        };
        view.status.set_text(&text);
    } else if a.running {
        view.status.set_text(if b.playing {
            "Battle in progress"
        } else {
            "Halted"
        });
    } else if b.roster.entries.is_empty() {
        view.status.set_text("Add robots, then press Battle");
    } else {
        view.status.set_text("Ready");
    }
}

/// Rebuilds the robot lines after the roster changes.
fn rebuild_roster(shared: &Shared) {
    let (battle, view) = shared;
    // Removing rows clears the list's selection, so note it first.
    let selected = battle.borrow().roster.selected;
    while let Some(row) = view.roster_box.row_at_index(0) {
        view.roster_box.remove(&row);
    }
    let mut rows = Vec::new();
    let names: Vec<(String, u8, Option<std::path::PathBuf>)> = {
        let b = battle.borrow();
        b.arena
            .robots
            .iter()
            .zip(&b.roster.entries)
            .map(|(r, e)| (r.name.clone(), r.team, e.path.clone()))
            .collect()
    };
    for (i, (name, team, path)) in names.into_iter().enumerate() {
        let line = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        // The robot's standard icon, as VB shows beside each name.
        let thumbnail = gtk::DrawingArea::new();
        thumbnail.set_content_width(24);
        thumbnail.set_content_height(24);
        if let Some(icon) = battle
            .borrow()
            .icons
            .get(i)
            .and_then(|set| set.get(0))
            .cloned()
        {
            thumbnail.set_draw_func(move |_, cr, w, h| arena_view::draw_thumbnail(cr, &icon, w, h));
        }
        top.append(&thumbnail);
        let name_label = gtk::Label::new(Some(&format!("{}. {name}", i + 1)));
        name_label.set_hexpand(true);
        name_label.set_halign(gtk::Align::Start);
        name_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        name_label.set_tooltip_text(Some(&match &path {
            Some(p) => p.display().to_string(),
            None => "Not saved to a file (use Save Robot As)".to_string(),
        }));
        let team_drop = gtk::DropDown::from_strings(&["No team", "Team 1", "Team 2", "Team 3"]);
        team_drop.set_selected(u32::from(team));
        let remove = gtk::Button::with_label("Remove");
        top.append(&name_label);
        top.append(&team_drop);
        top.append(&remove);
        let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let status = gtk::Label::new(None);
        status.set_hexpand(true);
        status.set_halign(gtk::Align::Start);
        let score = gtk::Label::new(None);
        bottom.append(&status);
        bottom.append(&score);
        line.append(&top);
        line.append(&bottom);
        view.roster_box.append(&line);

        {
            let battle = battle.clone();
            team_drop.connect_selected_notify(move |d| {
                if let Some(r) = battle.borrow_mut().arena.robots.get_mut(i) {
                    r.team = d.selected() as u8;
                }
            });
        }
        {
            let shared = shared.clone();
            remove.connect_clicked(move |_| {
                {
                    let mut b = shared.0.borrow_mut();
                    close_robot(&mut b, i);
                }
                rebuild_roster(&shared);
            });
        }
        rows.push(Row {
            status,
            score,
            team: team_drop,
            remove,
        });
    }
    *view.rows.borrow_mut() = rows;
    let row = selected.and_then(|i| view.roster_box.row_at_index(i as i32));
    view.roster_box.select_row(row.as_ref());
    refresh(shared);
}

/// Takes robot `i` out of the roster, keeping the other robots' teams.
fn close_robot(b: &mut Battle, i: usize) {
    if b.roster.close(i).is_some() {
        b.arena.robots.remove(i);
        b.rebuild_arena();
    }
}

/// Adds a robot to the roster and selects it.
fn add_entry(shared: &Shared, entry: Entry, team: u8) {
    halt(shared);
    {
        let mut b = shared.0.borrow_mut();
        let Some(i) = b.roster.add(entry) else { return };
        b.rebuild_arena();
        b.arena.robots[i].team = team;
    }
    rebuild_roster(shared);
}

/// The selected robot's team.
fn selected_team(b: &Battle) -> u8 {
    b.roster
        .selected
        .and_then(|i| b.arena.robots.get(i))
        .map_or(0, |r| r.team)
}

fn show_error(parent: &impl IsA<gtk::Window>, message: &str, error: &dyn std::fmt::Display) {
    gtk::AlertDialog::builder()
        .message(message)
        .detail(error.to_string())
        .modal(true)
        .build()
        .show(Some(parent));
}

/// Asks a yes/no question; `on_yes` runs if the user picks `yes`.
fn confirm(
    parent: &gtk::ApplicationWindow,
    message: &str,
    yes: &str,
    on_yes: impl FnOnce() + 'static,
) {
    let dialog = gtk::AlertDialog::builder()
        .message(message)
        .buttons(["Cancel", yes])
        .cancel_button(0)
        .default_button(0)
        .modal(true)
        .build();
    dialog.choose(Some(parent), None::<&gio::Cancellable>, move |answer| {
        if answer == Ok(1) {
            on_yes();
        }
    });
}

/// A file dialog that shows robot files.
fn robot_file_dialog(title: &str) -> gtk::FileDialog {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("RoboWar robots"));
    filter.add_suffix("rwr");
    filter.add_suffix("RWR");
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    gtk::FileDialog::builder()
        .title(title)
        .modal(true)
        .filters(&filters)
        .default_filter(&filter)
        .build()
}

/// Shows a save dialog for a robot file and passes the chosen path, with
/// `.RWR` added if needed, to `on_path`.
fn choose_save_path(
    parent: &gtk::ApplicationWindow,
    title: &str,
    initial_name: &str,
    on_path: impl FnOnce(std::path::PathBuf) + 'static,
) {
    let dialog = robot_file_dialog(title);
    dialog.set_initial_name(Some(&format!("{initial_name}.RWR")));
    dialog.save(Some(parent), None::<&gio::Cancellable>, move |file| {
        if let Some(path) = file.ok().and_then(|f| f.path()) {
            on_path(roster::with_robot_extension(path));
        }
    });
}

/// The File menu: New, Load, Duplicate, Save As, Close, Rename and Delete,
/// working on robot files as RoboWar 5 does.
fn connect_file_actions(shared: &Shared, window: &gtk::ApplicationWindow) {
    let f = &shared.1.file;
    {
        let (shared, window) = (shared.clone(), window.downgrade());
        f.new.connect_activate(move |_, _| {
            let Some(window) = window.upgrade() else {
                return;
            };
            let (shared, parent) = (shared.clone(), window.clone());
            choose_save_path(&window, "New Robot", "New Robot", move |path| {
                let template = get_resources_path().join("robots").join("Standard.RWR");
                match roster::new_robot(&template, &path) {
                    Ok(entry) => add_entry(&shared, entry, 0),
                    Err(e) => show_error(&parent, "Could not create the robot", &e),
                }
            });
        });
    }
    {
        let (shared, window) = (shared.clone(), window.downgrade());
        f.load.connect_activate(move |_, _| {
            let Some(window) = window.upgrade() else {
                return;
            };
            let (shared, parent) = (shared.clone(), window.clone());
            robot_file_dialog("Load Robot").open(
                Some(&window),
                None::<&gio::Cancellable>,
                move |file| {
                    let Some(path) = file.ok().and_then(|f| f.path()) else {
                        return;
                    };
                    match Entry::load(&path) {
                        Ok(entry) => add_entry(&shared, entry, 0),
                        Err(e) => show_error(&parent, "Could not load the robot", &e),
                    }
                },
            );
        });
    }
    {
        let shared = shared.clone();
        f.duplicate.connect_activate(move |_, _| {
            let (entry, team) = {
                let b = shared.0.borrow();
                let Some(entry) = b.roster.selected_entry() else {
                    return;
                };
                (entry.clone(), selected_team(&b))
            };
            add_entry(&shared, entry, team);
        });
    }
    {
        let (shared, window) = (shared.clone(), window.downgrade());
        f.save_as.connect_activate(move |_, _| {
            let Some(window) = window.upgrade() else {
                return;
            };
            let Some(name) = shared
                .0
                .borrow()
                .roster
                .selected_entry()
                .map(|e| e.robot.name.clone())
            else {
                return;
            };
            let (shared, parent) = (shared.clone(), window.clone());
            choose_save_path(&window, "Save Robot As", &name, move |path| {
                halt(&shared);
                let saved = {
                    let mut b = shared.0.borrow_mut();
                    let team = selected_team(&b);
                    let saved = b.roster.save_selected_as(&path);
                    if let Ok(i) = saved {
                        b.rebuild_arena();
                        b.arena.robots[i].team = team;
                    }
                    saved
                };
                match saved {
                    Ok(_) => rebuild_roster(&shared),
                    Err(e) => show_error(&parent, "Could not save the robot", &e),
                }
            });
        });
    }
    {
        let shared = shared.clone();
        f.close.connect_activate(move |_, _| {
            {
                let mut b = shared.0.borrow_mut();
                let Some(i) = b.roster.selected else { return };
                close_robot(&mut b, i);
            }
            rebuild_roster(&shared);
        });
    }
    {
        let (shared, window) = (shared.clone(), window.downgrade());
        f.rename.connect_activate(move |_, _| {
            let Some(window) = window.upgrade() else {
                return;
            };
            let Some(entry) = shared.0.borrow().roster.selected_entry().cloned() else {
                return;
            };
            let (shared, parent) = (shared.clone(), window.clone());
            let current = entry.robot.name.clone();
            dialogs::prompt(
                &window,
                "Rename Robot",
                &format!("Please enter the new name for '{current}'."),
                &current,
                "Rename",
                move |name| {
                    let rename = {
                        let (shared, parent, name) = (shared.clone(), parent.clone(), name.clone());
                        move || {
                            let renamed = shared.0.borrow_mut().roster.rename_selected(&name);
                            match renamed {
                                Ok(()) => {
                                    shared.0.borrow_mut().sync_names();
                                    rebuild_roster(&shared);
                                }
                                Err(e) => show_error(&parent, "Could not rename the robot", &e),
                            }
                        }
                    };
                    if name == entry.robot.name {
                        return;
                    }
                    // Ask before replacing another robot's file (a change of
                    // case only is the same file).
                    if let Some(old) = &entry.path {
                        match roster::rename_target(old, &name) {
                            Err(e) => return show_error(&parent, "Could not rename the robot", &e),
                            Ok(target)
                                if target.exists()
                                    && !name.eq_ignore_ascii_case(&entry.robot.name) =>
                            {
                                return confirm(
                                    &parent,
                                    &format!("Do you want to replace {name}?"),
                                    "Replace",
                                    rename,
                                );
                            }
                            Ok(_) => {}
                        }
                    }
                    rename();
                },
            );
        });
    }
    {
        let (shared, window) = (shared.clone(), window.downgrade());
        f.delete.connect_activate(move |_, _| {
            let Some(window) = window.upgrade() else {
                return;
            };
            let Some(name) = shared
                .0
                .borrow()
                .roster
                .selected_entry()
                .map(|e| e.robot.name.clone())
            else {
                return;
            };
            let (shared, parent) = (shared.clone(), window.clone());
            confirm(
                &window,
                &format!("Are you sure you want to delete '{name}'?"),
                "Delete",
                move || {
                    let deleted = {
                        let mut b = shared.0.borrow_mut();
                        let i = b.roster.selected;
                        let deleted = b.roster.delete_selected();
                        if let (Ok(_), Some(i)) = (&deleted, i) {
                            b.arena.robots.remove(i);
                            b.rebuild_arena();
                        }
                        deleted
                    };
                    match deleted {
                        Ok(_) => rebuild_roster(&shared),
                        Err(e) => show_error(&parent, "Could not delete the robot", &e),
                    }
                },
            );
        });
    }
}

/// Opens the debugger if a robot is being debugged, and shows its state.
/// The robot under `(x, y)` in the arena view that may be dragged: while
/// a battle is stopped part-way, halted or held by the debugger. (RoboWar
/// 5 let you drag robots at any time, even while the battle ran.)
fn draggable_robot(shared: &Shared, x: f64, y: f64) -> Option<usize> {
    let b = shared.0.borrow();
    if b.playing || !b.arena.running {
        return None;
    }
    let area = &shared.1.area;
    let (ax, ay) = arena_view::to_arena(area.width(), area.height(), x, y);
    b.arena.robot_at(ax, ay)
}

/// Dragging robots in the arena (VB's `Arena_MouseDown` and
/// `Arena_MouseUp`), to set up situations while debugging. The robot
/// follows the pointer, and the debugger, if open, shows its new position
/// when it is put down.
fn connect_robot_dragging(shared: &Shared) {
    let area = shared.1.area.clone();
    let dragging: Rc<Cell<Option<usize>>> = Rc::new(Cell::new(None));
    let drag = gtk::GestureDrag::new();
    {
        let (shared, dragging) = (shared.clone(), dragging.clone());
        drag.connect_drag_begin(move |gesture, x, y| match draggable_robot(&shared, x, y) {
            Some(robot) => {
                dragging.set(Some(robot));
                shared.1.area.set_cursor_from_name(Some("grabbing"));
            }
            None => {
                gesture.set_state(gtk::EventSequenceState::Denied);
            }
        });
    }
    let put = {
        let (shared, dragging) = (shared.clone(), dragging.clone());
        move |gesture: &gtk::GestureDrag, dx: f64, dy: f64| {
            let (Some(robot), Some((x, y))) = (dragging.get(), gesture.start_point()) else {
                return;
            };
            let area = &shared.1.area;
            let (ax, ay) = arena_view::to_arena(area.width(), area.height(), x + dx, y + dy);
            if shared
                .0
                .borrow_mut()
                .arena
                .move_robot(robot, ax.round() as i32, ay.round() as i32)
            {
                area.queue_draw();
            }
        }
    };
    {
        let put = put.clone();
        drag.connect_drag_update(move |g, dx, dy| put(g, dx, dy));
    }
    {
        let (shared, dragging) = (shared.clone(), dragging.clone());
        drag.connect_drag_end(move |g, dx, dy| {
            if dragging.get().is_none() {
                return;
            }
            put(g, dx, dy);
            dragging.set(None);
            shared.1.area.set_cursor_from_name(Some("grab"));
            // The debugger shows the robot's new x and y.
            show_debugger(&shared);
        });
    }
    area.add_controller(drag);
    // A hand over robots that can be picked up.
    let motion = gtk::EventControllerMotion::new();
    {
        let (shared, dragging) = (shared.clone(), dragging.clone());
        motion.connect_motion(move |_, x, y| {
            if dragging.get().is_some() {
                return;
            }
            let over = draggable_robot(&shared, x, y).is_some();
            shared.1.area.set_cursor_from_name(over.then_some("grab"));
        });
    }
    area.add_controller(motion);
}

fn show_debugger(shared: &Shared) {
    let (battle, view) = shared;
    let Some(debugging) = battle.borrow().arena.debug else {
        return;
    };
    if battle.borrow().debugger.is_none() {
        let Some(window) = view.window.upgrade() else {
            return;
        };
        let command_shared = shared.clone();
        let d = DebuggerWindow::new(&window, move |c| debug_command(&command_shared, c));
        battle.borrow_mut().debugger = Some(d);
    }
    let b = battle.borrow();
    let (Some(d), Some(entry)) = (&b.debugger, b.roster.entries.get(debugging.robot)) else {
        return;
    };
    d.show(&b.arena, debugging.robot, &entry.robot, b.pause, b.playing);
    d.window.present();
}

/// Stops debugging: the debugger closes (if `close`) and the battle runs on
/// if it was under way, as in VB.
fn stop_debugging(shared: &Shared, close: bool) {
    let running = {
        let mut b = shared.0.borrow_mut();
        b.arena.debug = None;
        b.pause = None;
        if let Some(d) = b.debugger.take()
            && close
        {
            d.close_quietly();
        }
        b.arena.running
    };
    if running {
        play(shared);
    } else {
        refresh(shared);
    }
}

/// Carries out a debugger button.
fn debug_command(shared: &Shared, command: debugger::Command) {
    use debugger::Command;
    match command {
        Command::Step | Command::Chronon => {
            halt(shared);
            {
                let mut b = shared.0.borrow_mut();
                let Some(debugging) = b.arena.debug else {
                    return;
                };
                if b.roster.entries.is_empty() {
                    return;
                }
                if !b.arena.running {
                    // A new battle, stopped from its start.
                    b.start();
                }
                let chronon = b.arena.chronon;
                let from_chronon = match command {
                    // The robot's first instruction next chronon (the
                    // coming one, between chronons).
                    Command::Chronon if b.arena.mid_chronon() => chronon + 1,
                    Command::Chronon => chronon,
                    // Its next instruction.
                    _ => chronon.min(debugging.from_chronon),
                };
                b.arena.debug = Some(Debugging {
                    from_chronon,
                    ..debugging
                });
                b.pause = None;
                // Run to the next stop. A dead robot never stops the battle
                // again, so give up after a chronon.
                loop {
                    match b.arena.advance() {
                        Advance::Paused(p) => {
                            b.pause = Some(p);
                            break;
                        }
                        Advance::Chronon => {
                            if !b.arena.running || !b.arena.robots[debugging.robot].alive {
                                break;
                            }
                        }
                    }
                }
                b.play_sounds();
                b.fought = true;
            }
            show_debugger(shared);
            refresh(shared);
        }
        Command::Go => {
            if let Some(d) = &mut shared.0.borrow_mut().arena.debug {
                d.from_chronon = i32::MAX;
            }
            play(shared);
            show_debugger(shared);
        }
        Command::Pause => {
            let stop_now = {
                let mut b = shared.0.borrow_mut();
                let chronon = b.arena.chronon;
                match &mut b.arena.debug {
                    Some(d) => {
                        d.from_chronon = chronon;
                        let robot = d.robot;
                        !b.arena.robots[robot].alive
                    }
                    None => true,
                }
            };
            // A dead robot won't stop the battle: halt it here instead.
            if stop_now {
                halt(shared);
            }
            show_debugger(shared);
        }
        Command::Terminate => {
            {
                let mut b = shared.0.borrow_mut();
                b.debug_instruction = false;
                b.arena.debug_instruction = false;
            }
            shared.1.debug.deactivate.set_state(&true.to_variant());
            stop_debugging(shared, true);
        }
        Command::Closed => stop_debugging(shared, false),
    }
}

/// The Debug menu.
fn connect_debug_actions(shared: &Shared) {
    let actions = &shared.1.debug;
    {
        let shared = shared.clone();
        actions.robot.connect_activate(move |_, _| {
            // VB's Use Debugger: debug the selected robot, or stop if it is
            // the one being debugged.
            let (selected, current) = {
                let b = shared.0.borrow();
                (b.roster.selected, b.arena.debug.map(|d| d.robot))
            };
            let Some(robot) = selected else { return };
            if current == Some(robot) {
                stop_debugging(&shared, true);
                return;
            }
            {
                let mut b = shared.0.borrow_mut();
                let from_chronon = if b.arena.running { b.arena.chronon } else { 0 };
                b.arena.debug = Some(Debugging {
                    robot,
                    from_chronon,
                });
                // A different robot: show it afresh.
                if let Some(d) = b.debugger.take() {
                    d.close_quietly();
                }
            }
            show_debugger(&shared);
        });
    }
    {
        let shared = shared.clone();
        actions.deactivate.connect_activate(move |action, _| {
            let deactivated = !action.state().and_then(|s| s.get::<bool>()).unwrap_or(true);
            action.set_state(&deactivated.to_variant());
            let mut b = shared.0.borrow_mut();
            b.debug_instruction = !deactivated;
            b.arena.debug_instruction = !deactivated;
        });
    }
    {
        let shared = shared.clone();
        actions
            .before_crash
            .connect_activate(move |_, _| debug_before_crash(&shared));
    }
}

/// Repeat and Debug Before Crash: runs the last battle again and starts the
/// debugger at a chosen chronon. It suggests the chronon before the first
/// crash (VB: a buggy robot's, then an overloaded one's, then five before
/// a death).
fn debug_before_crash(shared: &Shared) {
    let Some(window) = shared.1.window.upgrade() else {
        return;
    };
    let (chronon, robot, count) = {
        let b = shared.0.borrow();
        let robots = &b.arena.robots;
        let find = |f: &dyn Fn(&crate::arena::engine::Death) -> bool, back: i32| {
            robots.iter().enumerate().find_map(|(i, r)| {
                r.death
                    .as_ref()
                    .filter(|d| f(d))
                    .map(|d| ((d.chronon - back).max(0), i))
            })
        };
        use crate::arena::engine::DeathCause;
        let (chronon, robot) = find(&|d| matches!(d.cause, DeathCause::Buggy(_)), 1)
            .or_else(|| find(&|d| matches!(d.cause, DeathCause::Overloaded), 1))
            .or_else(|| find(&|d| matches!(d.cause, DeathCause::Dead), 5))
            .unwrap_or((10, b.roster.selected.unwrap_or(0)));
        (chronon, robot, robots.len())
    };
    let shared = shared.clone();
    dialogs::numbers(
        &window,
        "Repeat and Debug Before Crash",
        "Runs the last battle again and starts the debugger on a robot at a chronon.",
        &[("Chronon:", chronon), ("Robot number:", robot as i32 + 1)],
        move |v| {
            if v[0] < 0 {
                return Err("The chronon can't be negative".into());
            }
            if !(1..=count as i32).contains(&v[1]) {
                return Err(format!("The robot number must be from 1 to {count}"));
            }
            Ok(())
        },
        move |v| {
            halt(&shared);
            {
                let mut b = shared.0.borrow_mut();
                b.arena.repeat();
                b.arena.debug = Some(Debugging {
                    robot: (v[1] - 1) as usize,
                    from_chronon: v[0],
                });
                if let Some(d) = b.debugger.take() {
                    d.close_quietly();
                }
            }
            play(&shared);
        },
    );
}

/// Opens one of the stations for the selected robot (the Edit Code,
/// Hardware, Icons and Sounds buttons, and F2–F5). Each is modal, so the
/// roster can't change under it and `i` still names the robot when its
/// changes come back. Each can switch to another with F1–F5.
fn open_station(shared: &Shared, station: Station) {
    let (battle, view) = shared;
    let Some(window) = view.window.upgrade() else {
        return;
    };
    let (i, robot, prefs) = {
        let b = battle.borrow();
        let Some(i) = b.roster.selected.filter(|_| !b.arena.running) else {
            return;
        };
        (i, b.roster.entries[i].robot.clone(), b.prefs.clone())
    };
    let switch: Switch = {
        let shared = shared.clone();
        Rc::new(move |station| open_station(&shared, station))
    };
    let parent = window.clone();
    let done = shared.clone();
    // Stores a station's changes with `store`, then saves the robot file.
    let store = move |store: &dyn Fn(&mut Roster) -> std::io::Result<bool>| {
        let saved = {
            let mut b = done.0.borrow_mut();
            let saved = store(&mut b.roster);
            // Only the robot changed: keep the scores and HISTORY.
            let records = b.arena.records();
            b.rebuild_arena();
            b.arena.restore_records(records);
            saved
        };
        if let Err(e) = saved {
            show_error(&parent, "Could not save the robot", &e);
        }
        // The roster's thumbnails show the robot's standard icon.
        rebuild_roster(&done);
        refresh(&done);
    };
    let station_window = match station {
        Station::Arena => return,
        Station::DraftingBoard => {
            let prefs_shared = shared.clone();
            let on_prefs = move |prefs: &Preferences| {
                let mut b = prefs_shared.0.borrow_mut();
                b.prefs = prefs.clone();
                b.save_preferences();
            };
            // As in VB, compiling or closing the board saves the robot file.
            create_drafting_board(
                &window,
                robot,
                prefs,
                move |compiled| store(&|r| r.store_compiled(i, compiled.clone())),
                on_prefs,
                switch,
            )
        }
        Station::HardwareStore => create_hardware_window(
            &window,
            &robot,
            move |hardware| store(&|r| r.store_hardware(i, hardware.clone())),
            switch,
        ),
        Station::IconFactory => create_icon_factory(
            &window,
            &robot,
            move |icons, hardware| store(&|r| r.store_icons(i, icons.clone(), hardware.clone())),
            switch,
        ),
        Station::RecordingStudio => create_recording_studio(
            &window,
            &robot,
            move |sounds| store(&|r| r.store_sounds(i, sounds.clone())),
            switch,
        ),
    };
    station_window.present();
}
