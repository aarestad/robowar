//! The Recording Studio (VB's `Sounds.frm`): a robot's ten sound slots.
//! Sounds 0–3 replace the stock death, collision, block and hit sounds;
//! SND0–9 play any of them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use gtk4 as gtk;

use crate::arena::Robot;
use crate::arena::robot::SLOTS;
use crate::arena::sound::slot_name;
use crate::audio;
use crate::ui::dialogs;
use crate::ui::stations::{self, Station, Switch};

pub type Sounds = [Option<Vec<u8>>; SLOTS];

/// One slot's controls.
struct Row {
    label: gtk::Label,
    detail: gtk::Label,
    choose: gtk::Button,
    play: gtk::Button,
    export: gtk::Button,
    delete: gtk::Button,
}

struct Studio {
    window: gtk::Window,
    name: String,
    original: Sounds,
    sounds: RefCell<Sounds>,
    rows: Vec<Row>,
    on_save: Box<dyn Fn(Sounds)>,
    /// Set once the window may close without asking.
    done: Cell<bool>,
}

/// "0.4 s, 4.6 KB" for a sound.
fn describe(wav: &[u8]) -> String {
    let size = format!("{:.1} KB", wav.len() as f64 / 1024.0);
    match audio::seconds(wav) {
        Some(s) => format!("{s:.1} s, {size}"),
        None => size,
    }
}

impl Studio {
    fn changed(&self) -> bool {
        *self.sounds.borrow() != self.original
    }

    fn update(&self, slot: usize) {
        let sounds = self.sounds.borrow();
        let row = &self.rows[slot];
        let wav = sounds[slot].as_deref();
        row.label.set_text(&if wav.is_some() {
            slot_name(slot)
        } else {
            "No Sound".into()
        });
        row.detail.set_text(&wav.map(describe).unwrap_or_default());
        row.choose.set_label(if wav.is_some() {
            "Replace…"
        } else {
            "Choose…"
        });
        for b in [&row.play, &row.export, &row.delete] {
            b.set_sensitive(wav.is_some());
        }
    }

    fn play(&self, slot: usize) {
        if let Some(wav) = self.sounds.borrow()[slot].as_deref() {
            audio::play(wav.into());
        }
    }

    fn delete(&self, slot: usize) {
        self.sounds.borrow_mut()[slot] = None;
        self.update(slot);
        self.rows[slot].choose.grab_focus();
    }

    /// Choose: a `.wav` file for the slot (VB's "Please choose a sound for
    /// your robot").
    fn choose(self: &Rc<Self>, slot: usize) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Windows Wave"));
        filter.add_suffix("wav");
        filter.add_mime_type("audio/wav");
        filter.add_mime_type("audio/x-wav");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder()
            .title("Please choose a sound for your robot")
            .filters(&filters)
            .modal(true)
            .build();
        let studio = self.clone();
        dialog.open(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |result| {
                let Some(path) = result.ok().and_then(|f| f.path()) else {
                    return;
                };
                match std::fs::read(&path) {
                    Ok(bytes) if audio::is_playable(&bytes) => {
                        studio.sounds.borrow_mut()[slot] = Some(bytes);
                        studio.update(slot);
                        studio.rows[slot].play.grab_focus();
                    }
                    Ok(_) => dialogs::show_message(
                        &studio.window,
                        "Not a sound RoboWar can play",
                        "Please choose a Windows Wave (.wav) file.",
                    ),
                    Err(e) => dialogs::show_message(
                        &studio.window,
                        "Could not read the file",
                        &e.to_string(),
                    ),
                }
            },
        );
    }

    /// Export: saves the slot's sound as a `.wav` file (new; VB had none).
    fn export(self: &Rc<Self>, slot: usize) {
        let Some(wav) = self.sounds.borrow()[slot].clone() else {
            return;
        };
        let dialog = gtk::FileDialog::builder()
            .title("Export Sound")
            .initial_name(format!("{} {}.wav", self.name, slot_name(slot)))
            .modal(true)
            .build();
        let studio = self.clone();
        dialog.save(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |result| {
                let Some(path) = result.ok().and_then(|f| f.path()) else {
                    return;
                };
                if let Err(e) = std::fs::write(&path, wav) {
                    dialogs::show_message(
                        &studio.window,
                        "Could not save the sound",
                        &e.to_string(),
                    );
                }
            },
        );
    }

    fn save_and_close(&self) {
        self.done.set(true);
        if self.changed() {
            (self.on_save)(self.sounds.borrow().clone());
        }
        self.window.close();
    }

    /// Cancel, Escape and the close button ask before dropping changes.
    fn ask(self: &Rc<Self>) {
        if !self.changed() {
            self.done.set(true);
            self.window.close();
            return;
        }
        let dialog = gtk::AlertDialog::builder()
            .message("Are you sure you don't want to save your changes?")
            .buttons(["Keep Editing", "Save", "Don't Save"])
            .cancel_button(0)
            .default_button(1)
            .modal(true)
            .build();
        let studio = self.clone();
        dialog.choose(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |answer| match answer {
                Ok(1) => studio.save_and_close(),
                Ok(2) => {
                    studio.done.set(true);
                    studio.window.close();
                }
                _ => {}
            },
        );
    }
}

