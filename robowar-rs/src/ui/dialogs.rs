//! Small dialogs shared by the windows.

use gtk::prelude::*;
use gtk4 as gtk;

/// Asks for a line of text, like VB's `InputBox`. `on_ok` gets the trimmed
/// text if the user confirms with something non-empty.
pub fn prompt(
    parent: &impl IsA<gtk::Window>,
    title: &str,
    message: &str,
    initial: &str,
    ok_label: &str,
    on_ok: impl Fn(String) + 'static,
) {
    let dialog = gtk::Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .resizable(false)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 10);
    for m in [8, 12] {
        content.set_margin_top(m);
        content.set_margin_bottom(m);
    }
    content.set_margin_start(12);
    content.set_margin_end(12);
    let label = gtk::Label::new(Some(message));
    label.set_wrap(true);
    label.set_halign(gtk::Align::Start);
    content.append(&label);
    let entry = gtk::Entry::new();
    entry.set_text(initial);
    entry.set_activates_default(true);
    content.append(&entry);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label("Cancel");
    let ok = gtk::Button::with_label(ok_label);
    ok.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&ok);
    content.append(&buttons);
    dialog.set_child(Some(&content));
    dialog.set_default_widget(Some(&ok));
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    {
        let dialog = dialog.clone();
        let entry = entry.clone();
        ok.connect_clicked(move |_| {
            let text = entry.text().trim().to_string();
            dialog.close();
            if !text.is_empty() {
                on_ok(text);
            }
        });
    }
    dialog.present();
    entry.grab_focus();
}

/// Shows a message with an OK button.
pub fn show_message(parent: &impl IsA<gtk::Window>, message: &str, detail: &str) {
    gtk::AlertDialog::builder()
        .message(message)
        .detail(detail)
        .modal(true)
        .build()
        .show(Some(parent));
}

/// Asks a yes/no question; `on_yes` runs if the user picks `yes`.
pub fn confirm(
    parent: &impl IsA<gtk::Window>,
    message: &str,
    detail: &str,
    yes: &str,
    on_yes: impl FnOnce() + 'static,
) {
    let dialog = gtk::AlertDialog::builder()
        .message(message)
        .detail(detail)
        .buttons(["Cancel", yes])
        .cancel_button(0)
        .default_button(0)
        .modal(true)
        .build();
    dialog.choose(
        Some(parent),
        None::<&gtk::gio::Cancellable>,
        move |answer| {
            if answer == Ok(1) {
                on_yes();
            }
        },
    );
}

/// Asks for whole numbers and shows the code they make as they are typed
/// (VB asked with one `InputBox` after another, then showed the result in
/// an "Is this ok?" box). `generate` turns the numbers into code or an
/// error; Insert hands the code and the numbers to `on_insert`.
pub fn generator(
    parent: &impl IsA<gtk::Window>,
    title: &str,
    message: &str,
    fields: &[(&str, i32)],
    generate: impl Fn(&[i32]) -> Result<String, String> + 'static,
    on_insert: impl Fn(String, Vec<i32>) + 'static,
) {
    use std::cell::RefCell;
    use std::rc::Rc;

    let dialog = gtk::Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .default_width(420)
        .default_height(460)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 10);
    for m in [8, 12] {
        content.set_margin_top(m);
        content.set_margin_bottom(m);
    }
    content.set_margin_start(12);
    content.set_margin_end(12);
    if !message.is_empty() {
        let label = gtk::Label::new(Some(message));
        label.set_wrap(true);
        label.set_halign(gtk::Align::Start);
        content.append(&label);
    }
    let grid = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(10)
        .build();
    let entries: Vec<gtk::Entry> = fields
        .iter()
        .enumerate()
        .map(|(row, (label, initial))| {
            let label = gtk::Label::new(Some(label));
            label.set_halign(gtk::Align::Start);
            let entry = gtk::Entry::builder()
                .text(initial.to_string())
                .activates_default(true)
                .hexpand(true)
                .input_purpose(gtk::InputPurpose::Number)
                .build();
            grid.attach(&label, 0, row as i32, 1, 1);
            grid.attach(&entry, 1, row as i32, 1, 1);
            entry
        })
        .collect();
    content.append(&grid);
    let preview = gtk::TextView::builder()
        .editable(false)
        .monospace(true)
        .cursor_visible(false)
        .build();
    let scroll = gtk::ScrolledWindow::builder()
        .child(&preview)
        .vexpand(true)
        .has_frame(true)
        .build();
    content.append(&scroll);
    let error = gtk::Label::new(None);
    error.set_wrap(true);
    error.set_halign(gtk::Align::Start);
    error.add_css_class("error");
    content.append(&error);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label("Cancel");
    let insert = gtk::Button::with_label("Insert");
    insert.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&insert);
    content.append(&buttons);
    dialog.set_child(Some(&content));
    dialog.set_default_widget(Some(&insert));

    // The numbers and code behind the preview, which Insert uses as is
    // (so a random part doesn't change between preview and insert).
    type Generated = Option<(String, Vec<i32>)>;
    let current: Rc<RefCell<Generated>> = Rc::default();
    let update = {
        let (entries, current) = (entries.clone(), current.clone());
        let (preview, error, insert) = (preview.clone(), error.clone(), insert.clone());
        let labels: Vec<String> = fields.iter().map(|(l, _)| l.to_string()).collect();
        Rc::new(move || {
            let values: Result<Vec<i32>, String> = entries
                .iter()
                .zip(&labels)
                .map(|(e, label)| {
                    e.text().trim().parse::<i32>().map_err(|_| {
                        format!("{} must be a whole number", label.trim_end_matches(':'))
                    })
                })
                .collect();
            let result = values.and_then(|v| generate(&v).map(|code| (code, v)));
            match result {
                Ok((code, values)) => {
                    preview.buffer().set_text(&code);
                    error.set_text("");
                    insert.set_sensitive(true);
                    *current.borrow_mut() = Some((code, values));
                }
                Err(e) => {
                    preview.buffer().set_text("");
                    error.set_text(&e);
                    insert.set_sensitive(false);
                    *current.borrow_mut() = None;
                }
            }
        })
    };
    for entry in &entries {
        let update = update.clone();
        entry.connect_changed(move |_| update());
    }
    update();
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    {
        let dialog = dialog.clone();
        insert.connect_clicked(move |_| {
            if let Some((code, values)) = current.borrow_mut().take() {
                dialog.close();
                on_insert(code, values);
            }
        });
    }
    let keys = gtk::EventControllerKey::new();
    {
        let dialog = dialog.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                dialog.close();
                gtk::glib::Propagation::Stop
            } else {
                gtk::glib::Propagation::Proceed
            }
        });
    }
    dialog.add_controller(keys);
    dialog.present();
    if let Some(first) = entries.first() {
        first.grab_focus();
    }
}

