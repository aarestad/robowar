//! The Tournament window (VB's `TournamentD`): the class and options, the
//! robots, where the results go, and Run. The tournament itself runs in
//! `crate::tournament`, a slice at a time, with a progress window.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk::{gio, glib};
use gtk4 as gtk;

use crate::arena::hardware::{self, Points};
use crate::arena::robot::{Robot, is_robot_file, read_robot_file};
use crate::tournament::{
    Class, Outcome, Plan, Rules, Runner, Settings, Status, TEAM_TAG_HELP, TeamFiles, find_teams,
    log_text,
};
use crate::ui::dialogs;
use crate::ui::tournament_results::create_tournament_results_window;

/// Where results go unless the user picks another file (VB: the RoboWar
/// folder's "Tournament Results.txt").
pub fn default_results_path() -> PathBuf {
    documents_dir().join("Tournament Results.txt")
}

/// The user's Documents folder (or home), where results go by default.
pub fn documents_dir() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|d| d.document_dir().map(Path::to_path_buf))
        .or_else(|| directories::UserDirs::new().map(|d| d.home_dir().to_path_buf()))
        .unwrap_or_default()
}

/// A robot entered in the tournament.
struct Entry {
    robot: Robot,
    path: PathBuf,
}

struct Window {
    window: gtk::Window,
    entries: RefCell<Vec<Entry>>,
    list: gtk::ListBox,
    count: gtk::Label,
    classes: Vec<(Class, gtk::CheckButton)>,
    limit: gtk::SpinButton,
    limit_label: gtk::Label,
    /// Team tournaments: the servants' limit, and the options that don't
    /// apply to teams (hidden then, as in VB).
    servant_row: gtk::Box,
    servant_limit: gtk::SpinButton,
    not_for_teams: Vec<gtk::Widget>,
    add_btn: gtk::Button,
    /// Whether the entries are teams of three (master, servant, servant).
    team_mode: Cell<bool>,
    no_limit: gtk::CheckButton,
    drones: gtk::CheckButton,
    lasers: gtk::CheckButton,
    move_and_shoot: gtk::CheckButton,
    low_energy: gtk::CheckButton,
    mac_scoring: gtk::CheckButton,
    circle: gtk::CheckButton,
    keep_log: gtk::CheckButton,
    duels: gtk::SpinButton,
    groups: gtk::SpinButton,
    results_path: RefCell<PathBuf>,
    results_label: gtk::Label,
    ask_overwrite: gtk::CheckButton,
    run: gtk::Button,
    /// Set while the window itself changes the options, so a class's
    /// preset doesn't flip the class to Custom.
    presetting: Cell<bool>,
    /// The robot samples folder, for Add Samples.
    samples_dir: PathBuf,
    on_ask_overwrite: Box<dyn Fn(bool)>,
}

impl Window {
    /// The rules for robots, or in a team tournament for masters or
    /// servants.
    fn rules(&self, servant: bool) -> Rules {
        let limit = if servant {
            &self.servant_limit
        } else {
            &self.limit
        };
        Rules {
            hardware_limit: (!self.no_limit.is_active()).then(|| limit.value() as u32),
            drones: self.drones.is_active(),
            lasers: self.lasers.is_active(),
        }
    }

    fn settings(&self) -> Settings {
        Settings {
            duels: self.duels.value() as u32,
            groups: self.groups.value() as u32,
            winners_circle: self.circle.is_active(),
            move_and_shoot: self.move_and_shoot.is_active(),
            allow_low_energy: self.low_energy.is_active(),
            mac_scoring: self.mac_scoring.is_active(),
        }
    }

    /// Shows `rules` in the options (after a fix chosen when adding).
    fn set_rules(&self, rules: Rules, servant: bool) {
        if let Some(limit) = rules.hardware_limit {
            let spin = if servant {
                &self.servant_limit
            } else {
                &self.limit
            };
            spin.set_value(f64::from(limit));
        }
        self.no_limit.set_active(rules.hardware_limit.is_none());
        self.drones.set_active(rules.drones);
        self.lasers.set_active(rules.lasers);
    }

