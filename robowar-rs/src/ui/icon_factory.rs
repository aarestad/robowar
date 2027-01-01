//! The Icon Factory (RoboWar 5's `ChooseIcon.frm`): a robot's ten icons,
//! which of them the game shows by itself, and its turret shape.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use gtk4 as gtk;

use crate::arena::hardware::TURRETS;
use crate::arena::robot::{Robot, RobotHardware, SLOTS};
use crate::icon::{ICON_SIZE, Icon, decode_ico, encode_ico, icon_from_image};
use crate::ui::arena_view::surface;
use crate::ui::dialogs;
use crate::ui::pixel_editor::create_pixel_editor;
use crate::ui::stations::{self, Station, Switch};

type Icons = [Option<Vec<u8>>; SLOTS];

/// Each slot's name; slots 1–5 are the ones the game can show by itself.
const SLOT_NAMES: [&str; SLOTS] = [
    "Standard",
    "Shield",
    "Death",
    "Collision",
    "Block",
    "Hit",
    "Icon 6",
    "Icon 7",
    "Icon 8",
    "Icon 9",
];

/// How big an icon is drawn (twice its size, pixels kept sharp).
const SCALE: i32 = 2;

fn auto_flag(hw: &mut RobotHardware, slot: usize) -> Option<&mut u8> {
    match slot {
        1 => Some(&mut hw.shield_icon),
        2 => Some(&mut hw.death_icon),
        3 => Some(&mut hw.collision_icon),
        4 => Some(&mut hw.block_icon),
        5 => Some(&mut hw.hit_icon),
        _ => None,
    }
}

struct Factory {
    window: gtk::Window,
    icons: RefCell<Icons>,
    hardware: RefCell<RobotHardware>,
    original: (Icons, RobotHardware),
    selected: Cell<usize>,
    areas: Vec<gtk::DrawingArea>,
    /// The icons before each change, for Undo.
    undo: RefCell<Vec<Icons>>,
    /// The bytes of the last icon copied here and what was put on the
    /// clipboard for it, so pasting it back in (while the clipboard still
    /// holds it) keeps
    /// the icon exactly as it was.
    copied: RefCell<Option<(Vec<u8>, gdk::ContentProvider)>>,
    status: gtk::Label,
    on_save: Box<dyn Fn(Icons, RobotHardware)>,
    done: Cell<bool>,
}

impl Factory {
    fn changed(&self) -> bool {
        (&*self.icons.borrow(), &*self.hardware.borrow()) != (&self.original.0, &self.original.1)
    }

    fn redraw(&self) {
        for area in &self.areas {
            area.queue_draw();
        }
    }

    fn select(&self, slot: usize) {
        self.selected.set(slot);
        self.redraw();
        let name = SLOT_NAMES[slot];
        let what = if self.icons.borrow()[slot].is_some() {
            "Copy, cut or delete it, edit its pixels, or paste or import another in its place."
        } else {
            "Empty: paste or import an icon here, or draw one with Edit Pixels."
        };
        self.status.set_text(&format!("{name} selected. {what}"));
    }

    fn selected_icon(&self) -> Option<Vec<u8>> {
        self.icons.borrow()[self.selected.get()].clone()
    }

    /// Puts `icon` in the selected slot (or empties it), undoably.
    fn set_selected(&self, icon: Option<Vec<u8>>) {
        let slot = self.selected.get();
        if self.icons.borrow()[slot] == icon {
            return;
        }
        self.undo.borrow_mut().push(self.icons.borrow().clone());
        self.icons.borrow_mut()[slot] = icon;
        self.redraw();
    }

    fn copy(&self) -> bool {
        let Some(bytes) = self.selected_icon() else {
            self.status.set_text("There's no icon here to copy.");
            return false;
        };
        let Ok(icon) = decode_ico(&bytes) else {
            self.status
                .set_text("This icon can't be read, so it can't be copied.");
            return false;
        };
        let provider = gdk::ContentProvider::for_value(&texture(&icon).to_value());
        if let Err(e) = self.window.clipboard().set_content(Some(&provider)) {
            self.status.set_text(&format!("Could not copy: {e}"));
            return false;
        }
        *self.copied.borrow_mut() = Some((bytes, provider));
        self.status
            .set_text(&format!("Copied {}.", SLOT_NAMES[self.selected.get()]));
        true
    }

