//! The main window: the arena, the robot roster and the battle controls
//! (RoboWar 5's `MainWindow.frm`).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;
use gtk4 as gtk;

use crate::arena::engine::Arena;
use crate::arena::robot::{Robot, load_sample_robots};
use crate::config::{Preferences, load_preferences, save_preferences};
use crate::ui::about::create_about_window;
use crate::ui::arena_view;
use crate::ui::drafting_board::create_drafting_board;
use crate::ui::hardware::create_hardware_window;
use crate::ui::tutorial::create_tutorial_window;

const ARENA_DRAW_SIZE: i32 = 450;
/// RoboWar 5 battles hold up to six robots.
const MAX_ROBOTS: usize = 6;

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
    roster: Vec<Robot>,
    /// The roster index of the selected robot, which Edit Code opens.
    selected: Option<usize>,
    prefs: Preferences,
    speed: Speed,
    /// Whether the timer is running the battle (Battle pressed, not Halt).
    playing: bool,
    /// Whether a battle has been fought with this roster, so it can be
    /// repeated.
    fought: bool,
    repeat: bool,
    timer: Option<glib::SourceId>,
    /// Chronons since `rate_since`, for the chronons-per-second readout.
    rate_count: u32,
    rate_since: Instant,
    rate: u32,
}

impl Battle {
    /// A fresh arena for the roster (VB resets the scores when robots change).
    fn rebuild_arena(&mut self) {
        let teams: Vec<u8> = self.arena.robots.iter().map(|r| r.team).collect();
        self.arena = Arena::new();
        self.arena.apply_preferences(&self.prefs);
        for (i, robot) in self.roster.iter().enumerate() {
            self.arena.add_robot(robot);
            self.arena.robots[i].team = teams.get(i).copied().unwrap_or(0);
        }
        self.fought = false;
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
        roster: Vec::new(),
        selected: None,
        speed: Speed::from_preference(prefs.battle_speed),
        prefs,
        playing: false,
        fought: false,
        repeat: false,
        timer: None,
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
    let options_btn = gtk::MenuButton::builder().label("Options").build();
    let reset_history_btn = gtk::Button::with_label("Reset History");
    let tutorial_btn = gtk::Button::with_label("Tutorial");
    let hardware_btn = gtk::Button::with_label("Hardware");
    let edit_btn = gtk::Button::with_label("Edit Code");
    let about_btn = gtk::Button::with_label("About");
    for w in [
        battle_btn.upcast_ref::<gtk::Widget>(),
        step_btn.upcast_ref(),
        end_btn.upcast_ref(),
        repeat_check.upcast_ref(),
        speed_drop.upcast_ref(),
        options_btn.upcast_ref(),
        reset_history_btn.upcast_ref(),
        tutorial_btn.upcast_ref(),
        hardware_btn.upcast_ref(),
        edit_btn.upcast_ref(),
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

    // Adding a robot: the bundled robots, for now.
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
    });

    {
        let shared: Shared = (battle.clone(), view.clone());
        roster_box.connect_row_selected(move |_, row| {
            shared.0.borrow_mut().selected = row.map(|r| r.index() as usize);
            refresh(&shared);
        });
    }
    let shared: Shared = (battle.clone(), view.clone());

