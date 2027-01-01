//! The Test Robot window (VB's `TestTourney`): pick a robot (or a team's
//! master) to test, the opponents to test it against, how many duels and
//! group rounds, and where the results go. The test itself is
//! `crate::robot_test`.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gio, glib};
use gtk4 as gtk;

use crate::arena::rng::Rng;
use crate::arena::robot::{Robot, is_robot_file, read_robot_file};
use crate::robot_test::{Test, check};
use crate::tournament::{Runner, Settings, TEAM_TAG_HELP, TeamFiles, find_teams, team_of};
use crate::ui::arena_view::{self, RobotIcons};
use crate::ui::dialogs;
use crate::ui::tournament::run_with_progress;

/// A robot, or a team (master first), with the files it came from.
struct Side {
    robots: Vec<Robot>,
    paths: Vec<PathBuf>,
}

impl Side {
    fn name(&self) -> &str {
        self.robots.first().map_or("", |r| r.name.as_str())
    }

    fn load(paths: &[PathBuf]) -> Result<Self, String> {
        let robots = paths
            .iter()
            .map(|p| read_robot_file(p).map_err(|e| format!("{}: {e}", p.display())))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            robots,
            paths: paths.to_vec(),
        })
    }
}

struct Window {
    window: gtk::Window,
    tested: RefCell<Option<Side>>,
    opponents: RefCell<Vec<Side>>,
    teams: Cell<bool>,
    who: gtk::Label,
    picture: gtk::DrawingArea,
    list: gtk::ListBox,
    count: gtk::Label,
    duels: gtk::SpinButton,
    groups: gtk::SpinButton,
    group_row: Vec<gtk::Widget>,
    add_btn: gtk::Button,
    move_and_shoot: gtk::CheckButton,
    mac_scoring: gtk::CheckButton,
    results_path: RefCell<Option<PathBuf>>,
    results_label: gtk::Label,
    change: gtk::Button,
    ask_overwrite: gtk::CheckButton,
    keep_log: gtk::CheckButton,
    run: gtk::Button,
    samples_dir: PathBuf,
    results_dir: PathBuf,
    icons_dir: PathBuf,
}

impl Window {
    fn settings(&self) -> Settings {
        Settings {
            duels: self.duels.value() as u32,
            groups: if self.teams.get() {
                0
            } else {
                self.groups.value() as u32
            },
            winners_circle: false,
            move_and_shoot: self.move_and_shoot.is_active(),
            allow_low_energy: false,
            mac_scoring: self.mac_scoring.is_active(),
        }
    }

    fn refresh(&self) {
        let tested = self.tested.borrow();
        match tested.as_ref() {
            Some(side) if self.teams.get() => self.who.set_text(&format!(
                "The team of {} (with {} and {}) is chosen for testing",
                side.name(),
                side.robots[1].name,
                side.robots[2].name
            )),
            Some(side) => self
                .who
                .set_text(&format!("The robot {} is chosen for testing", side.name())),
            None => self.who.set_text(if self.teams.get() {
                "No team is chosen for testing"
            } else {
                "No robot is chosen for testing"
            }),
        }
        self.picture.queue_draw();
        let path = self.results_path.borrow();
        self.results_label.set_text(
            &path
                .as_ref()
                .map_or(String::new(), |p| p.display().to_string()),
        );
        self.change.set_sensitive(tested.is_some());

        while let Some(row) = self.list.first_child() {
            self.list.remove(&row);
        }
        for side in self.opponents.borrow().iter() {
            let text = if self.teams.get() {
                format!(
                    "{}    with {} and {}",
                    side.name(),
                    side.robots[1].name,
                    side.robots[2].name
                )
            } else {
                side.name().to_string()
            };
            let label = gtk::Label::new(Some(&text));
            label.set_halign(gtk::Align::Start);
            label.set_tooltip_text(side.paths[0].to_str());
            label.set_margin_start(6);
            label.set_margin_end(6);
            self.list.append(&label);
        }
        let n = self.opponents.borrow().len();
        let what = if self.teams.get() { "team" } else { "robot" };
        self.count.set_text(&format!(
            "{n} opposing {what}{}",
            if n == 1 { "" } else { "s" }
        ));
        self.run.set_sensitive(tested.is_some() && n > 0);
    }