    fn cut(&self) {
        if self.copy() {
            self.set_selected(None);
            self.status
                .set_text(&format!("Cut {}.", SLOT_NAMES[self.selected.get()]));
        }
    }

    fn delete(&self) {
        if self.selected_icon().is_some() {
            self.set_selected(None);
            self.status
                .set_text(&format!("Deleted {}.", SLOT_NAMES[self.selected.get()]));
        }
    }

    fn undo(&self) {
        if let Some(icons) = self.undo.borrow_mut().pop() {
            *self.icons.borrow_mut() = icons;
            self.redraw();
            self.status.set_text("Undone.");
        }
    }

    /// Paste: an icon copied here goes back exactly as it was; any other
    /// image on the clipboard becomes a 32 × 32 icon.
    fn paste(self: &Rc<Self>) {
        let clipboard = self.window.clipboard();
        let ours = self
            .copied
            .borrow()
            .clone()
            .filter(|(_, provider)| clipboard.content().as_ref() == Some(provider));
        if let Some((bytes, _)) = ours {
            self.set_selected(Some(bytes));
            self.status
                .set_text(&format!("Pasted into {}.", SLOT_NAMES[self.selected.get()]));
            return;
        }
        let factory = self.clone();
        clipboard.read_texture_async(None::<&gio::Cancellable>, move |result| match result {
            Ok(Some(texture)) => factory.put_texture(&texture, "Pasted"),
            _ => factory
                .status
                .set_text("There's no picture on the clipboard to paste."),
        });
    }

    fn put_texture(&self, texture: &gdk::Texture, verb: &str) {
        let icon = icon_from_texture(texture);
        self.set_selected(Some(encode_ico(&icon)));
        self.status
            .set_text(&format!("{verb} into {}.", SLOT_NAMES[self.selected.get()]));
    }

    /// Import: an `.ico` file, or any picture GTK can read.
    fn import(self: &Rc<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Icons and pictures"));
        filter.add_suffix("ico");
        filter.add_pixbuf_formats();
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder()
            .title("Import Icon")
            .filters(&filters)
            .modal(true)
            .build();
        let factory = self.clone();
        dialog.open(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |result| {
                let Ok(file) = result else { return };
                let Some(path) = file.path() else { return };
                match std::fs::read(&path) {
                    Ok(bytes) => factory.import_bytes(&bytes),
                    Err(e) => dialogs::show_message(
                        &factory.window,
                        "Could not read the file",
                        &e.to_string(),
                    ),
                }
            },
        );
    }

    fn import_bytes(&self, bytes: &[u8]) {
        if let Ok(icon) = decode_ico(bytes) {
            // A robot-sized icon is kept as it is; others are redrawn.
            let bytes = if (icon.width, icon.height) == (ICON_SIZE, ICON_SIZE) {
                bytes.to_vec()
            } else {
                encode_ico(&icon_from_image(icon.width, icon.height, &icon.pixels))
            };
            self.set_selected(Some(bytes));
            self.status.set_text(&format!(
                "Imported into {}.",
                SLOT_NAMES[self.selected.get()]
            ));
            return;
        }
        match gdk::Texture::from_bytes(&glib::Bytes::from(bytes)) {
            Ok(texture) => self.put_texture(&texture, "Imported"),
            Err(e) => {
                dialogs::show_message(&self.window, "Not a picture GTK can read", &e.to_string())
            }
        }
    }