    /// Picking a class sets its hardware limit (and the Winners' Circle).
    fn choose_class(&self, class: Class) {
        let Some((limit, circle)) = class.preset() else {
            return;
        };
        self.presetting.set(true);
        match limit {
            Some(l) => {
                self.limit.set_value(f64::from(l));
                self.no_limit.set_active(false);
            }
            None => self.no_limit.set_active(true),
        }
        if circle {
            self.circle.set_active(true);
        }
        if class == Class::Team {
            self.servant_limit
                .set_value(f64::from(Class::SERVANT_LIMIT));
        }
        self.presetting.set(false);
        self.limit.set_sensitive(!self.no_limit.is_active());
    }

    /// Team and the other classes enter different things: switching
    /// between them empties the list (VB did on choosing Team).
    fn set_team_mode(&self, on: bool) {
        self.servant_row.set_visible(on);
        for w in &self.not_for_teams {
            w.set_visible(!on);
        }
        self.add_btn.set_sensitive(!on);
        self.limit_label.set_text(if on {
            "Allowed Hardware Points for Masters"
        } else {
            "Allowed Hardware Points"
        });
        if self.team_mode.replace(on) != on {
            self.entries.borrow_mut().clear();
            self.refresh_list();
        }
    }

    /// Any option changed by hand makes the class Custom, as in VB.
    fn option_changed(&self) {
        self.limit.set_sensitive(!self.no_limit.is_active());
        self.servant_limit.set_sensitive(!self.no_limit.is_active());
        if self.presetting.get() {
            return;
        }
        if let Some((_, custom)) = self.classes.iter().find(|(c, _)| *c == Class::Custom) {
            custom.set_active(true);
        }
    }

    fn refresh_list(&self) {
        while let Some(row) = self.list.first_child() {
            self.list.remove(&row);
        }
        if self.team_mode.get() {
            for (t, team) in self.entries.borrow().chunks(3).enumerate() {
                let names: Vec<&str> = team.iter().map(|e| e.robot.name.as_str()).collect();
                let label = gtk::Label::new(Some(&format!(
                    "Team {}: {}    with {} and {}",
                    t + 1,
                    names[0],
                    names.get(1).unwrap_or(&""),
                    names.get(2).unwrap_or(&"")
                )));
                label.set_halign(gtk::Align::Start);
                label.set_tooltip_text(team[0].path.to_str());
                label.set_margin_start(6);
                label.set_margin_end(6);
                self.list.append(&label);
            }
            let n = self.entries.borrow().len() / 3;
            self.count.set_text(&format!(
                "{n} team{} entered",
                if n == 1 { "" } else { "s" }
            ));
            self.run.set_sensitive(n >= 2);
            return;
        }
        for e in self.entries.borrow().iter() {
            let points = hardware::points(&e.robot.hardware);
            let class = points.class().map_or("?", |c| c.label());
            let label = gtk::Label::new(Some(&format!(
                "{}    {} points, {class}",
                e.robot.name,
                match points {
                    Points::Total(n) => n.to_string(),
                    other => other.to_string(),
                }
            )));
            label.set_halign(gtk::Align::Start);
            label.set_tooltip_text(e.path.to_str());
            label.set_margin_start(6);
            label.set_margin_end(6);
            self.list.append(&label);
        }
        let n = self.entries.borrow().len();
        self.count.set_text(&format!(
            "{n} robot{} entered",
            if n == 1 { "" } else { "s" }
        ));
        self.run.set_sensitive(n >= 2);
    }

    /// Adds robots one by one, asking about each that breaks the rules.
    fn add_paths(self: &Rc<Self>, mut paths: VecDeque<PathBuf>) {
        let Some(path) = paths.pop_front() else {
            self.refresh_list();
            return;
        };
        let robot = match read_robot_file(&path) {
            Ok(robot) => robot,
            Err(e) => {
                let me = self.clone();
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                dialogs::show_message(
                    &self.window,
                    &format!(
                        "{} seems to be broken, and cannot be loaded.",
                        name.as_deref().unwrap_or("The robot")
                    ),
                    &e.to_string(),
                );
                glib::idle_add_local_once(move || me.add_paths(paths));
                return;
            }
        };
        let rules = self.rules(false);
        let Some(breach) = rules.check(&robot) else {
            self.entries.borrow_mut().push(Entry { robot, path });
            self.add_paths(paths);
            return;
        };
        let (fixed, fix_label) = rules.fix(breach);
        let dialog = gtk::AlertDialog::builder()
            .message(format!(
                "The robot {} doesn't follow the chosen set of rules.",
                robot.name
            ))
            .detail(format!(
                "{}\nDo you want to allow it to compete in the tournament anyway?",
                breach.message()
            ))
            .buttons(["Don't Add", "Add Anyway", fix_label])
            .cancel_button(0)
            .default_button(1)
            .modal(true)
            .build();
        let me = self.clone();
        dialog.choose(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |answer| {
                match answer {
                    Ok(1) => me.entries.borrow_mut().push(Entry { robot, path }),
                    Ok(2) => {
                        // Change the rules, then check this robot again.
                        me.set_rules(fixed, false);
                        paths.push_front(path);
                    }
                    _ => {}
                }
                me.add_paths(paths);
            },
        );
    }