    /// Robots and teams switch places: each mode has its own list (VB
    /// emptied it on choosing Teams).
    fn set_teams(&self, on: bool) {
        if self.teams.replace(on) == on {
            return;
        }
        for w in &self.group_row {
            w.set_visible(!on);
        }
        self.add_btn.set_sensitive(!on);
        self.tested.borrow_mut().take();
        self.results_path.borrow_mut().take();
        self.opponents.borrow_mut().clear();
        self.refresh();
    }

    /// Chooses the robot in `path` (or the team it leads) for testing.
    fn choose_tested(self: &Rc<Self>, path: &Path) {
        let paths: Vec<PathBuf> = if self.teams.get() {
            match team_of(path) {
                Some(Ok(team)) => team.to_vec(),
                Some(Err(problem)) => {
                    dialogs::show_message(
                        &self.window,
                        "Can't test this team",
                        &format!("{problem}\n\n{TEAM_TAG_HELP}"),
                    );
                    return;
                }
                None => {
                    dialogs::show_message(
                        &self.window,
                        "Choose a team's master",
                        &format!(
                            "To choose a team for testing, choose the master of that team.\n\n{TEAM_TAG_HELP}"
                        ),
                    );
                    return;
                }
            }
        } else {
            vec![path.to_path_buf()]
        };
        match Side::load(&paths) {
            Ok(side) => {
                *self.results_path.borrow_mut() = Some(
                    self.results_dir
                        .join(format!("Test Results - {}.txt", side.name())),
                );
                *self.tested.borrow_mut() = Some(side);
                // It can't be its own opponent.
                self.opponents
                    .borrow_mut()
                    .retain(|o| o.paths[0] != paths[0]);
                self.refresh();
            }
            Err(e) => dialogs::show_message(
                &self.window,
                "The robot seems to be broken, and cannot be loaded.",
                &e,
            ),
        }
    }

    fn is_tested(&self, path: &Path) -> bool {
        self.tested
            .borrow()
            .as_ref()
            .is_some_and(|t| t.paths[0] == path)
    }

    /// Adds robot files (or teams, by their masters) as opponents.
    fn add_opponents(&self, paths: Vec<PathBuf>) {
        let mut broken = Vec::new();
        for path in paths {
            if self.is_tested(&path) {
                continue;
            }
            match Side::load(&[path]) {
                Ok(side) => self.opponents.borrow_mut().push(side),
                Err(e) => broken.push(e),
            }
        }
        self.refresh();
        if !broken.is_empty() {
            dialogs::show_message(
                &self.window,
                "Some robots seem to be broken, and cannot be loaded.",
                &broken.join("\n"),
            );
        }
    }

    fn add_teams(&self, teams: Vec<TeamFiles>) {
        let mut broken = Vec::new();
        for team in teams {
            if self.is_tested(&team[0]) {
                continue;
            }
            match Side::load(&team) {
                Ok(side) => self.opponents.borrow_mut().push(side),
                Err(e) => broken.push(e),
            }
        }
        self.refresh();
        if !broken.is_empty() {
            dialogs::show_message(
                &self.window,
                "Some robots seem to be broken, and cannot be loaded.",
                &broken.join("\n"),
            );
        }
    }