    /// Export: the selected icon as an `.ico` file.
    fn export(self: &Rc<Self>) {
        let Some(bytes) = self.selected_icon() else {
            self.status.set_text("There's no icon here to export.");
            return;
        };
        let dialog = gtk::FileDialog::builder()
            .title("Export Icon")
            .initial_name(format!("{}.ico", SLOT_NAMES[self.selected.get()]))
            .modal(true)
            .build();
        let factory = self.clone();
        dialog.save(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |result| {
                let Ok(file) = result else { return };
                let Some(path) = file.path() else { return };
                match std::fs::write(&path, &bytes) {
                    Ok(()) => factory
                        .status
                        .set_text(&format!("Exported to {}.", path.display())),
                    Err(e) => dialogs::show_message(
                        &factory.window,
                        "Could not save the icon",
                        &e.to_string(),
                    ),
                }
            },
        );
    }

    /// Opens the pixel editor on the selected slot (empty slots start
    /// blank); OK puts the result back, undoably.
    fn edit_pixels(self: &Rc<Self>) {
        let slot = self.selected.get();
        let icon = self.selected_icon();
        let me = Rc::downgrade(self);
        create_pixel_editor(
            &self.window,
            &format!("Edit Icon {slot}: {}", SLOT_NAMES[slot]),
            icon.as_deref(),
            move |edited| {
                let Some(me) = me.upgrade() else { return };
                me.selected.set(slot);
                me.set_selected(edited);
                me.select(slot);
            },
        )
        .present();
    }

    fn save_and_close(&self) {
        self.done.set(true);
        if self.changed() {
            (self.on_save)(self.icons.borrow().clone(), self.hardware.borrow().clone());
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
        let factory = self.clone();
        dialog.choose(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |answer| match answer {
                Ok(1) => factory.save_and_close(),
                Ok(2) => {
                    factory.done.set(true);
                    factory.window.close();
                }
                _ => {}
            },
        );
    }
}

/// An icon as a texture, for the clipboard.
fn texture(icon: &Icon) -> gdk::Texture {
    let bytes: Vec<u8> = icon.pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
    gdk::MemoryTexture::new(
        icon.width as i32,
        icon.height as i32,
        gdk::MemoryFormat::B8g8r8a8,
        &glib::Bytes::from_owned(bytes),
        icon.width * 4,
    )
    .upcast()
}

/// A texture (from the clipboard or a file) as a robot icon.
fn icon_from_texture(texture: &gdk::Texture) -> Icon {
    let (w, h) = (texture.width() as usize, texture.height() as usize);
    let mut downloader = gdk::TextureDownloader::new(texture);
    downloader.set_format(gdk::MemoryFormat::B8g8r8a8);
    let (bytes, stride) = downloader.download_bytes();
    let pixels: Vec<u32> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            let at = y * stride + 4 * x;
            u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        })
        .collect();
    icon_from_image(w, h, &pixels)
}

