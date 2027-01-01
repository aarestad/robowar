//! The Drafting Board (RoboWar 5's `DraftingBoard.frm`): edit a robot's
//! RoboTalk, compile it, and find your way around the code.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::glib::translate::IntoGlib;
use gtk::prelude::*;
use gtk::{gio, glib};
use gtk4 as gtk;

use crate::arena::compiler::{self, Highlight, listing};
use crate::arena::robot::Robot;
use crate::config::Preferences;
use crate::macros::{self, Beginner};
use crate::text_search::{self, byte_offset, char_offset};
use crate::ui::dialogs;
use crate::ui::stations::{self, Station, Switch};

/// The board's widgets and state, shared by its actions.
struct Board {
    window: gtk::Window,
    view: gtk::TextView,
    buffer: gtk::TextBuffer,
    status: gtk::Label,
    robot: RefCell<Robot>,
    /// Gets the robot whenever its code or source changes, to save it.
    on_compile: Box<dyn Fn(&Robot)>,
    prefs: RefCell<Preferences>,
    on_prefs: Box<dyn Fn(&Preferences)>,
    find_bar: gtk::Revealer,
    find_entry: gtk::Entry,
    replace_entry: gtk::Entry,
    comment_tag: gtk::TextTag,
    label_tag: gtk::TextTag,
    /// A pending syntax recolouring, run once typing pauses.
    recolour_timer: RefCell<Option<glib::SourceId>>,
    font_css: gtk::CssProvider,
    /// Set by Cancel → Don't Save, so closing drops the edits.
    discard: Cell<bool>,
    /// Where the last Custom Aim Loop ended (VB's `limit2`), for the next
    /// one's defaults.
    custom_aim_end: Cell<i32>,
    /// Always start at x,y's last default (VB's `TheXYPos`).
    start_xy: Cell<i32>,
}

/// VB's colours: comments RGB(0, 140, 70), labels RGB(0, 25, 150).
const COMMENT_COLOUR: &str = "#008c46";
const LABEL_COLOUR: &str = "#001996";
const DEFAULT_FONT: &str = "Monospace 11";