    /// Adds teams one member at a time, asking about each that breaks the
    /// rules (masters and servants have their own limits). A team goes in
    /// only if all three do; `pending` holds the members accepted so far.
    fn add_teams(self: &Rc<Self>, mut teams: VecDeque<TeamFiles>, mut pending: Vec<Entry>) {
        if pending.len() == 3 {
            self.entries.borrow_mut().append(&mut pending);
            teams.pop_front();
        }
        let Some(team) = teams.front().cloned() else {
            self.refresh_list();
            return;
        };
        let servant = !pending.is_empty();
        let path = team[pending.len()].clone();
        let robot = match read_robot_file(&path) {
            Ok(robot) => robot,
            Err(e) => {
                dialogs::show_message(
                    &self.window,
                    &format!(
                        "{} seems to be broken, and cannot be loaded.",
                        path.display()
                    ),
                    &e.to_string(),
                );
                teams.pop_front();
                let me = self.clone();
                glib::idle_add_local_once(move || me.add_teams(teams, Vec::new()));
                return;
            }
        };
        let rules = self.rules(servant);
        let Some(breach) = rules.check(&robot) else {
            pending.push(Entry { robot, path });
            self.add_teams(teams, pending);
            return;
        };
        let (fixed, fix_label) = rules.fix(breach);
        let role = if servant { "servant" } else { "master" };
        let dialog = gtk::AlertDialog::builder()
            .message(format!(
                "The {role} {} doesn't follow the chosen set of rules.",
                robot.name
            ))
            .detail(format!(
                "{}\nDo you want to allow it to compete in the tournament anyway? \
                 Without it, its team can't enter.",
                breach.message()
            ))
            .buttons(["Leave the Team Out", "Add Anyway", fix_label])
            .cancel_button(0)
            .default_button(1)
            .modal(true)
            .build();
        let me = self.clone();
        dialog.choose(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |answer| {
                match answer {
                    Ok(1) => pending.push(Entry { robot, path }),
                    // Change the rules, then check this robot again.
                    Ok(2) => me.set_rules(fixed, servant),
                    _ => {
                        teams.pop_front();
                        pending.clear();
                    }
                }
                me.add_teams(teams, pending);
            },
        );
    }

    fn add_robots(self: &Rc<Self>) {
        let dialog = robot_dialog("Add Robots");
        let me = self.clone();
        dialog.open_multiple(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |result| {
                let Ok(files) = result else { return };
                let paths: VecDeque<PathBuf> = (0..files.n_items())
                    .filter_map(|i| files.item(i)?.downcast::<gio::File>().ok()?.path())
                    .collect();
                me.add_paths(paths);
            },
        );
    }

