use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk4 as gtk;

use crate::arena::compiler::{self, listing};
use crate::arena::robot::Robot;

/// Opens the Drafting Board on `robot`, modal over `parent` as in VB.
/// `on_compile` gets the robot after each successful compile, with its new
/// code and source.
pub fn create_drafting_board(
    parent: &impl IsA<gtk::Window>,
    robot: Robot,
    on_compile: impl Fn(&Robot) + 'static,
) -> gtk::Window {
    let on_compile = Rc::new(on_compile);
    let window = gtk::Window::new();
    window.set_transient_for(Some(parent));
    window.set_modal(true);
    window.set_destroy_with_parent(true);
    window.set_title(Some(&format!("RoboWar 5 - Drafting Board: {}", robot.name)));
    window.set_default_size(800, 600);

    let robot_rc = Rc::new(RefCell::new(robot));

    let main_box = gtk::Box::new(gtk::Orientation::Vertical, 0);

    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    toolbar.set_margin_start(10);
    toolbar.set_margin_end(10);
    toolbar.set_margin_top(10);
    toolbar.set_margin_bottom(10);

    let compile_btn = gtk::Button::with_label("Compile");
    let compile_close_btn = gtk::Button::with_label("Compile & Close");
    let cancel_btn = gtk::Button::with_label("Cancel");

    toolbar.append(&compile_btn);
    toolbar.append(&compile_close_btn);
    toolbar.append(&cancel_btn);
    let count_btn = gtk::Button::with_label("Count Instructions");
    toolbar.append(&count_btn);

    let status_label = gtk::Label::new(Some("Ready to edit"));
    toolbar.append(&status_label);

    main_box.append(&toolbar);

    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);

    let code_scroll = gtk::ScrolledWindow::new();
    let code_view = gtk::TextView::new();
    code_view.set_wrap_mode(gtk::WrapMode::Word);
    code_view.set_monospace(true);
    code_view.set_hexpand(true);
    code_view.set_vexpand(true);

    let buffer = code_view.buffer();
    // Show the robot's RoboTalk source; a robot saved without source shows
    // its decompiled code instead.
    let code_text = {
        let r = robot_rc.borrow();
        if r.source.trim().is_empty() {
            listing(&r.code)
        } else {
            r.source.replace("\r\n", "\n").replace('\r', "\n")
        }
    };
    buffer.set_text(&code_text);

    code_scroll.set_child(Some(&code_view));
    code_scroll.set_hexpand(true);
    code_scroll.set_vexpand(true);

    let info_box = gtk::Box::new(gtk::Orientation::Vertical, 10);
    info_box.set_margin_start(10);
    info_box.set_margin_end(10);
    info_box.set_margin_top(10);
    info_box.set_margin_bottom(10);
    info_box.set_width_request(200);

    let info_title = gtk::Label::new(Some("<b>Robot Info</b>"));
    info_title.set_use_markup(true);
    info_box.append(&info_title);

    let name_label = gtk::Label::new(Some(&format!("Name: {}", robot_rc.borrow().name)));
    info_box.append(&name_label);

    let energy_label = gtk::Label::new(Some(&format!(
        "Energy: {}",
        robot_rc.borrow().hardware.energy
    )));
    info_box.append(&energy_label);

    let damage_label = gtk::Label::new(Some(&format!(
        "Damage: {}",
        robot_rc.borrow().hardware.damage
    )));
    info_box.append(&damage_label);

    let shield_label = gtk::Label::new(Some(&format!(
        "Shield: {}",
        robot_rc.borrow().hardware.shield
    )));
    info_box.append(&shield_label);

    let processor_label = gtk::Label::new(Some(&format!(
        "Processor: {}",
        robot_rc.borrow().hardware.processor
    )));
    info_box.append(&processor_label);

    let memory_label = gtk::Label::new(Some(&format!(
        "Memory (NNE): {}",
        robot_rc.borrow().hardware.nne
    )));
    info_box.append(&memory_label);

    let weapons_label = gtk::Label::new(Some("<b>Weapons</b>"));
    weapons_label.set_use_markup(true);
    info_box.append(&weapons_label);

    let bullets_label = gtk::Label::new(Some(&format!(
        "Bullets: {}",
        robot_rc.borrow().hardware.bullets
    )));
    info_box.append(&bullets_label);

    let missiles_label = gtk::Label::new(Some(&format!(
        "Missiles: {}",
        robot_rc.borrow().hardware.missiles
    )));
    info_box.append(&missiles_label);

    let drones_label = gtk::Label::new(Some(&format!(
        "Drones: {}",
        robot_rc.borrow().hardware.drones
    )));
    info_box.append(&drones_label);

    let lasers_label = gtk::Label::new(Some(&format!(
        "Lasers: {}",
        robot_rc.borrow().hardware.lasers
    )));
    info_box.append(&lasers_label);

    let help_title = gtk::Label::new(Some("<b>Quick Help</b>"));
    help_title.set_use_markup(true);
    info_box.append(&help_title);

    let help_text = gtk::Label::new(Some(
        "Labels: name:\nIF: a b > label If\nMath: a b +\nFire: 1 fire' sto\nJump: label jump\nReturn: return",
    ));
    help_text.set_selectable(true);
    info_box.append(&help_text);

    let help_scroll = gtk::ScrolledWindow::new();
    help_scroll.set_child(Some(&info_box));
    help_scroll.set_width_request(220);

    paned.set_start_child(Some(&code_scroll));
    paned.set_end_child(Some(&help_scroll));
    paned.set_resize_start_child(true);
    paned.set_shrink_start_child(false);

    main_box.append(&paned);

    window.set_child(Some(&main_box));

    let robot_clone = robot_rc.clone();
    let compile_status = status_label.clone();
    let buffer_clone = buffer.clone();
    let on_compile_clone = on_compile.clone();
    compile_btn.connect_clicked(move |_| {
        let result = compile_into(&buffer_clone, &mut robot_clone.borrow_mut());
        if result.is_ok() {
            on_compile_clone(&robot_clone.borrow());
        }
        let (Ok(message) | Err(message)) = result;
        compile_status.set_text(&message);
    });

    let robot_clone2 = robot_rc.clone();
    let buffer_clone2 = buffer.clone();
    let window_clone = window.clone();
    let close_status = status_label.clone();
    compile_close_btn.connect_clicked(move |_| {
        // Stay open on a compile error, with the bad token selected.
        match compile_into(&buffer_clone2, &mut robot_clone2.borrow_mut()) {
            Ok(_) => {
                on_compile(&robot_clone2.borrow());
                window_clone.close();
            }
            Err(message) => close_status.set_text(&message),
        }
    });

    // Count Instructions: how many instructions the selection compiles to,
    // leaving out labels and the zero-time ICONx, SNDx, BEEP and DEBUG.
    let buffer_count = buffer.clone();
    let count_status = status_label.clone();
    count_btn.connect_clicked(move |_| {
        let selected = buffer_count
            .selection_bounds()
            .map(|(a, b)| buffer_count.text(&a, &b, true).to_string())
            .unwrap_or_default();
        let n = compiler::count_instructions(&selected);
        count_status.set_text(&format!(
            "{n} instructions highlighted (not counting SNDx, ICONx, BEEP and DEBUG)"
        ));
    });

    let window_clone2 = window.clone();
    cancel_btn.connect_clicked(move |_| {
        window_clone2.close();
    });

    window
}

/// Compiles the editor's text into `robot`, the way the Compile button
/// does (syntax check included). On an error the offending text is
/// selected and the robot keeps its old code. Either way, the result is a
/// status message.
fn compile_into(buffer: &gtk::TextBuffer, robot: &mut Robot) -> Result<String, String> {
    let text = buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), true)
        .to_string();
    if robot.recompile_lock {
        return Err("This robot is recompile locked".into());
    }
    match compiler::compile(&text) {
        Ok(compiled) => {
            robot.code = compiled.code;
            robot.source = text;
            let mut message = format!(
                "No errors. {} bytes, {} instructions",
                robot.source.len() + 1,
                robot.code.len()
            );
            if compiled.truncated {
                message.push_str(&format!(
                    " (cut to {} instructions)",
                    compiler::INSTRUCTION_LIMIT
                ));
            }
            Ok(message)
        }
        Err(e) => {
            let at = |byte: usize| {
                let chars = text[..byte.min(text.len())].chars().count() as i32;
                buffer.iter_at_offset(chars)
            };
            buffer.select_range(&at(e.span.start), &at(e.span.end));
            Err(format!("Bug Alert! {e}"))
        }
    }
}
