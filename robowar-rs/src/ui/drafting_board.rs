//! The Drafting Board (RoboWar 5's `DraftingBoard.frm`): edit a robot's
//! RoboTalk, compile it, and find your way around the code.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gio, glib};
use gtk4 as gtk;

use crate::arena::compiler::{self, listing};
use crate::arena::robot::Robot;
use crate::text_search::{self, byte_offset, char_offset};
use crate::ui::dialogs;

/// The board's widgets and state, shared by its actions.
struct Board {
    window: gtk::Window,
    view: gtk::TextView,
    buffer: gtk::TextBuffer,
    status: gtk::Label,
    robot: RefCell<Robot>,
    on_compile: Box<dyn Fn(&Robot)>,
    find_bar: gtk::Revealer,
    find_entry: gtk::Entry,
    replace_entry: gtk::Entry,
}

impl Board {
    fn text(&self) -> String {
        let b = &self.buffer;
        b.text(&b.start_iter(), &b.end_iter(), true).to_string()
    }

    /// Selects bytes `start..end` of the text and scrolls to them.
    fn select(&self, text: &str, start: usize, end: usize) {
        let at = |byte: usize| self.buffer.iter_at_offset(char_offset(text, byte) as i32);
        self.buffer.select_range(&at(start), &at(end));
        self.view.scroll_mark_onscreen(&self.buffer.get_insert());
    }

    /// The selection as byte offsets (the cursor twice if nothing is
    /// selected).
    fn selection(&self, text: &str) -> (usize, usize) {
        let (a, b) = self.buffer.selection_bounds().unwrap_or_else(|| {
            let i = self.buffer.iter_at_mark(&self.buffer.get_insert());
            (i, i)
        });
        (
            byte_offset(text, a.offset() as usize),
            byte_offset(text, b.offset() as usize),
        )
    }

    fn selected_text(&self) -> String {
        self.buffer
            .selection_bounds()
            .map(|(a, b)| self.buffer.text(&a, &b, true).to_string())
            .unwrap_or_default()
    }

    /// Compile: on success the robot gets the new code (and `on_compile`
    /// saves it); on an error the bad token is selected. Returns whether it
    /// compiled.
    fn compile(&self) -> bool {
        let result = compile_into(&self.buffer, &mut self.robot.borrow_mut());
        if result.is_ok() {
            (self.on_compile)(&self.robot.borrow());
        }
        let ok = result.is_ok();
        let (Ok(message) | Err(message)) = result;
        self.status.set_text(&message);
        ok
    }

    fn compile_and_close(&self) {
        // Stay open on a compile error, with the bad token selected.
        if self.compile() {
            self.window.close();
        }
    }

    /// Count Instructions: how many instructions the selection compiles to,
    /// leaving out labels and the zero-time ICONx, SNDx, BEEP and DEBUG.
    fn count_instructions(&self) {
        let n = compiler::count_instructions(&self.selected_text());
        self.status.set_text(&format!(
            "{n} instructions highlighted (not counting SNDx, ICONx, BEEP and DEBUG)"
        ));
    }

    /// Find: opens the find bar with the selection (trimmed) as the term.
    fn show_find(&self, focus_replace: bool) {
        let selected = self.selected_text();
        let selected = selected.trim();
        if !selected.is_empty() && !selected.contains('\n') {
            self.find_entry.set_text(selected);
        }
        self.find_bar.set_reveal_child(true);
        let entry = if focus_replace {
            &self.replace_entry
        } else {
            &self.find_entry
        };
        entry.grab_focus();
    }

    fn hide_find(&self) {
        self.find_bar.set_reveal_child(false);
        self.view.grab_focus();
    }

    /// Find Next: the next match after the selection, wrapping round.
    fn find_next(&self) -> bool {
        let term = self.find_entry.text().to_string();
        if term.is_empty() {
            self.show_find(false);
            return false;
        }
        let text = self.text();
        let (_, from) = self.selection(&text);
        match text_search::find(&text, &term, from) {
            Some(r) => {
                self.select(&text, r.start, r.end);
                self.status.set_text("");
                true
            }
            None => {
                self.status.set_text(&format!("\"{term}\" not found"));
                false
            }
        }
    }