/// The editor's text as a robot file stores it: CR LF line ends, as VB's
/// editor wrote them.
fn to_file_text(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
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

    /// Re-applies syntax colouring to the whole text (or clears it when
    /// the preference is off).
    fn recolour(&self) {
        let (start, end) = self.buffer.bounds();
        self.buffer.remove_tag(&self.comment_tag, &start, &end);
        self.buffer.remove_tag(&self.label_tag, &start, &end);
        if !self.prefs.borrow().syntax_coloring {
            return;
        }
        let text = self.text();
        // Byte offset -> character offset, for GTK.
        let mut chars = vec![0usize; text.len() + 1];
        let mut n = 0;
        for (i, c) in text.char_indices() {
            chars[i..i + c.len_utf8()].fill(n);
            n += 1;
        }
        chars[text.len()] = n;
        for (span, kind) in compiler::highlights(&text) {
            let tag = match kind {
                Highlight::Comment => &self.comment_tag,
                Highlight::Label => &self.label_tag,
            };
            let a = self.buffer.iter_at_offset(chars[span.start] as i32);
            let b = self.buffer.iter_at_offset(chars[span.end] as i32);
            self.buffer.apply_tag(tag, &a, &b);
        }
    }

    /// Recolours once typing pauses.
    fn schedule_recolour(self: &Rc<Self>) {
        if let Some(id) = self.recolour_timer.borrow_mut().take() {
            id.remove();
        }
        let board = Rc::downgrade(self);
        let id = glib::timeout_add_local_once(Duration::from_millis(250), move || {
            if let Some(board) = board.upgrade() {
                board.recolour_timer.borrow_mut().take();
                board.recolour();
            }
        });
        *self.recolour_timer.borrow_mut() = Some(id);
    }

    /// Applies the font preference to the code.
    fn apply_font(&self) {
        let prefs = self.prefs.borrow();
        let desc = gtk::pango::FontDescription::from_string(
            prefs.draft_font.as_deref().unwrap_or(DEFAULT_FONT),
        );
        let mut css = String::from("textview.robowar-code {");
        if let Some(family) = desc.family() {
            css.push_str(&format!(" font-family: \"{family}\";"));
        }
        if desc.size() > 0 {
            css.push_str(&format!(
                " font-size: {}pt;",
                f64::from(desc.size()) / f64::from(gtk::pango::SCALE)
            ));
        }
        css.push_str(&format!(" font-weight: {};", desc.weight().into_glib()));
        if desc.style() == gtk::pango::Style::Italic {
            css.push_str(" font-style: italic;");
        }
        css.push_str(" }");
        self.font_css.load_from_string(&css);
    }

    /// Changes a preference and saves it.
    fn set_pref(&self, change: impl FnOnce(&mut Preferences)) {
        change(&mut self.prefs.borrow_mut());
        (self.on_prefs)(&self.prefs.borrow());
    }

    /// The robot as the editor has it: the text (with CR LF line ends) and
    /// the cursor position, and with Auto Compile on, freshly compiled
    /// without the syntax check (VB's `SkrivKoden`, when the board closes).
    fn edited_robot(&self) -> Robot {
        let mut robot = self.robot.borrow().clone();
        let text = self.text();
        robot.source = to_file_text(&text);
        let prefs = self.prefs.borrow();
        robot.cursor_position = if prefs.reset_cursor_position {
            0
        } else {
            self.buffer.cursor_position()
        };
        if prefs.auto_recompile
            && !robot.recompile_lock
            && !robot.c_robot
            && let Ok(compiled) = compiler::compile_unchecked(&text)
        {
            robot.code = compiled.code;
        }
        robot
    }

    /// Closing the board saves the robot, as VB does, unless the user
    /// chose Don't Save.
    fn save_on_close(&self) {
        if self.discard.get() {
            return;
        }
        let robot = self.edited_robot();
        if robot != *self.robot.borrow() {
            *self.robot.borrow_mut() = robot;
            (self.on_compile)(&self.robot.borrow());
        }
    }

    /// Cancel: asks before dropping unsaved edits (VB's "Are you sure you
    /// don't want to save your changes?").
    fn cancel(self: &Rc<Self>) {
        if !self.buffer.is_modified() {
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
        let board = self.clone();
        dialog.choose(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |answer| match answer {
                Ok(1) => board.window.close(),
                Ok(2) => {
                    board.discard.set(true);
                    board.window.close();
                }
                _ => {}
            },
        );
    }

    /// Text Font and Size: a font chooser; the choice is saved.
    fn choose_font(self: &Rc<Self>) {
        let current = gtk::pango::FontDescription::from_string(
            self.prefs
                .borrow()
                .draft_font
                .as_deref()
                .unwrap_or(DEFAULT_FONT),
        );
        let board = self.clone();
        gtk::FontDialog::builder()
            .title("Text Font and Size")
            .modal(true)
            .build()
            .choose_font(
                Some(&self.window),
                Some(&current),
                None::<&gio::Cancellable>,
                move |chosen| {
                    if let Ok(desc) = chosen {
                        board.set_pref(|p| p.draft_font = Some(desc.to_string()));
                        board.apply_font();
                    }
                },
            );
    }

    fn reset_font(&self) {
        self.set_pref(|p| p.draft_font = None);
        self.apply_font();
    }

    /// Print: the code, with line numbers if Print Line Numbers is on.
    fn print(&self) {
        let op = print_operation(
            &self.robot.borrow().name,
            &self.text(),
            &self.prefs.borrow(),
        );
        if let Err(e) = op.run(gtk::PrintOperationAction::PrintDialog, Some(&self.window)) {
            self.status.set_text(&format!("Could not print: {e}"));
        }
    }

    /// Compile: on success the robot gets the new code (and `on_compile`
    /// saves it); on an error the bad token is selected. Returns whether it
    /// compiled.
    fn compile(&self) -> bool {
        let result = compile_into(&self.buffer, &mut self.robot.borrow_mut());
        if result.is_ok() {
            self.robot.borrow_mut().cursor_position = self.edited_robot().cursor_position;
            (self.on_compile)(&self.robot.borrow());
            self.buffer.set_modified(false);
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
    /// Recompile Lock: saved to the robot file at once, as in VB, without
    /// the code being edited.
    fn set_recompile_lock(&self, on: bool) {
        self.robot.borrow_mut().recompile_lock = on;
        (self.on_compile)(&self.robot.borrow());
        self.status.set_text(if on {
            "Recompile locked: the code can't be compiled"
        } else {
            "Recompile lock removed"
        });
    }

    /// RoboTalk Robot / C Robot. Returns whether the robot is now a C
    /// robot. RoboWar 5 turned C into RoboTalk with a separate library
    /// (`roboc.dll`) that isn't available, so a robot can be switched back
    /// to RoboTalk but not to C.
    fn set_c_robot(&self, c: bool) -> bool {
        if c {
            if !self.robot.borrow().c_robot {
                dialogs::show_message(
                    &self.window,
                    "C robots aren't supported",
                    "RoboWar 5 compiled C robots with a separate translator (roboc.dll) \
                     that isn't available, so robots here are written in RoboTalk.",
                );
            }
        } else if self.robot.borrow().c_robot {
            self.robot.borrow_mut().c_robot = false;
            (self.on_compile)(&self.robot.borrow());
            self.status.set_text("This is now a RoboTalk robot");
        }
        self.robot.borrow().c_robot
    }

    /// Puts `code` in place of the selection, as one undoable edit. A space
    /// or line break is added where it would otherwise run into the text
    /// either side (VB's didn't, so `1 print drop` could merge with the
    /// next word).
    fn insert_code(&self, code: &str) {
        self.buffer.begin_user_action();
        self.buffer.delete_selection(true, true);
        let at = self.buffer.iter_at_mark(&self.buffer.get_insert());
        let mut before = at;
        let joins_before = before.backward_char()
            && !before.char().is_whitespace()
            && code.chars().next().is_some_and(|c| !c.is_whitespace());
        let joins_after = !at.is_end()
            && !at.char().is_whitespace()
            && code.chars().last().is_some_and(|c| !c.is_whitespace());
        let code = format!(
            "{}{code}{}",
            if joins_before { " " } else { "" },
            if joins_after { "\n" } else { "" }
        );
        self.buffer.insert_at_cursor(&code);
        self.buffer.end_user_action();
        self.view.scroll_mark_onscreen(&self.buffer.get_insert());
        self.view.grab_focus();
    }

    /// A Beginners menu item: its edit, or a message saying why not.
    fn beginner(&self, item: Beginner) {
        let text = self.text();
        let cursor = byte_offset(&text, self.buffer.cursor_position().max(0) as usize);
        match item.edit(&text, cursor) {
            Ok(edit) => {
                self.buffer.begin_user_action();
                for (pos, s) in edit.inserts.iter().rev() {
                    let mut at = self.buffer.iter_at_offset(char_offset(&text, *pos) as i32);
                    self.buffer.insert(&mut at, s);
                }
                self.buffer.end_user_action();
                let new_text = edit.apply(&text);
                let at = self
                    .buffer
                    .iter_at_offset(char_offset(&new_text, edit.cursor) as i32);
                self.buffer.place_cursor(&at);
                self.view.scroll_mark_onscreen(&self.buffer.get_insert());
                self.view.grab_focus();
            }
            Err(why) => dialogs::show_message(&self.window, item.label(), &why),
        }
    }

    /// Asks for numbers, previews the code they make, and inserts it.
    fn generate(
        self: &Rc<Self>,
        title: &str,
        message: &str,
        fields: &[(&str, i32)],
        make: impl Fn(&[i32]) -> Result<String, String> + 'static,
        after: impl Fn(&Board, &[i32]) + 'static,
    ) {
        let board = self.clone();
        dialogs::generator(
            &self.window,
            title,
            message,
            fields,
            make,
            move |code, values| {
                board.insert_code(&code);
                after(&board, &values);
            },
        );
    }

    fn aim_loop(self: &Rc<Self>) {
        self.generate(
            "Insert Aim Loop",
            "Aims all round the circle, twelve directions at a time.",
            &[("Degrees between each check:", 10)],
            |v| macros::aim_loop(v[0]),
            |_, _| {},
        );
    }

    fn look_routine(self: &Rc<Self>) {
        self.generate(
            "Insert Look Routine",
            "Looks either side of the turret, further each time.",
            &[("Degrees between each check:", 3), ("Max look value:", 24)],
            |v| macros::look_routine(v[0], v[1]),
            |_, _| {},
        );
    }

    fn custom_aim_loop(self: &Rc<Self>) {
        let end = self.custom_aim_end.get();
        self.generate(
            "Insert Custom Aim Loop",
            "Aims from one angle to another. The next loop starts where this one ends.",
            &[
                ("Degrees between each check:", 10),
                ("From:", end - 10),
                ("To:", end + 100),
            ],
            |v| macros::custom_aim_loop(v[0], v[1], v[2]),
            |b, v| b.custom_aim_end.set(v[2] - v[0]),
        );
    }

    fn animated_aim_loop(self: &Rc<Self>) {
        let processor = i32::from(self.robot.borrow().hardware.processor);
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let rng = RefCell::new(crate::arena::rng::Rng::new(seed));
        self.generate(
            "Insert Animated Aim Loop",
            "An aim loop that switches from icon 2 to 9 as it goes.",
            &[
                ("Degrees between each check:", 10),
                ("Chronons per icon (1–5, lower is faster):", 4),
            ],
            move |v| {
                macros::animated_aim_loop(v[0], v[1], processor, || {
                    (360.0 * rng.borrow_mut().next_f64()) as i32
                })
            },
            |_, _| {},
        );
    }

    fn edge_limits(self: &Rc<Self>) {
        self.generate(
            "Set Edge Interrupts Limits",
            "How near the edges would you like your robot to go?",
            &[("Distance from the edges:", 15)],
            |v| Ok(macros::edge_limits(v[0])),
            |_, _| {},
        );
    }

    fn always_start_at(self: &Rc<Self>) {
        let xy = match self.start_xy.get() {
            0 => 200,
            n => n / 2,
        };
        self.start_xy.set(xy);
        self.generate(
            "Debugging - Always start at x,y",
            "Drives the robot to this point at the start of each battle.",
            &[("X position:", xy), ("Y position:", xy)],
            |v| Ok(macros::always_start_at(v[0], v[1])),
            |_, _| {},
        );
    }

    /// One of the custom macros: the file's text goes in as it is.
    fn insert_macro_file(&self, path: &std::path::Path) {
        match std::fs::read(path) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
                self.insert_code(&text);
            }
            Err(e) => {
                dialogs::show_message(&self.window, "Could not read the macro", &e.to_string())
            }
        }
    }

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
/// `on_compile` gets the robot whenever it changes (a compile, or closing
/// the board, which saves the code as VB does); `on_prefs` gets the
/// preferences when the board's Options change them.
pub fn create_drafting_board(
    parent: &impl IsA<gtk::Window>,
    robot: Robot,
    prefs: Preferences,
    on_compile: impl Fn(&Robot) + 'static,
    on_prefs: impl Fn(&Preferences) + 'static,
    switch: Switch,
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
    let options_menu_btn = gtk::MenuButton::builder().label("Options").build();
    let macros_menu_btn = gtk::MenuButton::builder().label("Macros").build();
    let beginners_menu_btn = gtk::MenuButton::builder().label("Beginners").build();
    let settings_menu_btn = gtk::MenuButton::builder().label("Robot Settings").build();
    let view_menu_btn = gtk::MenuButton::builder().label("View").build();
    let compile_btn = gtk::Button::with_label("Compile");
    let compile_close_btn = gtk::Button::with_label("Compile & Close");
    let cancel_btn = gtk::Button::with_label("Cancel");
    let count_btn = gtk::Button::with_label("Count Instructions");
    let status = gtk::Label::new(Some("Ready to edit"));
    status.set_ellipsize(gtk::pango::EllipsizeMode::End);
    for w in [
        edit_menu_btn.upcast_ref::<gtk::Widget>(),
        macros_menu_btn.upcast_ref(),
        beginners_menu_btn.upcast_ref(),
        settings_menu_btn.upcast_ref(),
        options_menu_btn.upcast_ref(),
        view_menu_btn.upcast_ref(),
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
    view.add_css_class("robowar-code");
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
    buffer.set_modified(false);
    // Back where the cursor was when the robot was last saved.
    let cursor = robot.cursor_position.clamp(0, buffer.char_count());
    buffer.place_cursor(&buffer.iter_at_offset(cursor));
    let comment_tag = buffer
        .create_tag(Some("comment"), &[("foreground", &COMMENT_COLOUR)])
        .expect("new tag");
    let label_tag = buffer
        .create_tag(Some("label"), &[("foreground", &LABEL_COLOUR)])
        .expect("new tag");
    let font_css = gtk::CssProvider::new();
    gtk::style_context_add_provider_for_display(
        &view.display(),
        &font_css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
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
        prefs: RefCell::new(prefs),
        on_prefs: Box::new(on_prefs),
        find_bar,
        find_entry: find_entry.clone(),
        replace_entry: replace_entry.clone(),
        comment_tag,
        label_tag,
        recolour_timer: RefCell::default(),
        font_css,
        discard: Cell::new(false),
        custom_aim_end: Cell::new(0),
        start_xy: Cell::new(0),
    });
    board.apply_font();
    board.recolour();
    {
        let board = Rc::downgrade(&board);
        board_buffer_changed(&board);
    }
    {
        let board = board.clone();
        window.connect_close_request(move |_| {
            board.save_on_close();
            glib::Propagation::Proceed
        });
    }
    {
        let view = view.clone();
        glib::idle_add_local_once(move || {
            view.scroll_mark_onscreen(&view.buffer().get_insert());
            view.grab_focus();
        });
    }

    let Menus {
        edit: menu,
        options,
        macros: macros_menu,
        beginners,
        robot_settings,
        shortcuts,
    } = edit_actions(&board);
    settings_menu_btn.set_menu_model(Some(&robot_settings));
    macros_menu_btn.set_menu_model(Some(&macros_menu));
    beginners_menu_btn.set_menu_model(Some(&beginners));
    edit_menu_btn.set_menu_model(Some(&menu));
    options_menu_btn.set_menu_model(Some(&options));
    window.add_controller(shortcuts);
    {
        // Leaving saves the code, as closing the board does.
        let window = window.clone();
        let view_menu =
            stations::add_station_keys(&board.window, Station::DraftingBoard, switch, move || {
                window.close()
            });
        view_menu_btn.set_menu_model(Some(&view_menu));
    }

    let on = |button: &gtk::Button, f: fn(&Board)| {
        let board = board.clone();
        button.connect_clicked(move |_| f(&board));
    };
    on(&compile_btn, |b| {
        b.compile();
    });
    on(&compile_close_btn, Board::compile_and_close);
    {
        let board = board.clone();
        cancel_btn.connect_clicked(move |_| board.cancel());
    }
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
/// The board's menus and their shortcuts.
struct Menus {
    edit: gio::Menu,
    options: gio::Menu,
    macros: gio::Menu,
    beginners: gio::Menu,
    robot_settings: gio::Menu,
    shortcuts: gtk::ShortcutController,
}

fn edit_actions(board: &Rc<Board>) -> Menus {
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
            Some("<Primary><Shift>h"),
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
    add(
        &sections[3],
        "print",
        "Print…",
        Some("<Primary>p"),
        b(Board::print),
    );

    // Options: VB's Preference menu.
    let options = gio::Menu::new();
    let fonts = gio::Menu::new();
    {
        let board = board.clone();
        add(
            &fonts,
            "font",
            "Text Font and Size…",
            None,
            Box::new(move || board.choose_font()),
        );
    }
    add(
        &fonts,
        "reset-font",
        "Reset Font to Default",
        None,
        b(Board::reset_font),
    );
    options.append_section(None, &fonts);
    let toggles = gio::Menu::new();
    let toggle = |name: &str,
                  label: &str,
                  get: fn(&Preferences) -> bool,
                  set: fn(&mut Preferences, bool)| {
        let on = get(&board.prefs.borrow());
        let action = gio::SimpleAction::new_stateful(name, None, &on.to_variant());
        let board = board.clone();
        action.connect_activate(move |action, _| {
            let on = !action
                .state()
                .and_then(|s| s.get::<bool>())
                .unwrap_or(false);
            action.set_state(&on.to_variant());
            board.set_pref(|p| set(p, on));
            if action.name() == "syntax-coloring" {
                board.recolour();
            }
        });
        group.add_action(&action);
        toggles.append(Some(label), Some(&format!("board.{name}")));
    };
    toggle(
        "syntax-coloring",
        "Syntax Coloring",
        |p| p.syntax_coloring,
        |p, on| p.syntax_coloring = on,
    );
    toggle(
        "auto-compile",
        "Auto Compile",
        |p| p.auto_recompile,
        |p, on| p.auto_recompile = on,
    );
    toggle(
        "print-line-numbers",
        "Print Line Numbers",
        |p| p.print_instruction_numbers,
        |p, on| p.print_instruction_numbers = on,
    );
    toggle(
        "reset-cursor",
        "Reset Cursor Position",
        |p| p.reset_cursor_position,
        |p, on| p.reset_cursor_position = on,
    );
    options.append_section(None, &toggles);

    for section in &sections {
        menu.append_section(None, section);
    }

    board.window.insert_action_group("board", Some(&group));
    // Macros, with VB's shortcuts.
    let macros_menu = gio::Menu::new();
    let generators = gio::Menu::new();
    let r = |f: fn(&Rc<Board>)| -> Box<dyn Fn()> {
        let board = board.clone();
        Box::new(move || f(&board))
    };
    add(
        &generators,
        "aim-loop",
        "Insert Aim Loop…",
        Some("<Primary>t"),
        r(Board::aim_loop),
    );
    add(
        &generators,
        "look-routine",
        "Insert Look Routine…",
        None,
        r(Board::look_routine),
    );
    add(
        &generators,
        "custom-aim-loop",
        "Insert Custom Aim Loop…",
        None,
        r(Board::custom_aim_loop),
    );
    add(
        &generators,
        "animated-aim-loop",
        "Insert Animated Aim Loop…",
        None,
        r(Board::animated_aim_loop),
    );
    add(
        &generators,
        "edge-limits",
        "Set Edge Interrupts Limits to…",
        Some("<Primary>e"),
        r(Board::edge_limits),
    );
    macros_menu.append_section(None, &generators);
    let debugging = gio::Menu::new();
    add(
        &debugging,
        "dead-loop",
        "Debugging - Insert Dead Loop",
        Some("<Primary>d"),
        b(|b| b.insert_code(macros::dead_loop(&b.text()))),
    );
    add(
        &debugging,
        "start-at",
        "Debugging - Always start at x,y…",
        None,
        r(Board::always_start_at),
    );
    for (name, label, accel, code) in macros::SNIPPETS {
        let board = board.clone();
        add(
            &debugging,
            name,
            label,
            Some(accel),
            Box::new(move || board.insert_code(code)),
        );
    }
    let history = gio::Menu::new();
    for (n, label, _) in macros::HISTORY {
        let board = board.clone();
        add(
            &history,
            &format!("history-{n}"),
            &format!("Set History to {label}"),
            None,
            Box::new(move || board.insert_code(&macros::history(n))),
        );
    }
    debugging.append_submenu(Some("History"), &history);
    macros_menu.append_section(None, &debugging);
    let files = gio::Menu::new();
    let keys = ["F6", "F7", "F8", "F9", "F11", "F12"];
    let dir = crate::ui::main_window::get_resources_path().join("macros");
    for (i, (name, path)) in macros::macro_files(&dir).into_iter().enumerate() {
        let board = board.clone();
        add(
            &files,
            &format!("macro-{i}"),
            &name,
            Some(keys[i]),
            Box::new(move || board.insert_macro_file(&path)),
        );
    }
    macros_menu.append_section(None, &files);

    let beginners = gio::Menu::new();
    let about = gio::Menu::new();
    let steps = gio::Menu::new();
    for item in Beginner::ALL {
        let board = board.clone();
        let section = if item == Beginner::About {
            &about
        } else {
            &steps
        };
        add(
            section,
            item.action_name(),
            item.label(),
            None,
            Box::new(move || board.beginner(item)),
        );
    }
    beginners.append_section(None, &about);
    beginners.append_section(None, &steps);

    // Robot Settings: the language, and Recompile Lock.
    let robot_settings = gio::Menu::new();
    let language = gio::Menu::new();
    {
        let c = board.robot.borrow().c_robot;
        let state = if c { "c" } else { "robotalk" };
        let action = gio::SimpleAction::new_stateful(
            "language",
            Some(glib::VariantTy::STRING),
            &state.to_variant(),
        );
        let board = board.clone();
        action.connect_activate(move |action, choice| {
            let want_c = choice.and_then(|v| v.get::<String>()).as_deref() == Some("c");
            let is_c = board.set_c_robot(want_c);
            action.set_state(&(if is_c { "c" } else { "robotalk" }).to_variant());
        });
        group.add_action(&action);
        language.append(Some("RoboTalk Robot"), Some("board.language::robotalk"));
        language.append(Some("C Robot"), Some("board.language::c"));
    }
    robot_settings.append_section(None, &language);
    let lock = gio::Menu::new();
    {
        let locked = board.robot.borrow().recompile_lock;
        let action = gio::SimpleAction::new_stateful("recompile-lock", None, &locked.to_variant());
        let board = board.clone();
        action.connect_activate(move |action, _| {
            let on = !action
                .state()
                .and_then(|s| s.get::<bool>())
                .unwrap_or(false);
            action.set_state(&on.to_variant());
            board.set_recompile_lock(on);
        });
        group.add_action(&action);
        lock.append(Some("Recompile Lock"), Some("board.recompile-lock"));
    }
    robot_settings.append_section(None, &lock);

    Menus {
        edit: menu,
        options,
        macros: macros_menu,
        beginners,
        robot_settings,
        shortcuts,
    }
}

/// Recolours (after a pause) whenever the text changes.
fn board_buffer_changed(board: &std::rc::Weak<Board>) {
    let Some(b) = board.upgrade() else { return };
    let board = board.clone();
    b.buffer.connect_changed(move |_| {
        if let Some(board) = board.upgrade() {
            board.schedule_recolour();
        }
    });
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
    if robot.c_robot {
        return Err(
            "This is a C robot, which can't be compiled here (Robot Settings ▸ RoboTalk Robot \
             makes it a RoboTalk robot)"
                .into(),
        );
    }
    match compiler::compile(&text) {
        Ok(compiled) => {
            robot.code = compiled.code;
            robot.source = to_file_text(&text);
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

/// A print job for a robot's code, with line numbers if the preference
/// asks for them. Run it with a print dialog, or export it to PDF.
pub fn print_operation(name: &str, text: &str, prefs: &Preferences) -> gtk::PrintOperation {
    let numbered = prefs.print_instruction_numbers;
    let lines: Rc<Vec<String>> = Rc::new(
        text.lines()
            .enumerate()
            .map(|(i, line)| {
                let line = line.replace('\t', "    ");
                if numbered {
                    format!("{:>5}  {line}", i + 1)
                } else {
                    line
                }
            })
            .collect(),
    );
    let mut font = gtk::pango::FontDescription::from_string(
        prefs.draft_font.as_deref().unwrap_or(DEFAULT_FONT),
    );
    font.set_size(10 * gtk::pango::SCALE);
    let op = gtk::PrintOperation::new();
    op.set_job_name(name);
    op.set_unit(gtk::Unit::Points);
    // Each page's first and last line, worked out once the page size
    // is known.
    let pages: Rc<RefCell<Vec<(usize, usize)>>> = Rc::default();
    let layout_for = {
        let font = font.clone();
        move |ctx: &gtk::PrintContext| {
            let layout = ctx.create_pango_layout();
            layout.set_font_description(Some(&font));
            layout.set_width((ctx.width() * f64::from(gtk::pango::SCALE)) as i32);
            layout.set_wrap(gtk::pango::WrapMode::WordChar);
            layout
        }
    };
    let height_of = |layout: &gtk::pango::Layout, line: &str| {
        layout.set_text(if line.is_empty() { " " } else { line });
        f64::from(layout.size().1) / f64::from(gtk::pango::SCALE)
    };
    {
        let (lines, pages, layout_for) = (lines.clone(), pages.clone(), layout_for.clone());
        op.connect_begin_print(move |op, ctx| {
            let layout = layout_for(ctx);
            let mut out = Vec::new();
            let (mut first, mut used) = (0, 0.0);
            for (i, line) in lines.iter().enumerate() {
                let h = height_of(&layout, line);
                if used + h > ctx.height() && i > first {
                    out.push((first, i));
                    (first, used) = (i, 0.0);
                }
                used += h;
            }
            out.push((first, lines.len()));
            op.set_n_pages(out.len() as i32);
            *pages.borrow_mut() = out;
        });
    }
    op.connect_draw_page(move |_, ctx, page| {
        let Some(&(first, last)) = pages.borrow().get(page as usize) else {
            return;
        };
        let cr = ctx.cairo_context();
        cr.set_source_rgb(0.0, 0.0, 0.0);
        let layout = layout_for(ctx);
        let mut y = 0.0;
        for line in &lines[first..last] {
            let h = height_of(&layout, line);
            cr.move_to(0.0, y);
            pangocairo::functions::show_layout(&cr, &layout);
            y += h;
        }
    });
    op
}
