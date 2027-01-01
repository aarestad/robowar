//! The Tournament Results window (VB's `TournamentResults.frm`): the final
//! standings, where they were saved, and Save As for another copy.

use std::path::PathBuf;

use gtk::gio;
use gtk::prelude::*;
use gtk4 as gtk;

use crate::tournament::Results;
use crate::ui::dialogs;

/// Shows `results` for robots `names`. `text` is the results file's text
/// (for Save As); `saved` says where it was written, or why it wasn't.
pub fn create_tournament_results_window(
    parent: &impl IsA<gtk::Window>,
    results: &Results,
    names: &[String],
    text: &str,
    saved: Result<PathBuf, String>,
) -> gtk::Window {
    let window = gtk::Window::builder()
        .title(if results.teams {
            "Team Results"
        } else {
            "Tournament Results"
        })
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

    let mut headings = if results.teams {
        vec!["", "Team", "Score"]
    } else {
        vec!["", "Name", "Solo", "Group", "Total"]
    };
    if results.has_circle() {
        headings.extend(["WC Solo", "WC Group", "Final"]);
    }
    let grid = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(18)
        .build();
    for (c, h) in headings.iter().enumerate() {
        let l = gtk::Label::new(None);
        l.set_markup(&format!("<b>{h}</b>"));
        l.set_halign(if c == 1 {
            gtk::Align::Start
        } else {
            gtk::Align::End
        });
        grid.attach(&l, c as i32, 0, 1, 1);
    }
    for (i, s) in results.standings.iter().enumerate() {
        let y = i as i32 + 1;
        let mut cells = vec![
            format!("{}.", i + 1),
            names.get(s.entry).cloned().unwrap_or_default(),
        ];
        if !results.teams {
            cells.extend([s.solo.to_string(), s.group.to_string()]);
        }
        cells.push(s.total.to_string());
        if let Some(c) = s.circle {
            cells.extend([
                c.solo.to_string(),
                c.group.to_string(),
                c.final_score.to_string(),
            ]);
        } else if results.has_circle() {
            cells.extend([String::new(), String::new(), String::new()]);
        }
        let last = cells.len() - 1;
        for (c, text) in cells.into_iter().enumerate() {
            let l = gtk::Label::new(Some(&text));
            l.set_halign(if c == 1 {
                gtk::Align::Start
            } else {
                gtk::Align::End
            });
            if c == last || (c == 1 && i == 0) {
                l.add_css_class("heading");
            }
            grid.attach(&l, c as i32, y, 1, 1);
        }
    }
    let scroller = gtk::ScrolledWindow::builder()
        .child(&grid)
        .propagate_natural_width(true)
        .propagate_natural_height(true)
        .max_content_height(480)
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
        save_as.connect_clicked(move |_| {
            let dialog = gtk::FileDialog::builder()
                .title("Save Tournament Results")
                .initial_name("Tournament Results.txt")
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
