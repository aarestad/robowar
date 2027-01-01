//! The History window (VB's `HistoryWindow.frm`, opened by Show History):
//! battles fought and chronons, then each robot's kills and survival points
//! in the last battle and in all of them, and its total score.

use gtk::cairo;
use gtk::prelude::*;
use gtk4 as gtk;

use crate::arena::engine::HistorySummary;
use crate::ui::arena_view;

const COLUMNS: [&str; 6] = [
    "Robot Name",
    "Kills",
    "Survival Points",
    "Total Kills",
    "Total Survival Points",
    "Total Score",
];

/// The general figures above the table.
pub fn general_text(summary: &HistorySummary) -> String {
    format!(
        "Number of battles fought: {}\nChronons in last battle: {}\nChronons in all battles: {}",
        summary.battles, summary.last_chronons, summary.all_chronons
    )
}

/// Opens the History window; `icons` are the robots' standard icons, in
/// roster order.
pub fn create_history_window(
    parent: &impl IsA<gtk::Window>,
    summary: &HistorySummary,
    icons: &[Option<cairo::ImageSurface>],
) -> gtk::Window {
    let window = gtk::Window::builder()
        .title("History")
        .transient_for(parent)
        .modal(true)
        .resizable(false)
        .build();
    let main_box = gtk::Box::new(gtk::Orientation::Vertical, 14);
    for m in [14, 18] {
        main_box.set_margin_top(m);
        main_box.set_margin_bottom(m);
    }
    main_box.set_margin_start(18);
    main_box.set_margin_end(18);

    let general = gtk::Label::new(Some(&general_text(summary)));
    general.set_halign(gtk::Align::Start);
    general.set_xalign(0.0);
    main_box.append(&general);

    let grid = gtk::Grid::builder()
        .row_spacing(8)
        .column_spacing(18)
        .build();
    for (c, heading) in COLUMNS.iter().enumerate() {
        let label = gtk::Label::new(None);
        label.set_markup(&format!("<b>{heading}</b>"));
        label.set_halign(if c == 0 {
            gtk::Align::Start
        } else {
            gtk::Align::End
        });
        grid.attach(&label, c as i32 + 1, 0, 1, 1);
    }
    for (i, row) in summary.rows.iter().enumerate() {
        let y = i as i32 + 1;
        let thumbnail = gtk::DrawingArea::new();
        thumbnail.set_content_width(24);
        thumbnail.set_content_height(24);
        if let Some(icon) = icons.get(i).cloned().flatten() {
            thumbnail.set_draw_func(move |_, cr, w, h| arena_view::draw_thumbnail(cr, &icon, w, h));
        }
        grid.attach(&thumbnail, 0, y, 1, 1);
        let name = gtk::Label::new(Some(&format!("{}. {}", i + 1, row.name)));
        name.set_halign(gtk::Align::Start);
        grid.attach(&name, 1, y, 1, 1);
        let figures = [
            row.kills,
            row.survival,
            row.total_kills,
            row.total_survival,
            row.score,
        ];
        for (c, value) in figures.into_iter().enumerate() {
            let label = gtk::Label::new(Some(&value.to_string()));
            label.set_halign(gtk::Align::End);
            if c == figures.len() - 1 {
                label.add_css_class("heading");
            }
            grid.attach(&label, c as i32 + 2, y, 1, 1);
        }
    }
    main_box.append(&grid);

    let close = gtk::Button::with_label("Close");
    close.set_halign(gtk::Align::End);
    close.add_css_class("suggested-action");
    {
        let window = window.clone();
        close.connect_clicked(move |_| window.close());
    }
    main_box.append(&close);
    window.set_child(Some(&main_box));
    window.set_default_widget(Some(&close));
    let keys = gtk::EventControllerKey::new();
    {
        let window = window.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                window.close();
                gtk::glib::Propagation::Stop
            } else {
                gtk::glib::Propagation::Proceed
            }
        });
    }
    window.add_controller(keys);
    window
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_general_figures_read_like_vbs() {
        let summary = HistorySummary {
            battles: 3,
            last_chronons: 212,
            all_chronons: 900,
            rows: vec![],
        };
        assert_eq!(
            general_text(&summary),
            "Number of battles fought: 3\nChronons in last battle: 212\nChronons in all battles: 900"
        );
    }
}