/// Opens the Icon Factory on `robot`, modal over `parent`. `on_save` gets
/// the icons and the hardware (automatic-icon flags and turret) when the
/// user saves changes.
pub fn create_icon_factory(
    parent: &impl IsA<gtk::Window>,
    robot: &Robot,
    on_save: impl Fn(Icons, RobotHardware) + 'static,
    switch: Switch,
) -> gtk::Window {
    let window = gtk::Window::builder()
        .title(format!("Icon Factory — {}", robot.name))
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

    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let tool = |label: &str, action: &str, tip: &str| {
        let b = gtk::Button::with_label(label);
        b.set_action_name(Some(&format!("factory.{action}")));
        b.set_tooltip_text(Some(tip));
        toolbar.append(&b);
    };
    tool("Cut", "cut", "Cut the selected icon (⌘X)");
    tool("Copy", "copy", "Copy the selected icon (⌘C)");
    tool(
        "Paste",
        "paste",
        "Paste a picture into the selected slot (⌘V)",
    );
    tool("Delete", "delete", "Delete the selected icon (Delete)");
    tool("Undo", "undo", "Undo the last change to the icons (⌘Z)");
    tool(
        "Import…",
        "import",
        "Put an icon or picture file in the selected slot (⌘O)",
    );
    tool(
        "Export…",
        "export",
        "Save the selected icon as an .ico file (⌘⇧S)",
    );
    tool(
        "Edit Pixels…",
        "edit-pixels",
        "Draw the selected icon pixel by pixel (⌘E, or double-click it)",
    );
    main_box.append(&toolbar);

    let grid = gtk::Grid::builder()
        .row_spacing(12)
        .column_spacing(12)
        .build();
    let size = ICON_SIZE as i32 * SCALE + 12;
    let areas: Vec<gtk::DrawingArea> = (0..SLOTS)
        .map(|_| {
            gtk::DrawingArea::builder()
                .content_width(size)
                .content_height(size)
                .build()
        })
        .collect();
    let mut checks = Vec::new();
    for (slot, area) in areas.iter().enumerate() {
        let cell = gtk::Box::new(gtk::Orientation::Vertical, 4);
        cell.append(area);
        let name = gtk::Label::new(Some(&format!("{slot}: {}", SLOT_NAMES[slot])));
        cell.append(&name);
        let mut hw = robot.hardware.clone();
        if let Some(flag) = auto_flag(&mut hw, slot) {
            let check = gtk::CheckButton::with_label("Automatic");
            check.set_active(*flag != 0);
            check.set_tooltip_text(Some(&format!(
                "Show this icon by itself when the robot's {} happens",
                match slot {
                    1 => "shield is up",
                    2 => "death",
                    3 => "collision",
                    4 => "block",
                    _ => "hit",
                }
            )));
            check.set_halign(gtk::Align::Center);
            cell.append(&check);
            checks.push((slot, check));
        }
        grid.attach(&cell, (slot % 5) as i32, (slot / 5) as i32, 1, 1);
    }
    main_box.append(&grid);

    // Turret shape, as in VB's Icon Factory (the Hardware Store has it too).
    let turret_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    turret_box.append(&gtk::Label::new(Some("Turret Shape:")));
    let mut turret_buttons: Vec<(u8, gtk::CheckButton)> = Vec::new();
    for value in [1u8, 2, 0] {
        let b = gtk::CheckButton::with_label(TURRETS[usize::from(value)]);
        if let Some((_, first)) = turret_buttons.first() {
            b.set_group(Some(first));
        }
        b.set_active(robot.hardware.turret == value);
        turret_box.append(&b);
        turret_buttons.push((value, b));
    }
    main_box.append(&turret_box);

    let status = gtk::Label::new(None);
    status.set_halign(gtk::Align::Start);
    status.set_wrap(true);
    status.add_css_class("dim-label");
    main_box.append(&status);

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

    let factory = Rc::new(Factory {
        window: window.clone(),
        icons: RefCell::new(robot.icons.clone()),
        hardware: RefCell::new(robot.hardware.clone()),
        original: (robot.icons.clone(), robot.hardware.clone()),
        selected: Cell::new(0),
        areas: areas.clone(),
        undo: RefCell::default(),
        copied: RefCell::default(),
        status,
        on_save: Box::new(on_save),
        done: Cell::new(false),
    });

    for (slot, area) in areas.iter().enumerate() {
        let weak = Rc::downgrade(&factory);
        area.set_draw_func(move |area, cr, w, h| {
            let Some(f) = weak.upgrade() else { return };
            draw_slot(&f, slot, area, cr, w, h);
        });
        let click = gtk::GestureClick::new();
        let weak = Rc::downgrade(&factory);
        click.connect_pressed(move |_, presses, _, _| {
            if let Some(f) = weak.upgrade() {
                f.select(slot);
                if presses == 2 {
                    f.edit_pixels();
                }
            }
        });
        area.add_controller(click);
    }
    for (slot, check) in checks {
        let factory = factory.clone();
        check.connect_toggled(move |check| {
            if let Some(flag) = auto_flag(&mut factory.hardware.borrow_mut(), slot) {
                *flag = u8::from(check.is_active());
            }
        });
    }
    for (value, button) in turret_buttons {
        let factory = factory.clone();
        button.connect_toggled(move |b| {
            if b.is_active() {
                factory.hardware.borrow_mut().turret = value;
            }
        });
    }

    // The actions and their shortcuts.
    let group = gio::SimpleActionGroup::new();
    let shortcuts = gtk::ShortcutController::new();
    shortcuts.set_scope(gtk::ShortcutScope::Managed);
    // (name, shortcuts, what it does)
    type Action = (&'static str, &'static [&'static str], fn(&Rc<Factory>));
    let actions: [Action; 8] = [
        ("cut", &["<Primary>x"], |f| f.cut()),
        ("copy", &["<Primary>c"], |f| {
            f.copy();
        }),
        ("paste", &["<Primary>v"], Factory::paste),
        ("delete", &["Delete", "BackSpace"], |f| f.delete()),
        ("undo", &["<Primary>z"], |f| f.undo()),
        ("import", &["<Primary>o"], Factory::import),
        ("export", &["<Primary><Shift>s"], Factory::export),
        ("edit-pixels", &["<Primary>e"], Factory::edit_pixels),
    ];
    for (name, accels, run) in actions {
        let action = gio::SimpleAction::new(name, None);
        let factory = factory.clone();
        action.connect_activate(move |_, _| run(&factory));
        group.add_action(&action);
        for accel in accels {
            shortcuts.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string(accel),
                Some(gtk::NamedAction::new(&format!("factory.{name}"))),
            ));
        }
    }
    window.insert_action_group("factory", Some(&group));
    window.add_controller(shortcuts);

    {
        let factory = factory.clone();
        save.connect_clicked(move |_| factory.save_and_close());
    }
    {
        let factory = factory.clone();
        cancel.connect_clicked(move |_| factory.ask());
    }
    {
        let factory = factory.clone();
        window.connect_close_request(move |_| {
            if factory.done.get() {
                glib::Propagation::Proceed
            } else {
                factory.ask();
                glib::Propagation::Stop
            }
        });
    }
    let keys = gtk::EventControllerKey::new();
    {
        let factory = factory.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                factory.ask();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
    }
    window.add_controller(keys);
    {
        let factory = factory.clone();
        stations::add_station_keys(&window, Station::IconFactory, switch, move || {
            factory.save_and_close()
        });
    }

    factory.select(0);
    window
}