    /// Every robot in `dir` (or every team led from there) as opponents,
    /// except the one being tested (VB's "Choose all as opponents").
    fn add_folder_robots(&self, dir: &Path) {
        if self.teams.get() {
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
            self.add_teams(teams);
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
        self.add_opponents(paths);
    }

    fn choose_tested_file(self: &Rc<Self>) {
        let title = if self.teams.get() {
            "Choose a Team's Master to Test"
        } else {
            "Choose a Robot to Test"
        };
        let me = self.clone();
        robot_dialog(title).open(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |result| {
                if let Some(path) = result.ok().and_then(|f| f.path()) {
                    me.choose_tested(&path);
                }
            },
        );
    }

    fn add_robot_files(self: &Rc<Self>) {
        let me = self.clone();
        robot_dialog("Choose Opponents").open_multiple(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |result| {
                let Ok(files) = result else { return };
                let paths = (0..files.n_items())
                    .filter_map(|i| files.item(i)?.downcast::<gio::File>().ok()?.path())
                    .collect();
                me.add_opponents(paths);
            },
        );
    }

    fn add_folder(self: &Rc<Self>) {
        let dialog = gtk::FileDialog::builder()
            .title("Choose All in a Folder as Opponents")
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
        if i < self.opponents.borrow().len() {
            self.opponents.borrow_mut().remove(i);
        }
        self.refresh();
        let n = self.opponents.borrow().len();
        if n > 0 {
            self.list
                .select_row(self.list.row_at_index(i.min(n - 1) as i32).as_ref());
        }
    }

    fn change_results_path(self: &Rc<Self>) {
        let Some(current) = self.results_path.borrow().clone() else {
            return;
        };
        let dialog = gtk::FileDialog::builder()
            .title("Save Test Results")
            .modal(true)
            .initial_name(current.file_name().map_or("Test Results.txt".into(), |n| {
                n.to_string_lossy().into_owned()
            }))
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
                    *me.results_path.borrow_mut() = Some(path);
                    me.refresh();
                }
            },
        );
    }

    fn run(self: &Rc<Self>) {
        if self.tested.borrow().is_none() {
            return;
        }
        let settings = self.settings();
        if let Err(message) = check(&settings, self.opponents.borrow().len(), self.teams.get()) {
            dialogs::show_message(&self.window, "Can't run the test", message);
            return;
        }
        let Some(path) = self.results_path.borrow().clone() else {
            return;
        };
        if path.exists() && self.ask_overwrite.is_active() {
            let me = self.clone();
            dialogs::confirm(
                &self.window,
                "Save Test Results",
                &format!(
                    "A file with the name {} already exists. Do you want to replace it?",
                    path.display()
                ),
                "Replace",
                move || me.start(path),
            );
            return;
        }
        self.start(path);
    }

    fn start(&self, results_path: PathBuf) {
        let tested = self.tested.borrow();
        let Some(tested) = tested.as_ref() else {
            return;
        };
        let opponents = self.opponents.borrow();
        let robots: Vec<Robot> = std::iter::once(tested)
            .chain(opponents.iter())
            .flat_map(|side| side.robots.iter().cloned())
            .collect();
        let mut rng = Rng::new(glib::random_int());
        let plan = Test::new(opponents.len(), self.teams.get(), self.settings(), &mut rng);
        let runner = Runner::with(plan, robots, rng);
        let runner = if self.keep_log.is_active() {
            runner.keep_log()
        } else {
            runner
        };
        run_with_progress(&self.window, "Test", runner, results_path);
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

/// Opens the Test Robot window. `tested` is a robot file to start with
/// (the main window's selected robot, if it has one); `samples_dir` holds
/// the bundled robots; results are saved in `results_dir` unless changed.
/// `ask_overwrite` is the saved "Ask before overwriting" choice, and
/// `on_ask_overwrite` saves a new one.
pub fn create_test_robot_window(
    parent: &impl IsA<gtk::Window>,
    tested: Option<PathBuf>,
    samples_dir: PathBuf,
    results_dir: PathBuf,
    icons_dir: PathBuf,
    ask_overwrite: bool,
    on_ask_overwrite: impl Fn(bool) + 'static,
) -> gtk::Window {
    let window = gtk::Window::builder()
        .title("Test Robot")
        .transient_for(parent)
        .default_width(720)
        .default_height(560)
        .build();
    let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
    for m in [14, 18] {
        root.set_margin_top(m);
        root.set_margin_bottom(m);
    }
    root.set_margin_start(18);
    root.set_margin_end(18);

    // ---- What to test ----
    let mode_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let normal = gtk::CheckButton::with_label("Robot");
    let team = gtk::CheckButton::with_label("Team");
    team.set_group(Some(&normal));
    normal.set_active(true);
    mode_row.append(&gtk::Label::new(Some("Test a")));
    mode_row.append(&normal);
    mode_row.append(&team);
    root.append(&mode_row);
    let tested_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let picture = gtk::DrawingArea::builder()
        .content_width(32)
        .content_height(32)
        .valign(gtk::Align::Center)
        .build();
    tested_row.append(&picture);
    let who = gtk::Label::new(None);
    who.set_hexpand(true);
    who.set_xalign(0.0);
    who.set_wrap(true);
    tested_row.append(&who);
    let choose = gtk::Button::with_label("Choose…");
    choose.set_valign(gtk::Align::Center);
    tested_row.append(&choose);
    root.append(&tested_row);

    // ---- Opponents ----
    let heading = gtk::Label::new(None);
    heading.set_markup("<b>Test against</b>");
    heading.set_halign(gtk::Align::Start);
    root.append(&heading);
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::Single);
    let scroller = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .min_content_height(180)
        .build();
    scroller.add_css_class("frame");
    root.append(&scroller);
    let count = gtk::Label::new(None);
    count.set_halign(gtk::Align::Start);
    count.add_css_class("dim-label");
    root.append(&count);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let add = gtk::Button::with_label("Add Opponents…");
    let add_dir = gtk::Button::with_label("Add Folder…");
    let add_samples = gtk::Button::with_label("Add Samples");
    let remove = gtk::Button::with_label("Remove");
    let remove_all = gtk::Button::with_label("Remove All");
    for b in [&add, &add_dir, &add_samples, &remove, &remove_all] {
        buttons.append(b);
    }
    root.append(&buttons);

    // ---- Rounds and options ----
    let grid = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(8)
        .margin_top(6)
        .build();
    let spin_row = |row: i32, label: &str| {
        let l = gtk::Label::new(Some(label));
        l.set_halign(gtk::Align::Start);
        // VB's defaults, and its limit.
        let spin = gtk::SpinButton::with_range(0.0, 32767.0, 1.0);
        spin.set_value(20.0);
        let times = gtk::Label::new(Some("times"));
        grid.attach(&l, 0, row, 1, 1);
        grid.attach(&spin, 1, row, 1, 1);
        grid.attach(&times, 2, row, 1, 1);
        (spin, vec![l.upcast::<gtk::Widget>(), times.upcast()])
    };
    let (duels, _) = spin_row(0, "Duels - the tested robot meets each opponent");
    let (groups, mut group_row) = spin_row(1, "Group Rounds - with five opponents at a time");
    group_row.push(groups.clone().upcast());
    let move_and_shoot = gtk::CheckButton::with_label("Allow Move and Shoot");
    let mac_scoring = gtk::CheckButton::with_label("Mac Scoring (4.5.2)");
    grid.attach(&move_and_shoot, 3, 0, 1, 1);
    grid.attach(&mac_scoring, 3, 1, 1, 1);
    move_and_shoot.set_margin_start(24);
    mac_scoring.set_margin_start(24);
    root.append(&grid);

    // ---- Results and Run ----
    let file_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    file_row.append(&gtk::Label::new(Some("Results will be saved in")));
    let results_label = gtk::Label::new(None);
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
    let run = gtk::Button::with_label("Run");
    run.add_css_class("suggested-action");
    bottom.append(&close);
    bottom.append(&run);
    root.append(&bottom);
    window.set_child(Some(&root));

    let w = Rc::new(Window {
        window: window.clone(),
        tested: RefCell::new(None),
        opponents: RefCell::new(Vec::new()),
        teams: Cell::new(false),
        who,
        picture: picture.clone(),
        list,
        count,
        duels,
        groups,
        group_row,
        add_btn: add.clone(),
        move_and_shoot,
        mac_scoring,
        results_path: RefCell::new(None),
        results_label,
        change: change.clone(),
        ask_overwrite: ask.clone(),
        keep_log,
        run: run.clone(),
        samples_dir,
        results_dir,
        icons_dir,
    });
    {
        let me = Rc::downgrade(&w);
        picture.set_draw_func(move |_, cr, width, height| {
            let Some(me) = me.upgrade() else { return };
            let tested = me.tested.borrow();
            let Some(robot) = tested.as_ref().and_then(|t| t.robots.first()) else {
                return;
            };
            if let Some(icon) = RobotIcons::load(robot, 0, &me.icons_dir).get(0) {
                arena_view::draw_thumbnail(cr, icon, width, height);
            }
        });
    }
    w.refresh();
    if let Some(path) = tested {
        w.choose_tested(&path);
    }

    {
        let me = w.clone();
        team.connect_toggled(move |b| me.set_teams(b.is_active()));
    }
    let on = |button: &gtk::Button, f: fn(&Rc<Window>)| {
        let me = w.clone();
        button.connect_clicked(move |_| f(&me));
    };
    on(&choose, Window::choose_tested_file);
    on(&add, Window::add_robot_files);
    on(&add_dir, Window::add_folder);
    on(&add_samples, |me| {
        let dir = me.samples_dir.clone();
        me.add_folder_robots(&dir);
    });
    on(&remove, |me| me.remove_selected());
    on(&remove_all, |me| {
        me.opponents.borrow_mut().clear();
        me.refresh();
    });
    on(&change, Window::change_results_path);
    on(&run, Window::run);
    {
        let window = window.clone();
        close.connect_clicked(move |_| window.close());
    }
    ask.connect_toggled(move |b| on_ask_overwrite(b.is_active()));
    window
}