    /// Replace: replaces the selection if it is a match, then finds the
    /// next one.
    fn replace(&self) {
        let term = self.find_entry.text().to_string();
        let text = self.text();
        let (start, end) = self.selection(&text);
        let selected_matches =
            start < end && text_search::find(&text[start..end], &term, 0) == Some(0..end - start);
        if selected_matches {
            let replacement = self.replace_entry.text();
            let (mut a, mut b) = self.buffer.selection_bounds().expect("a selection");
            self.buffer.begin_user_action();
            self.buffer.delete(&mut a, &mut b);
            self.buffer.insert(&mut a, &replacement);
            self.buffer.end_user_action();
        }
        self.find_next();
    }

    fn replace_all(&self) {
        let term = self.find_entry.text().to_string();
        let text = self.text();
        let (new, count) = text_search::replace_all(&text, &term, &self.replace_entry.text());
        if count > 0 {
            // One undoable step.
            self.buffer.begin_user_action();
            let (mut a, mut b) = self.buffer.bounds();
            self.buffer.delete(&mut a, &mut b);
            self.buffer.insert(&mut a, &new);
            self.buffer.end_user_action();
        }
        self.status
            .set_text(&format!("Replaced {count} occurrences"));
    }

    /// Find Instruction: selects the code behind machine-code instruction
    /// n, such as the one a Bug Alert names (VB's `SearchInst`).
    fn find_instruction(self: &Rc<Self>) {
        let board = self.clone();
        dialogs::prompt(
            &self.window,
            "Find Instruction",
            "Please enter the instruction number to search for (0 to 4999):",
            "",
            "Find",
            move |answer| {
                let text = board.text();
                match answer
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| compiler::instruction_span(&text, n))
                {
                    Some(span) => {
                        board.select(&text, span.start, span.end);
                        board.view.grab_focus();
                    }
                    None => dialogs::show_message(
                        &board.window,
                        "Can't find instruction",
                        &format!(
                            "The instruction number you specified ({answer}) doesn't seem to \
                             exist, or the code doesn't compile.\nInstruction numbers range \
                             from 0 to 4999 at most."
                        ),
                    ),
                }
            },
        );
    }
}