    /// Adds every robot in a folder (VB's Add Directory), or in a team
    /// tournament every team whose master is there.
    fn add_folder_robots(self: &Rc<Self>, dir: &Path) {
        if self.team_mode.get() {
            let (teams, problems) = find_teams(dir);
            if !problems.is_empty() {
                dialogs::show_message(
                    &self.window,
                    "Some teams can't run",
                    &format!("{}\n\n{TEAM_TAG_HELP}", problems.join("\n")),
                );
            } else if teams.is_empty() {
                dialogs::show_message(
                    &self.window,
                    "No team masters there",
                    &format!("{}\n\n{TEAM_TAG_HELP}", dir.display()),
                );
            }
            self.add_teams(teams.into(), Vec::new());
            return;
        }
        let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| is_robot_file(p))
            .collect();
        paths.sort();
        if paths.is_empty() {
            dialogs::show_message(&self.window, "No robots there", &dir.display().to_string());
        }
        self.add_paths(paths.into());
    }

    fn add_folder(self: &Rc<Self>) {
        let dialog = gtk::FileDialog::builder()
            .title("Add Folder")
            .modal(true)
            .build();
        let me = self.clone();
        dialog.select_folder(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |result| {
                if let Some(dir) = result.ok().and_then(|f| f.path()) {
                    me.add_folder_robots(&dir);
                }
            },
        );
    }

    fn remove_selected(&self) {
        let Some(row) = self.list.selected_row() else {
            return;
        };
        let i = row.index() as usize;
        // A team goes as a whole.
        let size = if self.team_mode.get() { 3 } else { 1 };
        let start = i * size;
        if start + size <= self.entries.borrow().len() {
            self.entries.borrow_mut().drain(start..start + size);
        }
        self.refresh_list();
        let n = self.entries.borrow().len() / size;
        if n > 0 {
            self.list
                .select_row(self.list.row_at_index(i.min(n - 1) as i32).as_ref());
        }
    }

    fn change_results_path(self: &Rc<Self>) {
        let current = self.results_path.borrow().clone();
        let dialog = gtk::FileDialog::builder()
            .title("Save Tournament Results")
            .modal(true)
            .initial_name(
                current
                    .file_name()
                    .map_or("Tournament Results.txt".into(), |n| {
                        n.to_string_lossy().into_owned()
                    }),
            )
            .build();
        if let Some(dir) = current.parent() {
            dialog.set_initial_folder(Some(&gio::File::for_path(dir)));
        }
        let me = self.clone();
        dialog.save(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |result| {
                if let Some(path) = result.ok().and_then(|f| f.path()) {
                    me.results_label.set_text(&path.display().to_string());
                    *me.results_path.borrow_mut() = path;
                }
            },
        );
    }

    /// Run!: VB's checks, then the tournament.
    fn run(self: &Rc<Self>) {
        let n = self.entries.borrow().len();
        let settings = self.settings();
        if self.team_mode.get() {
            match settings.check_teams(n / 3) {
                Ok(()) => self.run_checked_file(),
                Err(message) => {
                    dialogs::show_message(&self.window, "Can't run the tournament", message)
                }
            }
            return;
        }
        if let Err(message) = settings.check(n) {
            dialogs::show_message(&self.window, "Can't run the tournament", message);
            return;
        }
        if settings.winners_circle && !Settings::circle_possible(n) {
            let me = self.clone();
            dialogs::confirm(
                &self.window,
                "Can't run with a Winners' Circle",
                "You must have at least 7 robots to run a tournament with a Winners' Circle. \
                 Do you want to run without the Winners' Circle?",
                "Run Without",
                move || {
                    me.circle.set_active(false);
                    me.run_checked_file();
                },
            );
            return;
        }
        self.run_checked_file();
    }

    fn run_checked_file(self: &Rc<Self>) {
        let path = self.results_path.borrow().clone();
        if path.exists() && self.ask_overwrite.is_active() {
            let me = self.clone();
            dialogs::confirm(
                &self.window,
                "Save Tournament Results",
                &format!(
                    "A file with the name {} already exists. Do you want to replace it?",
                    path.display()
                ),
                "Replace",
                move || me.start(),
            );
            return;
        }
        self.start();
    }

    fn start(self: &Rc<Self>) {
        let robots: Vec<Robot> = self
            .entries
            .borrow()
            .iter()
            .map(|e| e.robot.clone())
            .collect();
        let seed = glib::random_int();
        let runner = if self.team_mode.get() {
            let teams = robots.as_chunks::<3>().0.to_vec();
            Runner::new_teams(teams, self.settings(), seed)
        } else {
            Runner::new(robots, self.settings(), seed)
        };
        let runner = if self.keep_log.is_active() {
            runner.keep_log()
        } else {
            runner
        };
        run_with_progress(
            &self.window,
            "Tournament",
            runner,
            self.results_path.borrow().clone(),
        );
    }
}

