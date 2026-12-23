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
