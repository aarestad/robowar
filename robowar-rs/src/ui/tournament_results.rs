//! The results window for tournaments and tests (VB's
//! `TournamentResults.frm`): the tables, where they were saved, and Save
//! As for another copy.

use std::path::PathBuf;

use gtk::gio;
use gtk::prelude::*;
use gtk4 as gtk;

use crate::tournament::Report;
use crate::ui::dialogs;

/// Shows `report`. `text` is the results file's text (for Save As);
/// `saved` says where it was written, or why it wasn't, and `log` the
/// same for the battle log, if one was kept.
pub fn create_tournament_results_window(
    parent: &impl IsA<gtk::Window>,
    report: &Report,
    text: &str,
    saved: Result<PathBuf, String>,
    log: Option<Result<PathBuf, String>>,
) -> gtk::Window {
    let window = gtk::Window::builder()
        .title(&report.title)
        .transient_for(parent)
        .modal(true)
        .resizable(false)
        .build();
    let main_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
    for m in [14, 18] {
        main_box.set_margin_top(m);
        main_box.set_margin_bottom(m);
    }
    main_box.set_margin_start(18);
    main_box.set_margin_end(18);

    let tables = gtk::Box::new(gtk::Orientation::Vertical, 18);
    let many = report.sections.len() > 1;
    let align = |c: usize| {
        if c == 1 {
            gtk::Align::Start
        } else {
            gtk::Align::End
        }
    };
    for section in &report.sections {
        let part = gtk::Box::new(gtk::Orientation::Vertical, 8);
        if many {
            let heading = gtk::Label::new(Some(&section.heading));
            heading.add_css_class("title-4");
            heading.set_halign(gtk::Align::Start);
            part.append(&heading);
        }
        let grid = gtk::Grid::builder()
            .row_spacing(6)
            .column_spacing(18)
            .build();
        // A rank column, then the section's own.
        let headings = std::iter::once("").chain(section.columns.iter().map(String::as_str));
        for (c, h) in headings.enumerate() {
            let l = gtk::Label::new(None);
            l.set_markup(&format!("<b>{}</b>", gtk::glib::markup_escape_text(h)));
            l.set_halign(align(c));
            grid.attach(&l, c as i32, 0, 1, 1);
        }
        for (i, row) in section.rows.iter().enumerate() {
            let picked = section.highlight == Some(i);
            let cells = std::iter::once(format!("{}.", i + 1)).chain(row.iter().cloned());
            for (c, text) in cells.enumerate() {
                let l = gtk::Label::new(Some(&text));
                l.set_halign(align(c));
                if picked {
                    l.add_css_class("heading");
                    l.add_css_class("accent");
                }
                grid.attach(&l, c as i32, i as i32 + 1, 1, 1);
            }
        }
        part.append(&grid);
        if let Some(footer) = &section.footer {
            let l = gtk::Label::new(Some(footer));
            l.add_css_class("heading");
            l.set_halign(gtk::Align::Start);
            part.append(&l);
        }
        tables.append(&part);
    }
    let scroller = gtk::ScrolledWindow::builder()
        .child(&tables)
        .propagate_natural_width(true)
        .propagate_natural_height(true)
        .max_content_height(520)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    main_box.append(&scroller);

    let note = gtk::Label::new(Some(&match &saved {
        Ok(path) => format!("Saved in {}", path.display()),
        Err(e) => e.clone(),
    }));
    note.set_halign(gtk::Align::Start);
    note.set_wrap(true);
    note.set_max_width_chars(70);
    note.set_xalign(0.0);
    note.add_css_class(if saved.is_ok() { "dim-label" } else { "error" });
    main_box.append(&note);
    if let Some(log) = &log {
        let l = gtk::Label::new(Some(&match log {
            Ok(path) => format!("Battle log saved in {}", path.display()),
            Err(e) => e.clone(),
        }));
        l.set_halign(gtk::Align::Start);
        l.set_wrap(true);
        l.set_max_width_chars(70);
        l.set_xalign(0.0);
        l.add_css_class(if log.is_ok() { "dim-label" } else { "error" });
        main_box.append(&l);
    }

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.set_halign(gtk::Align::End);
    let save_as = gtk::Button::with_label("Save As…");
    let ok = gtk::Button::with_label("OK");
    ok.add_css_class("suggested-action");
    buttons.append(&save_as);
    buttons.append(&ok);
    main_box.append(&buttons);
    window.set_child(Some(&main_box));
    window.set_default_widget(Some(&ok));
    {
        let window = window.clone();
        ok.connect_clicked(move |_| window.close());
    }
    {
        let (window, text) = (window.clone(), text.to_string());
        let initial = saved
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "Results.txt".into());
        save_as.connect_clicked(move |_| {
            let dialog = gtk::FileDialog::builder()
                .title("Save Results")
                .initial_name(initial.as_str())
                .modal(true)
                .build();
            let (parent, text) = (window.clone(), text.clone());
            dialog.save(Some(&window), None::<&gio::Cancellable>, move |result| {
                if let Some(path) = result.ok().and_then(|f| f.path())
                    && let Err(e) = std::fs::write(&path, &text)
                {
                    dialogs::show_message(&parent, "Could not save the results", &e.to_string());
                }
            });
        });
    }
    window
}