fn robot_dialog(title: &str) -> gtk::FileDialog {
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

/// Where the battle log goes: beside the results, named after them.
pub fn log_path(results_path: &Path) -> PathBuf {
    let stem = results_path
        .file_stem()
        .map_or("Results".into(), |s| s.to_string_lossy().into_owned());
    results_path.with_file_name(format!("{stem} - Log.txt"))
}

/// Runs a tournament or test, showing which battle it is on, with a Stop
/// button; at the end it saves the results to `results_path` (and the
/// runner's log beside them, if it keeps one) and shows them. `title`
/// names the window.
pub fn run_with_progress<P: Plan + 'static>(
    parent: &gtk::Window,
    title: &str,
    runner: Runner<P>,
    results_path: PathBuf,
) {
    let window = gtk::Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .resizable(false)
        .deletable(false)
        .build();
    let main_box = gtk::Box::new(gtk::Orientation::Vertical, 10);
    for m in [14, 18] {
        main_box.set_margin_top(m);
        main_box.set_margin_bottom(m);
    }
    main_box.set_margin_start(18);
    main_box.set_margin_end(18);
    let caption = gtk::Label::new(Some("Starting…"));
    caption.set_halign(gtk::Align::Start);
    caption.set_width_chars(56);
    caption.set_xalign(0.0);
    main_box.append(&caption);
    let bar = gtk::ProgressBar::new();
    bar.set_show_text(true);
    main_box.append(&bar);
    let elapsed = gtk::Label::new(None);
    elapsed.set_halign(gtk::Align::Start);
    elapsed.add_css_class("dim-label");
    main_box.append(&elapsed);
    let stop = gtk::Button::with_label(format!("Stop {title}").as_str());
    stop.set_halign(gtk::Align::End);
    stop.add_css_class("destructive-action");
    main_box.append(&stop);
    window.set_child(Some(&main_box));
    window.present();

    let names = runner.entry_names();
    let runner = Rc::new(RefCell::new(runner));
    let stopped = Rc::new(Cell::new(false));
    let started = Instant::now();
    {
        let (window, stopped) = (window.clone(), stopped.clone());
        let question = format!("Stop the {title}");
        stop.connect_clicked(move |_| {
            let (window, stopped) = (window.clone(), stopped.clone());
            dialogs::confirm(
                &window.clone(),
                &question,
                "Are you sure?",
                "Stop",
                move || {
                    stopped.set(true);
                    window.close();
                },
            );
        });
    }
    let parent = parent.clone();
    glib::timeout_add_local(Duration::from_millis(1), move || {
        if stopped.get() {
            return glib::ControlFlow::Break;
        }
        // Keep the window responsive: fight for a frame's worth of time.
        let status = runner.borrow_mut().work(Duration::from_millis(30));
        match status {
            Status::Running {
                label,
                battles_done,
                total,
            } => {
                caption.set_text(&label);
                let fraction = if total == 0 {
                    0.0
                } else {
                    battles_done as f64 / total as f64
                };
                bar.set_fraction(fraction.min(1.0));
                bar.set_text(Some(&format!("Battle {battles_done} of {total}")));
                elapsed.set_text(&format!(
                    "Running for {}",
                    format_duration(started.elapsed())
                ));
                glib::ControlFlow::Continue
            }
            Status::Done(results) => {
                window.close();
                let minutes = started.elapsed().as_secs_f64() / 60.0;
                let completed = glib::DateTime::now_local()
                    .and_then(|t| t.format("%x, %X"))
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                let text = results.file_text(&names, &completed, minutes);
                let saved = std::fs::write(&results_path, &text)
                    .map(|_| results_path.clone())
                    .map_err(|e| format!("Could not save {}: {e}", results_path.display()));
                let log = runner.borrow().log().map(|battles| {
                    let path = log_path(&results_path);
                    std::fs::write(&path, log_text(battles))
                        .map(|_| path.clone())
                        .map_err(|e| format!("Could not save {}: {e}", path.display()))
                });
                create_tournament_results_window(
                    &parent,
                    &results.report(&names),
                    &text,
                    saved,
                    log,
                )
                .present();
                glib::ControlFlow::Break
            }
        }
    });
}

fn format_duration(d: Duration) -> String {
    let s = d.as_secs();
    if s < 60 {
        format!("{s} s")
    } else {
        format!("{} min {} s", s / 60, s % 60)
    }
}