/// Opens the Drafting Board on `robot`, modal over `parent` as in VB.
/// `on_compile` gets the robot after each successful compile, with its new
/// code and source.
pub fn create_drafting_board(
    parent: &impl IsA<gtk::Window>,
    robot: Robot,
    on_compile: impl Fn(&Robot) + 'static,
) -> gtk::Window {
    let window = gtk::Window::builder()
        .title(format!("RoboWar 5 - Drafting Board: {}", robot.name))
        .transient_for(parent)
        .modal(true)
        .destroy_with_parent(true)
        .default_width(800)
        .default_height(600)
        .build();

    let main_box = gtk::Box::new(gtk::Orientation::Vertical, 0);

    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    toolbar.set_margin_start(10);
    toolbar.set_margin_end(10);
    toolbar.set_margin_top(10);
    toolbar.set_margin_bottom(10);
    let edit_menu_btn = gtk::MenuButton::builder().label("Edit").build();
    let compile_btn = gtk::Button::with_label("Compile");
    let compile_close_btn = gtk::Button::with_label("Compile & Close");
    let cancel_btn = gtk::Button::with_label("Cancel");
    let count_btn = gtk::Button::with_label("Count Instructions");
    let status = gtk::Label::new(Some("Ready to edit"));
    status.set_ellipsize(gtk::pango::EllipsizeMode::End);
    for w in [
        edit_menu_btn.upcast_ref::<gtk::Widget>(),
        compile_btn.upcast_ref(),
        compile_close_btn.upcast_ref(),
        cancel_btn.upcast_ref(),
        count_btn.upcast_ref(),
        status.upcast_ref(),
    ] {
        toolbar.append(w);
    }
    main_box.append(&toolbar);

    // The find bar: Find, Find Next, Replace and Replace All.
    let find_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    find_box.set_margin_start(10);
    find_box.set_margin_end(10);
    find_box.set_margin_bottom(8);
    let find_entry = gtk::Entry::builder()
        .placeholder_text("Find")
        .hexpand(true)
        .build();
    let replace_entry = gtk::Entry::builder()
        .placeholder_text("Replace with")
        .hexpand(true)
        .build();
    let next_btn = gtk::Button::with_label("Find Next");
    let replace_btn = gtk::Button::with_label("Replace");
    let replace_all_btn = gtk::Button::with_label("Replace All");
    let close_find_btn = gtk::Button::from_icon_name("window-close-symbolic");
    close_find_btn.set_tooltip_text(Some("Close the find bar (Escape)"));
    for w in [
        find_entry.upcast_ref::<gtk::Widget>(),
        next_btn.upcast_ref(),
        replace_entry.upcast_ref(),
        replace_btn.upcast_ref(),
        replace_all_btn.upcast_ref(),
        close_find_btn.upcast_ref(),
    ] {
        find_box.append(w);
    }
    let find_bar = gtk::Revealer::new();
    find_bar.set_child(Some(&find_box));
    main_box.append(&find_bar);

    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
    let code_scroll = gtk::ScrolledWindow::new();
    let view = gtk::TextView::new();
    view.set_wrap_mode(gtk::WrapMode::Word);
    view.set_monospace(true);
    view.set_hexpand(true);
    view.set_vexpand(true);
    let buffer = view.buffer();
    // Show the robot's RoboTalk source; a robot saved without source shows
    // its decompiled code instead. Loading it is not an undoable edit.
    let code_text = if robot.source.trim().is_empty() {
        listing(&robot.code)
    } else {
        robot.source.replace("\r\n", "\n").replace('\r', "\n")
    };
    buffer.begin_irreversible_action();
    buffer.set_text(&code_text);
    buffer.end_irreversible_action();
    buffer.place_cursor(&buffer.start_iter());
    code_scroll.set_child(Some(&view));
    code_scroll.set_hexpand(true);
    code_scroll.set_vexpand(true);

    paned.set_start_child(Some(&code_scroll));
    paned.set_end_child(Some(&info_panel(&robot)));
    // Extra width goes to the code, not the side panel.
    paned.set_resize_start_child(true);
    paned.set_shrink_start_child(false);
    paned.set_resize_end_child(false);
    paned.set_shrink_end_child(false);
    main_box.append(&paned);
    window.set_child(Some(&main_box));

    let board = Rc::new(Board {
        window: window.clone(),
        view: view.clone(),
        buffer,
        status,
        robot: RefCell::new(robot),
        on_compile: Box::new(on_compile),
        find_bar,
        find_entry: find_entry.clone(),
        replace_entry: replace_entry.clone(),
    });

    let (menu, shortcuts) = edit_actions(&board);
    edit_menu_btn.set_menu_model(Some(&menu));
    window.add_controller(shortcuts);

    let on = |button: &gtk::Button, f: fn(&Board)| {
        let board = board.clone();
        button.connect_clicked(move |_| f(&board));
    };
    on(&compile_btn, |b| {
        b.compile();
    });
    on(&compile_close_btn, Board::compile_and_close);
    on(&cancel_btn, |b| b.window.close());
    on(&count_btn, Board::count_instructions);
    on(&next_btn, |b| {
        b.find_next();
    });
    on(&replace_btn, Board::replace);
    on(&replace_all_btn, Board::replace_all);
    on(&close_find_btn, Board::hide_find);
    {
        let board = board.clone();
        find_entry.connect_activate(move |_| {
            board.find_next();
        });
    }
    {
        let board = board.clone();
        replace_entry.connect_activate(move |_| board.replace());
    }
    // Escape in the find bar closes it.
    let keys = gtk::EventControllerKey::new();
    {
        let board = board.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                board.hide_find();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
    }
    find_box.add_controller(keys);

    window
}