/// Asks for whole numbers (VB asked with one `InputBox` after another).
/// `check` says what's wrong with them, if anything; OK hands them to
/// `on_ok`.
pub fn numbers(
    parent: &impl IsA<gtk::Window>,
    title: &str,
    message: &str,
    fields: &[(&str, i32)],
    check: impl Fn(&[i32]) -> Result<(), String> + 'static,
    on_ok: impl Fn(Vec<i32>) + 'static,
) {
    use std::rc::Rc;

    let dialog = gtk::Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .resizable(false)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 10);
    for m in [8, 12] {
        content.set_margin_top(m);
        content.set_margin_bottom(m);
    }
    content.set_margin_start(12);
    content.set_margin_end(12);
    let label = gtk::Label::new(Some(message));
    label.set_wrap(true);
    label.set_max_width_chars(48);
    label.set_halign(gtk::Align::Start);
    content.append(&label);
    let grid = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(10)
        .build();
    let entries: Vec<gtk::Entry> = fields
        .iter()
        .enumerate()
        .map(|(row, (label, initial))| {
            let label = gtk::Label::new(Some(label));
            label.set_halign(gtk::Align::Start);
            let entry = gtk::Entry::builder()
                .text(initial.to_string())
                .activates_default(true)
                .hexpand(true)
                .input_purpose(gtk::InputPurpose::Number)
                .build();
            grid.attach(&label, 0, row as i32, 1, 1);
            grid.attach(&entry, 1, row as i32, 1, 1);
            entry
        })
        .collect();
    content.append(&grid);
    let error = gtk::Label::new(None);
    error.set_halign(gtk::Align::Start);
    error.add_css_class("error");
    content.append(&error);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label("Cancel");
    let ok = gtk::Button::with_label("OK");
    ok.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&ok);
    content.append(&buttons);
    dialog.set_child(Some(&content));
    dialog.set_default_widget(Some(&ok));

    let labels: Vec<String> = fields.iter().map(|(l, _)| l.to_string()).collect();
    let values = {
        let entries = entries.clone();
        Rc::new(move || -> Result<Vec<i32>, String> {
            let v = entries
                .iter()
                .zip(&labels)
                .map(|(e, label)| {
                    e.text().trim().parse::<i32>().map_err(|_| {
                        format!("{} must be a whole number", label.trim_end_matches(':'))
                    })
                })
                .collect::<Result<Vec<i32>, String>>()?;
            check(&v)?;
            Ok(v)
        })
    };
    let update = {
        let (values, error, ok) = (values.clone(), error.clone(), ok.clone());
        Rc::new(move || {
            let result = values();
            error.set_text(result.as_ref().err().map_or("", String::as_str));
            ok.set_sensitive(result.is_ok());
        })
    };
    for entry in &entries {
        let update = update.clone();
        entry.connect_changed(move |_| update());
    }
    update();
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| dialog.close());
    }
    {
        let dialog = dialog.clone();
        ok.connect_clicked(move |_| {
            if let Ok(v) = values() {
                dialog.close();
                on_ok(v);
            }
        });
    }
    dialog.present();
    if let Some(first) = entries.first() {
        first.grab_focus();
    }
}