    {
        let battle = battle.clone();
        area.set_draw_func(move |_, cr, w, h| {
            let b = battle.borrow();
            if b.speed.draws() || !b.playing {
                arena_view::draw(cr, &b.arena, w, h);
            }
        });
    }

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
                if b.roster.is_empty() {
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
            shared.0.borrow_mut().arena.finish();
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
                _ => b.prefs.scoring_system = on,
            }
            let prefs = b.prefs.clone();
            b.arena.apply_preferences(&prefs);
            b.save_preferences();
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
            let Some(robot) = samples.get(sample_drop.selected() as usize) else {
                return;
            };
            halt(&shared);
            {
                let mut b = shared.0.borrow_mut();
                if b.roster.len() >= MAX_ROBOTS {
                    return;
                }
                b.roster.push(robot.clone());
                b.selected = Some(b.roster.len() - 1);
                b.rebuild_arena();
            }
            rebuild_roster(&shared);
        });
    }

    let app_clone = app.clone();
    tutorial_btn.connect_clicked(move |_| {
        create_tutorial_window(&app_clone).show();
    });
    let app_clone2 = app.clone();
    hardware_btn.connect_clicked(move |_| {
        create_hardware_window(&app_clone2, Robot::default(), 9).show();
    });
    {
        let shared = shared.clone();
        let window = window.downgrade();
        edit_btn.connect_clicked(move |_| {
            let Some(window) = window.upgrade() else {
                return;
            };
            let (i, robot) = {
                let b = shared.0.borrow();
                match b.selected.and_then(|i| Some((i, b.roster.get(i)?.clone()))) {
                    Some(found) => found,
                    None => return,
                }
            };
            // The board is modal, so the roster can't change under it and
            // `i` still names this robot when a compile comes back.
            let on_compile_shared = shared.clone();
            create_drafting_board(&window, robot, move |compiled| {
                {
                    let mut b = on_compile_shared.0.borrow_mut();
                    if let Some(slot) = b.roster.get_mut(i) {
                        *slot = compiled.clone();
                        b.rebuild_arena();
                    }
                }
                refresh(&on_compile_shared);
            })
            .show();
        });
    }
    about_btn.connect_clicked(move |_| {
        create_about_window().show();
    });

    rebuild_roster(&shared);
    window
}

/// Battle: starts a new battle if none is running, and runs it on a timer.
fn play(shared: &Shared) {
    let (battle, view) = shared;
    {
        let mut b = battle.borrow_mut();
        if b.roster.is_empty() {
            view.status.set_text("Add robots first");
            return;
        }
        if !b.arena.running {
            b.start();
        }
        b.playing = true;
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
            loop {
                b.arena.step();
                n += 1;
                if !b.arena.running || start.elapsed() >= budget {
                    break;
                }
            }
            b.count_chronons(n);
        }
        let ended = !battle.borrow().arena.running;
        if ended {
            {
                let mut b = battle.borrow_mut();
                b.playing = false;
                b.timer = None;
            }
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
    view.add_box
        .set_sensitive(idle && b.roster.len() < MAX_ROBOTS);
    view.edit_btn.set_sensitive(idle && b.selected.is_some());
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
    } else if b.roster.is_empty() {
        view.status.set_text("Add robots, then press Battle");
    } else {
        view.status.set_text("Ready");
    }
}

/// Rebuilds the robot lines after the roster changes.
fn rebuild_roster(shared: &Shared) {
    let (battle, view) = shared;
    // Removing rows clears the list's selection, so note it first.
    let selected = battle.borrow().selected;
    while let Some(row) = view.roster_box.row_at_index(0) {
        view.roster_box.remove(&row);
    }
    let mut rows = Vec::new();
    let names: Vec<(String, u8)> = {
        let b = battle.borrow();
        b.arena
            .robots
            .iter()
            .map(|r| (r.name.clone(), r.team))
            .collect()
    };
    for (i, (name, team)) in names.into_iter().enumerate() {
        let line = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        let name_label = gtk::Label::new(Some(&format!("{}. {name}", i + 1)));
        name_label.set_hexpand(true);
        name_label.set_halign(gtk::Align::Start);
        name_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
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
                    if i < b.roster.len() {
                        b.roster.remove(i);
                        b.selected = match b.selected {
                            Some(s) if s == i => None,
                            Some(s) if s > i => Some(s - 1),
                            s => s,
                        };
                        // Keep the other robots' teams.
                        b.arena.robots.remove(i);
                        b.rebuild_arena();
                    }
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