/// The Edit menu and its shortcuts (VB's, with ⌘ for Ctrl on macOS), as
/// actions in the window's `board` group.
fn edit_actions(board: &Rc<Board>) -> (gio::Menu, gtk::ShortcutController) {
    let group = gio::SimpleActionGroup::new();
    let shortcuts = gtk::ShortcutController::new();
    shortcuts.set_scope(gtk::ShortcutScope::Managed);
    let menu = gio::Menu::new();
    let sections: [gio::Menu; 4] = std::array::from_fn(|_| gio::Menu::new());

    let add =
        |section: &gio::Menu, name: &str, label: &str, accel: Option<&str>, f: Box<dyn Fn()>| {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(move |_, _| f());
            group.add_action(&action);
            let item = gio::MenuItem::new(Some(label), Some(&format!("board.{name}")));
            if let Some(accel) = accel {
                item.set_attribute_value("accel", Some(&accel.to_variant()));
                // The text view handles its own clipboard and undo keys.
                if !matches!(
                    name,
                    "undo" | "redo" | "cut" | "copy" | "paste" | "select-all"
                ) {
                    shortcuts.add_shortcut(gtk::Shortcut::new(
                        gtk::ShortcutTrigger::parse_string(accel),
                        Some(gtk::NamedAction::new(&format!("board.{name}"))),
                    ));
                }
            }
            section.append_item(&item);
        };
    let b = |f: fn(&Board)| -> Box<dyn Fn()> {
        let board = board.clone();
        Box::new(move || f(&board))
    };
    let clipboard = board.view.clipboard();

    add(
        &sections[0],
        "undo",
        "Undo",
        Some("<Primary>z"),
        b(|b| b.buffer.undo()),
    );
    add(
        &sections[0],
        "redo",
        "Redo",
        Some("<Primary><Shift>z"),
        b(|b| b.buffer.redo()),
    );

    {
        let (buffer, clip) = (board.buffer.clone(), clipboard.clone());
        add(
            &sections[1],
            "cut",
            "Cut",
            Some("<Primary>x"),
            Box::new(move || buffer.cut_clipboard(&clip, true)),
        );
    }
    {
        let (buffer, clip) = (board.buffer.clone(), clipboard.clone());
        add(
            &sections[1],
            "copy",
            "Copy",
            Some("<Primary>c"),
            Box::new(move || buffer.copy_clipboard(&clip)),
        );
    }
    {
        let (buffer, clip) = (board.buffer.clone(), clipboard);
        add(
            &sections[1],
            "paste",
            "Paste",
            Some("<Primary>v"),
            Box::new(move || buffer.paste_clipboard(&clip, None, true)),
        );
    }
    add(
        &sections[1],
        "select-all",
        "Select All",
        Some("<Primary>a"),
        b(|b| {
            let (start, end) = b.buffer.bounds();
            b.buffer.select_range(&start, &end);
        }),
    );

    add(
        &sections[2],
        "find",
        "Find…",
        Some("<Primary>f"),
        b(|b| b.show_find(false)),
    );
    add(
        &sections[2],
        "find-next",
        "Find Next",
        Some("<Primary>g"),
        b(|b| {
            b.find_next();
        }),
    );
    add(
        &sections[2],
        "replace",
        "Replace…",
        Some("<Primary><Shift>f"),
        b(|b| b.show_find(true)),
    );
    {
        let board = board.clone();
        add(
            &sections[2],
            "find-instruction",
            "Find Instruction…",
            Some("<Primary>h"),
            Box::new(move || board.find_instruction()),
        );
    }
    add(
        &sections[2],
        "count",
        "Count Instructions",
        Some("<Primary>i"),
        b(Board::count_instructions),
    );

    add(
        &sections[3],
        "compile",
        "Compile",
        Some("<Primary>k"),
        b(|b| {
            b.compile();
        }),
    );
    add(
        &sections[3],
        "compile-close",
        "Close and Compile",
        Some("<Primary>w"),
        b(Board::compile_and_close),
    );

    for section in &sections {
        menu.append_section(None, section);
    }

    board.window.insert_action_group("board", Some(&group));
    (menu, shortcuts)
}

/// The side panel: the robot's hardware and a RoboTalk cheat sheet.
fn info_panel(robot: &Robot) -> gtk::Widget {
    let info_box = gtk::Box::new(gtk::Orientation::Vertical, 10);
    info_box.set_margin_start(10);
    info_box.set_margin_end(10);
    info_box.set_margin_top(10);
    info_box.set_margin_bottom(10);
    let bold = |text: &str| {
        let label = gtk::Label::new(None);
        label.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(text)));
        label
    };
    info_box.append(&bold("Robot Info"));
    let hw = &robot.hardware;
    for line in [
        format!("Name: {}", robot.name),
        format!("Energy: {}", hw.energy),
        format!("Damage: {}", hw.damage),
        format!("Shield: {}", hw.shield),
        format!("Processor: {}", hw.processor),
    ] {
        info_box.append(&gtk::Label::new(Some(&line)));
    }
    info_box.append(&bold("Quick Help"));
    let help_text = gtk::Label::new(Some(
        "Labels: name:\nIF: a b > label If\nMath: a b +\nFire: 1 fire' sto\nJump: label jump\nReturn: return",
    ));
    help_text.set_selectable(true);
    info_box.append(&help_text);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_child(Some(&info_box));
    scroll.set_width_request(220);
    scroll.upcast()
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
            let at = |byte: usize| buffer.iter_at_offset(char_offset(&text, byte) as i32);
            buffer.select_range(&at(e.span.start), &at(e.span.end));
            Err(format!("Bug Alert! {e}"))
        }
    }
}
