//! The Hardware Store (RoboWar 5's `Hardware.frm`): choose the selected
//! robot's energy, damage, shield, processor, bullets, turret and weapons,
//! with a running point total and class.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gio, glib};
use gtk4 as gtk;

use crate::arena::hardware::{self, BULLETS, DAMAGE, ENERGY, PROCESSOR, SHIELD, TURRETS};
use crate::arena::robot::{Robot, RobotHardware};
use crate::ui::stations::{self, Station, Switch};

type Shared = Rc<RefCell<RobotHardware>>;
/// Picks a weapon's 0/1 field out of the hardware.
type WeaponField = fn(&mut RobotHardware) -> &mut u8;

/// Opens the Hardware Store on `robot`, modal over `parent`. `on_save` gets
/// the new hardware when the user saves.
pub fn create_hardware_window(
    parent: &impl IsA<gtk::Window>,
    robot: &Robot,
    on_save: impl Fn(RobotHardware) + 'static,
    switch: Switch,
) -> gtk::Window {
    let original = robot.hardware.clone();
    let mut start = original.clone();
    let fixed = hardware::fix_invalid(&mut start);
    let hw: Shared = Rc::new(RefCell::new(start));
    let code = Rc::new(robot.code.clone());

    let window = gtk::Window::builder()
        .title(format!("Hardware Store: {}", robot.name))
        .transient_for(parent)
        .modal(true)
        .resizable(false)
        .build();

    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    for side in [8, 16] {
        content.set_margin_top(side);
        content.set_margin_bottom(side);
    }
    content.set_margin_start(16);
    content.set_margin_end(16);

    let grid = gtk::Grid::new();
    grid.set_row_spacing(8);
    grid.set_column_spacing(12);
    content.append(&grid);

    let points_label = gtk::Label::new(None);
    points_label.set_halign(gtk::Align::Start);
    let class_label = gtk::Label::new(None);
    class_label.set_halign(gtk::Align::Start);
    let update: Rc<dyn Fn()> = {
        let hw = hw.clone();
        let (points_label, class_label) = (points_label.clone(), class_label.clone());
        Rc::new(move || {
            let points = hardware::points(&hw.borrow());
            points_label.set_markup(&format!("Hardware Points: <b>{points}</b>"));
            let class = points.class().map_or("?", |c| c.label());
            class_label.set_markup(&format!("Class: <b>{class}</b>"));
        })
    };

    // The store lists the best choice first, as VB does.
    let labelled = |values: &[i16]| -> Vec<(String, i16)> {
        values.iter().rev().map(|&v| (v.to_string(), v)).collect()
    };
    let mut row = 0;
    let mut add_row = |title: &str, widget: &gtk::Widget| {
        let label = gtk::Label::new(Some(title));
        label.set_halign(gtk::Align::Start);
        grid.attach(&label, 0, row, 1, 1);
        grid.attach(widget, 1, row, 1, 1);
        row += 1;
    };
    let current = hw.borrow().clone();
    add_row(
        "Max Energy",
        &choices(&labelled(&ENERGY), current.energy, &hw, &update, |h, v| {
            h.energy = v
        }),
    );
    add_row(
        "Max Damage",
        &choices(&labelled(&DAMAGE), current.damage, &hw, &update, |h, v| {
            h.damage = v
        }),
    );
    let shields: Vec<(String, i16)> = SHIELD
        .iter()
        .rev()
        .map(|&v| {
            (
                if v == 0 {
                    "Zilch".into()
                } else {
                    v.to_string()
                },
                v,
            )
        })
        .collect();
    add_row(
        "Max Steady Shield",
        &choices(&shields, current.shield, &hw, &update, |h, v| h.shield = v),
    );
    let speeds: Vec<(String, u8)> = PROCESSOR
        .iter()
        .rev()
        .map(|&v| (v.to_string(), v))
        .collect();
    add_row(
        "Processor Speed",
        &choices(&speeds, current.processor, &hw, &update, |h, v| {
            h.processor = v
        }),
    );
    let bullets: Vec<(String, u8)> = (0..BULLETS.len() as u8)
        .rev()
        .map(|v| (BULLETS[usize::from(v)].to_string(), v))
        .collect();
    add_row(
        "Bullets",
        &choices(&bullets, current.bullets, &hw, &update, |h, v| {
            h.bullets = v
        }),
    );
    // Line, Dot, None, as VB lists them.
    let turrets: Vec<(String, u8)> = [1u8, 2, 0]
        .iter()
        .map(|&v| (TURRETS[usize::from(v)].to_string(), v))
        .collect();
    add_row(
        "Turret Shape",
        &choices(&turrets, current.turret, &hw, &update, |h, v| h.turret = v),
    );

    let weapons_title = gtk::Label::new(None);
    weapons_title.set_markup("<b>Weapons</b>");
    weapons_title.set_halign(gtk::Align::Start);
    content.append(&weapons_title);
    let weapons = gtk::Grid::new();
    weapons.set_row_spacing(4);
    weapons.set_column_spacing(24);
    let flags: [(&str, WeaponField); 8] = [
        ("Missiles", |h| &mut h.missiles),
        ("TacNukes", |h| &mut h.tac_nukes),
        ("Hellbores", |h| &mut h.hellbores),
        ("Mines", |h| &mut h.mines),
        ("Stunners", |h| &mut h.stunners),
        ("Drones", |h| &mut h.drones),
        ("Lasers", |h| &mut h.lasers),
        ("Probes", |h| &mut h.probes),
    ];
    for (i, (name, field)) in flags.into_iter().enumerate() {
        let check = gtk::CheckButton::with_label(name);
        check.set_active(*field(&mut hw.borrow_mut()) != 0);
        let (hw, update, code) = (hw.clone(), update.clone(), code.clone());
        check.connect_toggled(move |c| {
            let on = c.is_active();
            *field(&mut hw.borrow_mut()) = if name == "Drones" {
                hardware::drones_value(on, &code)
            } else {
                u8::from(on)
            };
            update();
        });
        weapons.attach(&check, (i % 2) as i32, (i / 2) as i32, 1, 1);
    }
    content.append(&weapons);

    content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let totals = gtk::Box::new(gtk::Orientation::Horizontal, 24);
    totals.append(&points_label);
    totals.append(&class_label);
    content.append(&totals);

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label("Cancel");
    let ok = gtk::Button::with_label("OK");
    ok.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&ok);
    content.append(&buttons);
    window.set_child(Some(&content));
    window.set_default_widget(Some(&ok));
    update();

    let on_save = Rc::new(on_save);
    // Set once the user has chosen, so closing doesn't ask again.
    let done = Rc::new(Cell::new(false));
    let save_and_close = {
        let (hw, window, done, on_save) = (hw.clone(), window.clone(), done.clone(), on_save);
        move || {
            done.set(true);
            on_save(hw.borrow().clone());
            window.close();
        }
    };
    let save_and_close = Rc::new(save_and_close);
    {
        let save = save_and_close.clone();
        stations::add_station_keys(&window, Station::HardwareStore, switch, move || save());
    }
    {
        let save = save_and_close.clone();
        ok.connect_clicked(move |_| save());
    }
    // Cancel, Escape and the close button ask before dropping changes, as
    // VB's Cancel does (VB saves when the window is closed; asking is
    // safer).
    let ask = {
        let (hw, window, done, save) = (hw.clone(), window.clone(), done.clone(), save_and_close);
        Rc::new(move || {
            if *hw.borrow() == original {
                done.set(true);
                window.close();
                return;
            }
            let dialog = gtk::AlertDialog::builder()
                .message("Are you sure you don't want to save your changes?")
                .buttons(["Keep Editing", "Save", "Don't Save"])
                .cancel_button(0)
                .default_button(1)
                .modal(true)
                .build();
            let (window, done, save) = (window.clone(), done.clone(), save.clone());
            dialog.choose(
                Some(&window.clone()),
                None::<&gio::Cancellable>,
                move |answer| match answer {
                    Ok(1) => save(),
                    Ok(2) => {
                        done.set(true);
                        window.close();
                    }
                    _ => {}
                },
            );
        })
    };
    {
        let ask = ask.clone();
        cancel.connect_clicked(move |_| ask());
    }
    {
        let (ask, done) = (ask.clone(), done.clone());
        window.connect_close_request(move |_| {
            if done.get() {
                glib::Propagation::Proceed
            } else {
                ask();
                glib::Propagation::Stop
            }
        });
    }
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            ask();
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    window.add_controller(keys);

    if !fixed.is_empty() {
        let window = window.clone();
        glib::idle_add_local_once(move || {
            gtk::AlertDialog::builder()
                .message("Invalid hardware settings")
                .detail(format!(
                    "This robot's {} were not ones the store sells, and have been reset. \
                     Please choose them again.",
                    fixed.join(" and ")
                ))
                .modal(true)
                .build()
                .show(Some(&window));
        });
    }
    window
}

/// A row of linked toggle buttons, one per choice. A stored value that
/// isn't one of the choices leaves them all off.
fn choices<T: Copy + PartialEq + 'static>(
    options: &[(String, T)],
    current: T,
    hw: &Shared,
    update: &Rc<dyn Fn()>,
    set: fn(&mut RobotHardware, T),
) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.add_css_class("linked");
    let mut first: Option<gtk::ToggleButton> = None;
    for (label, value) in options {
        let button = gtk::ToggleButton::with_label(label);
        button.set_group(first.as_ref());
        button.set_active(*value == current);
        let (hw, update, value) = (hw.clone(), update.clone(), *value);
        button.connect_toggled(move |b| {
            if b.is_active() {
                set(&mut hw.borrow_mut(), value);
                update();
            }
        });
        row.append(&button);
        first.get_or_insert(button);
    }
    row.upcast()
}