/// Draws one slot: a frame (dark when selected) round the icon at twice
/// its size, or "empty".
fn draw_slot(
    f: &Factory,
    slot: usize,
    area: &gtk::DrawingArea,
    cr: &gtk::cairo::Context,
    w: i32,
    h: i32,
) {
    let (w, h) = (f64::from(w), f64::from(h));
    cr.set_source_rgb(1.0, 1.0, 1.0);
    cr.rectangle(0.0, 0.0, w, h);
    let _ = cr.fill();
    let selected = f.selected.get() == slot;
    if selected {
        cr.set_source_rgb(0.1, 0.1, 0.1);
        cr.set_line_width(3.0);
    } else {
        cr.set_source_rgb(0.26, 0.42, 0.65);
        cr.set_line_width(1.0);
    }
    cr.rectangle(1.5, 1.5, w - 3.0, h - 3.0);
    let _ = cr.stroke();
    let icon = f.icons.borrow()[slot]
        .as_deref()
        .map(|b| decode_ico(b).ok().and_then(|i| surface(&i).ok()));
    match icon {
        Some(Some(s)) => {
            let scale = f64::from(SCALE);
            let x = (w - ICON_SIZE as f64 * scale) / 2.0;
            let y = (h - ICON_SIZE as f64 * scale) / 2.0;
            cr.save().ok();
            cr.translate(x, y);
            cr.scale(scale, scale);
            if cr.set_source_surface(&s, 0.0, 0.0).is_ok() {
                cr.source().set_filter(gtk::cairo::Filter::Nearest);
                let _ = cr.paint();
            }
            cr.restore().ok();
        }
        other => {
            let text = if other.is_some() {
                "unreadable"
            } else {
                "empty"
            };
            let layout = area.create_pango_layout(Some(text));
            let (tw, th) = layout.pixel_size();
            cr.set_source_rgb(0.6, 0.6, 0.6);
            cr.move_to((w - f64::from(tw)) / 2.0, (h - f64::from(th)) / 2.0);
            pangocairo::functions::show_layout(cr, &layout);
        }
    }
}