/// Opens the Tournament window. `samples_dir` holds the bundled robots;
/// results go to `results_path` unless changed; `ask_overwrite` is the
/// saved "Ask before overwriting" choice, and `on_ask_overwrite` saves a
/// new one.
pub fn create_tournament_window(
    parent: &impl IsA<gtk::Window>,
    samples_dir: PathBuf,
    results_path: PathBuf,
    ask_overwrite: bool,
    on_ask_overwrite: impl Fn(bool) + 'static,
) -> gtk::Window {
    let window = gtk::Window::builder()
        .title("Tournament")
        .transient_for(parent)
        .default_width(820)
        .default_height(560)
        .build();
    let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
    for m in [14, 18] {
        root.set_margin_top(m);
        root.set_margin_bottom(m);
    }
    root.set_margin_start(18);
    root.set_margin_end(18);
    let columns = gtk::Box::new(gtk::Orientation::Horizontal, 24);
    columns.set_vexpand(true);
    root.append(&columns);

    // ---- Left: type and options ----
    let left = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let heading = |text: &str| {
        let l = gtk::Label::new(None);
        l.set_markup(&format!("<b>{text}</b>"));
        l.set_halign(gtk::Align::Start);
        l
    };
    left.append(&heading("Type"));
    let mut group: Option<gtk::CheckButton> = None;
    let classes: Vec<(Class, gtk::CheckButton)> = Class::ALL
        .iter()
        .map(|&class| {
            let b = gtk::CheckButton::with_label(class.label());
            if let Some(g) = &group {
                b.set_group(Some(g));
            } else {
                group = Some(b.clone());
            }
            b.set_active(class == Class::Mortal);
            left.append(&b);
            (class, b)
        })
        .collect();
    let options_heading = heading("Custom Options");
    options_heading.set_margin_top(8);
    left.append(&options_heading);
    let limit_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let limit_label = gtk::Label::new(Some("Allowed Hardware Points"));
    limit_row.append(&limit_label);
    let limit = gtk::SpinButton::with_range(0.0, 99.0, 1.0);
    limit.set_value(9.0);
    limit_row.append(&limit);
    left.append(&limit_row);
    let servant_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    servant_row.append(&gtk::Label::new(Some(
        "Allowed Hardware Points for Servants",
    )));
    let servant_limit = gtk::SpinButton::with_range(0.0, 99.0, 1.0);
    servant_limit.set_value(f64::from(Class::SERVANT_LIMIT));
    servant_row.append(&servant_limit);
    servant_row.set_visible(false);
    left.append(&servant_row);
    let check = |label: &str, on: bool| {
        let b = gtk::CheckButton::with_label(label);
        b.set_active(on);
        left.append(&b);
        b
    };
    let no_limit = check("No Hardware Points Limit", false);
    let drones = check("Allow Drones", false);
    let lasers = check("Allow Lasers", true);
    let move_and_shoot = check("Allow Move and Shoot", false);
    let low_energy = check("Allow -200 > Energy", false);
    let mac_scoring = check("Mac Scoring (4.5.2)", false);
    let circle = check("Winners' Circle", true);
    let rounds = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(8)
        .margin_top(8)
        .build();
    let spin_row = |row: i32, label: &str, value: f64| {
        let l = gtk::Label::new(Some(label));
        l.set_halign(gtk::Align::Start);
        let spin = gtk::SpinButton::with_range(0.0, 1000.0, 1.0);
        spin.set_value(value);
        rounds.attach(&l, 0, row, 1, 1);
        rounds.attach(&spin, 1, row, 1, 1);
        rounds.attach(&gtk::Label::new(Some("times")), 2, row, 1, 1);
        spin
    };
    let duels = spin_row(0, "Duels - each robot meets each other", 10.0);
    let groups = spin_row(1, "Group Rounds - each robot fights in groups", 6.0);
    left.append(&rounds);
    columns.append(&left);
    // Group rounds and the Winners' Circle aren't for teams.
    let mut not_for_teams: Vec<gtk::Widget> =
        (0..3).filter_map(|c| rounds.child_at(c, 1)).collect();
    not_for_teams.push(circle.clone().upcast());

    // ---- Right: robots ----
    let right = gtk::Box::new(gtk::Orientation::Vertical, 6);
    right.set_hexpand(true);
    right.append(&heading("Choose Robots"));
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::Single);
    let scroller = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .min_content_height(240)
        .build();
    scroller.add_css_class("frame");
    right.append(&scroller);
    let count = gtk::Label::new(None);
    count.set_halign(gtk::Align::Start);
    count.add_css_class("dim-label");
    right.append(&count);
    let robot_buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let add = gtk::Button::with_label("Add Robots…");
    let add_dir = gtk::Button::with_label("Add Folder…");
    let add_samples = gtk::Button::with_label("Add Samples");
    let remove = gtk::Button::with_label("Remove");
    let remove_all = gtk::Button::with_label("Remove All");
    for b in [&add, &add_dir, &add_samples, &remove, &remove_all] {
        robot_buttons.append(b);
    }
    right.append(&robot_buttons);
    columns.append(&right);

    // ---- Bottom: results file and Run ----
    let file_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    file_row.append(&gtk::Label::new(Some("Results will be saved in")));
    let path = results_path;
    let results_label = gtk::Label::new(Some(&path.display().to_string()));
    results_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    results_label.set_hexpand(true);
    results_label.set_xalign(0.0);
    file_row.append(&results_label);
    let change = gtk::Button::with_label("Change…");
    file_row.append(&change);
    root.append(&file_row);
    let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let ask = gtk::CheckButton::with_label("Ask before overwriting results file");
    ask.set_active(ask_overwrite);
    bottom.append(&ask);
    let keep_log = gtk::CheckButton::with_label("Save a Log of Every Battle");
    keep_log.set_tooltip_text(Some(
        "Who killed whom and when, with each robot's points, in a file beside the results",
    ));
    keep_log.set_hexpand(true);
    bottom.append(&keep_log);
    let close = gtk::Button::with_label("Close");
    let run = gtk::Button::with_label("Run!");
    run.add_css_class("suggested-action");
    bottom.append(&close);
    bottom.append(&run);
    root.append(&bottom);
    window.set_child(Some(&root));

    let w = Rc::new(Window {
        window: window.clone(),
        entries: RefCell::new(Vec::new()),
        list,
        count,
        classes,
        limit,
        limit_label,
        servant_row,
        servant_limit,
        not_for_teams,
        add_btn: add.clone(),
        team_mode: Cell::new(false),
        no_limit,
        drones,
        lasers,
        move_and_shoot,
        low_energy,
        mac_scoring,
        circle,
        keep_log,
        duels,
        groups,
        results_path: RefCell::new(path),
        results_label,
        ask_overwrite: ask.clone(),
        run: run.clone(),
        presetting: Cell::new(false),
        samples_dir,
        on_ask_overwrite: Box::new(on_ask_overwrite),
    });
    w.refresh_list();

    for (class, button) in &w.classes {
        let (me, class) = (w.clone(), *class);
        button.connect_toggled(move |b| {
            if b.is_active() {
                me.choose_class(class);
                // Custom keeps whatever is entered, teams or robots.
                if class != Class::Custom {
                    me.set_team_mode(class == Class::Team);
                }
            }
        });
    }
    for b in [
        &w.no_limit,
        &w.drones,
        &w.lasers,
        &w.move_and_shoot,
        &w.low_energy,
        &w.mac_scoring,
    ] {
        let me = w.clone();
        b.connect_toggled(move |_| me.option_changed());
    }
    for spin in [&w.limit, &w.servant_limit] {
        let me = w.clone();
        spin.connect_value_changed(move |_| me.option_changed());
    }
    let on = |button: &gtk::Button, f: fn(&Rc<Window>)| {
        let me = w.clone();
        button.connect_clicked(move |_| f(&me));
    };
    on(&add, Window::add_robots);
    on(&add_dir, Window::add_folder);
    on(&add_samples, |me| {
        let dir = me.samples_dir.clone();
        me.add_folder_robots(&dir);
    });
    on(&remove, |me| me.remove_selected());
    on(&remove_all, |me| {
        me.entries.borrow_mut().clear();
        me.refresh_list();
    });
    on(&change, Window::change_results_path);
    on(&run, Window::run);
    {
        let window = window.clone();
        close.connect_clicked(move |_| window.close());
    }
    {
        let me = w.clone();
        ask.connect_toggled(move |b| (me.on_ask_overwrite)(b.is_active()));
    }
    window
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_goes_beside_the_results() {
        assert_eq!(
            log_path(Path::new("/docs/Tournament Results.txt")),
            Path::new("/docs/Tournament Results - Log.txt")
        );
        assert_eq!(
            log_path(Path::new("/docs/Test Results - Carne.txt")),
            Path::new("/docs/Test Results - Carne - Log.txt")
        );
    }
}