/// Opens the Recording Studio on `robot`; `on_save` gets its sounds if
/// they changed.
pub fn create_recording_studio(
    parent: &impl IsA<gtk::Window>,
    robot: &Robot,
    on_save: impl Fn(Sounds) + 'static,
    switch: Switch,
) -> gtk::Window {
    let window = gtk::Window::builder()
        .title(format!("Recording Studio — {}", robot.name))
        .transient_for(parent)
        .modal(true)
        .resizable(false)
        .build();
    let main_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
    for m in [12, 16] {
        main_box.set_margin_top(m);
        main_box.set_margin_bottom(m);
    }
    main_box.set_margin_start(16);
    main_box.set_margin_end(16);

    let intro = gtk::Label::new(Some(
        "Please choose sounds. Death, Collision, Block and Hit replace the \
         game's own sounds for those events; SND0–SND9 play any slot.",
    ));
    intro.set_wrap(true);
    intro.set_max_width_chars(56);
    intro.set_halign(gtk::Align::Start);
    main_box.append(&intro);

    let grid = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(8)
        .build();
    let rows: Vec<Row> = (0..SLOTS)
        .map(|slot| {
            let number = gtk::Label::new(Some(&slot.to_string()));
            number.add_css_class("dim-label");
            let label = gtk::Label::new(None);
            label.set_halign(gtk::Align::Start);
            label.set_width_chars(10);
            label.set_xalign(0.0);
            let detail = gtk::Label::new(None);
            detail.add_css_class("dim-label");
            detail.set_width_chars(14);
            detail.set_xalign(0.0);
            let row = Row {
                label,
                detail,
                choose: gtk::Button::with_label("Choose…"),
                play: gtk::Button::with_label("Play"),
                export: gtk::Button::with_label("Export…"),
                delete: gtk::Button::with_label("Delete"),
            };
            let y = slot as i32;
            grid.attach(&number, 0, y, 1, 1);
            grid.attach(&row.label, 1, y, 1, 1);
            grid.attach(&row.detail, 2, y, 1, 1);
            grid.attach(&row.choose, 3, y, 1, 1);
            grid.attach(&row.play, 4, y, 1, 1);
            grid.attach(&row.export, 5, y, 1, 1);
            grid.attach(&row.delete, 6, y, 1, 1);
            row
        })
        .collect();
    main_box.append(&grid);

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label("Cancel");
    let save = gtk::Button::with_label("Save");
    save.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&save);
    main_box.append(&buttons);
    window.set_child(Some(&main_box));
    window.set_default_widget(Some(&save));

    let studio = Rc::new(Studio {
        window: window.clone(),
        name: robot.name.clone(),
        original: robot.sounds.clone(),
        sounds: RefCell::new(robot.sounds.clone()),
        rows,
        on_save: Box::new(on_save),
        done: Cell::new(false),
    });
    for slot in 0..SLOTS {
        studio.update(slot);
        let row = &studio.rows[slot];
        let s = studio.clone();
        row.choose.connect_clicked(move |_| s.choose(slot));
        let s = studio.clone();
        row.play.connect_clicked(move |_| s.play(slot));
        let s = studio.clone();
        row.export.connect_clicked(move |_| s.export(slot));
        let s = studio.clone();
        row.delete.connect_clicked(move |_| s.delete(slot));
    }
    {
        let studio = studio.clone();
        save.connect_clicked(move |_| studio.save_and_close());
    }
    {
        let studio = studio.clone();
        cancel.connect_clicked(move |_| studio.ask());
    }
    {
        let studio = studio.clone();
        window.connect_close_request(move |_| {
            if studio.done.get() {
                audio::stop();
                glib::Propagation::Proceed
            } else {
                studio.ask();
                glib::Propagation::Stop
            }
        });
    }
    let keys = gtk::EventControllerKey::new();
    {
        let studio = studio.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                studio.ask();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
    }
    window.add_controller(keys);
    {
        let studio = studio.clone();
        stations::add_station_keys(&window, Station::RecordingStudio, switch, move || {
            studio.save_and_close()
        });
    }
    window
}
