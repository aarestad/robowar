//! The Icon Factory's pixel editor: a 32 × 32 icon drawn big enough to
//! edit pixel by pixel (the tutorial describes one; RoboWar 5 never had
//! it). The editing itself is `crate::icon_edit`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use gtk4 as gtk;

use crate::icon::ICON_SIZE;
use crate::icon_edit::{Canvas, PALETTE, TRANSPARENT};

/// Screen pixels per icon pixel.
const ZOOM: i32 = 14;
const SIDE: i32 = ICON_SIZE as i32 * ZOOM;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    Pencil,
    Fill,
    Pick,
}

struct Editor {
    window: gtk::Window,
    canvas: RefCell<Canvas>,
    original: Vec<u32>,
    tool: Cell<Tool>,
    colour: gtk::ColorDialogButton,
    areas: Vec<gtk::DrawingArea>,
    status: gtk::Label,
    undo: gtk::Button,
    /// The pixel a stroke last painted, and the colour it paints.
    last: Cell<Option<((i32, i32), u32)>>,
    done: Cell<bool>,
    on_ok: Box<dyn Fn(Option<Vec<u8>>)>,
}

fn rgba(argb: u32) -> gdk::RGBA {
    let c = |shift: u32| ((argb >> shift) & 0xFF) as f32 / 255.0;
    gdk::RGBA::new(c(16), c(8), c(0), c(24))
}

fn argb(rgba: &gdk::RGBA) -> u32 {
    if rgba.alpha() < 0.5 {
        return TRANSPARENT;
    }
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    0xFF00_0000 | c(rgba.red()) << 16 | c(rgba.green()) << 8 | c(rgba.blue())
}

/// A light and dark checkerboard, as image editors show transparency.
fn checkers(cr: &gtk::cairo::Context, size: f64, square: f64) {
    let n = (size / square).ceil() as i32;
    for y in 0..n {
        for x in 0..n {
            let shade = if (x + y) % 2 == 0 { 0.92 } else { 0.78 };
            cr.set_source_rgb(shade, shade, shade);
            cr.rectangle(f64::from(x) * square, f64::from(y) * square, square, square);
            let _ = cr.fill();
        }
    }
}

/// Draws `pixels` with each icon pixel `cell` screen pixels wide.
fn draw_pixels(cr: &gtk::cairo::Context, pixels: &[u32], cell: f64) {
    for (i, &p) in pixels.iter().enumerate() {
        if p == TRANSPARENT {
            continue;
        }
        let (x, y) = ((i % ICON_SIZE) as f64, (i / ICON_SIZE) as f64);
        let c = rgba(p);
        cr.set_source_rgb(c.red().into(), c.green().into(), c.blue().into());
        cr.rectangle(x * cell, y * cell, cell, cell);
        let _ = cr.fill();
    }
}

impl Editor {
    fn changed(&self) -> bool {
        self.canvas.borrow().pixels() != self.original.as_slice()
    }

    fn redraw(&self) {
        for a in &self.areas {
            a.queue_draw();
        }
        self.undo.set_sensitive(self.canvas.borrow().can_undo());
    }

    fn colour(&self) -> u32 {
        argb(&self.colour.rgba())
    }

    fn set_colour(&self, colour: u32) {
        self.colour.set_rgba(&rgba(colour));
    }

    /// The icon pixel under a point in the big view.
    fn cell(x: f64, y: f64) -> (i32, i32) {
        (
            (x / f64::from(ZOOM)).floor() as i32,
            (y / f64::from(ZOOM)).floor() as i32,
        )
    }

    /// A press in the big view: the left button uses the tool with the
    /// chosen colour, the right one with transparency (an eraser).
    fn press(&self, at: (i32, i32), erase: bool) {
        let colour = if erase { TRANSPARENT } else { self.colour() };
        match self.tool.get() {
            Tool::Pencil => {
                let mut canvas = self.canvas.borrow_mut();
                canvas.begin_stroke();
                canvas.line(at, at, colour);
                self.last.set(Some((at, colour)));
            }
            Tool::Fill => {
                self.canvas.borrow_mut().fill(at.0, at.1, colour);
            }
            Tool::Pick => {
                if let Some(p) = self.canvas.borrow().pick(at.0, at.1) {
                    self.set_colour(p);
                }
            }
        }
        self.redraw();
    }

    fn drag_to(&self, at: (i32, i32)) {
        if let Some((from, colour)) = self.last.get()
            && from != at
        {
            self.canvas.borrow_mut().line(from, at, colour);
            self.last.set(Some((at, colour)));
            self.redraw();
        }
        self.show_position(at);
    }

    fn release(&self) {
        if self.last.take().is_some() {
            self.canvas.borrow_mut().end_stroke();
            self.redraw();
        }
    }

    fn show_position(&self, (x, y): (i32, i32)) {
        let canvas = self.canvas.borrow();
        match canvas.pick(x, y) {
            Some(p) if p == TRANSPARENT => self.status.set_text(&format!("{x}, {y}: transparent")),
            Some(p) => self
                .status
                .set_text(&format!("{x}, {y}: #{:06X}", p & 0xFF_FFFF)),
            None => self.status.set_text(""),
        }
    }

    fn finish(&self) {
        let canvas = self.canvas.borrow();
        let icon = (!canvas.is_empty()).then(|| canvas.to_ico());
        drop(canvas);
        self.done.set(true);
        (self.on_ok)(icon);
        self.window.close();
    }

    fn cancel(self: &Rc<Self>) {
        if !self.changed() {
            self.done.set(true);
            self.window.close();
            return;
        }
        let dialog = gtk::AlertDialog::builder()
            .message("Keep the changes to this icon?")
            .buttons(["Keep Editing", "Keep Changes", "Discard Changes"])
            .cancel_button(0)
            .default_button(1)
            .modal(true)
            .build();
        let me = self.clone();
        dialog.choose(
            Some(&self.window),
            None::<&gio::Cancellable>,
            move |answer| match answer {
                Ok(1) => me.finish(),
                Ok(2) => {
                    me.done.set(true);
                    me.window.close();
                }
                _ => {}
            },
        );
    }
}

/// Opens the pixel editor on `icon` (`.ico` bytes; `None` starts empty).
/// OK hands the edited icon to `on_ok`, or `None` if it was left empty.
pub fn create_pixel_editor(
    parent: &impl IsA<gtk::Window>,
    title: &str,
    icon: Option<&[u8]>,
    on_ok: impl Fn(Option<Vec<u8>>) + 'static,
) -> gtk::Window {
    let window = gtk::Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .resizable(false)
        .build();
    let root = gtk::Box::new(gtk::Orientation::Horizontal, 18);
    for m in [14, 18] {
        root.set_margin_top(m);
        root.set_margin_bottom(m);
    }
    root.set_margin_start(18);
    root.set_margin_end(18);

    // ---- The big view ----
    let left = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let big = gtk::DrawingArea::builder()
        .content_width(SIDE + 1)
        .content_height(SIDE + 1)
        .build();
    big.set_tooltip_text(Some(
        "Left button: use the tool with the chosen colour. Right button: erase.",
    ));
    left.append(&big);
    let status = gtk::Label::new(None);
    status.set_halign(gtk::Align::Start);
    status.add_css_class("dim-label");
    status.add_css_class("monospace");
    left.append(&status);
    root.append(&left);

    // ---- Tools, colours, preview ----
    let side = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let heading = |text: &str| {
        let l = gtk::Label::new(None);
        l.set_markup(&format!("<b>{text}</b>"));
        l.set_halign(gtk::Align::Start);
        l
    };
    side.append(&heading("Tool"));
    let tools_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let pencil = gtk::ToggleButton::with_label("Pencil");
    let fill = gtk::ToggleButton::with_label("Fill");
    let pick = gtk::ToggleButton::with_label("Pick");
    fill.set_group(Some(&pencil));
    pick.set_group(Some(&pencil));
    pencil.set_active(true);
    pencil.set_tooltip_text(Some("Paint pixels (P)"));
    fill.set_tooltip_text(Some("Fill an area of one colour (F)"));
    pick.set_tooltip_text(Some("Take a colour from the icon (K)"));
    for b in [&pencil, &fill, &pick] {
        tools_box.append(b);
    }
    side.append(&tools_box);

    side.append(&heading("Colour"));
    let colour = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::new()));
    colour.set_rgba(&rgba(PALETTE[0]));
    colour.set_halign(gtk::Align::Start);
    side.append(&colour);
    let palette = gtk::Grid::builder()
        .row_spacing(4)
        .column_spacing(4)
        .build();
    // The 16 colours, then transparency.
    let swatches: Vec<u32> = PALETTE.iter().copied().chain([TRANSPARENT]).collect();
    for (i, &p) in swatches.iter().enumerate() {
        let swatch = gtk::DrawingArea::builder()
            .content_width(20)
            .content_height(20)
            .build();
        swatch.set_draw_func(move |_, cr, w, h| {
            if p == TRANSPARENT {
                checkers(cr, f64::from(w.max(h)), 5.0);
            } else {
                let c = rgba(p);
                cr.set_source_rgb(c.red().into(), c.green().into(), c.blue().into());
                let _ = cr.paint();
            }
            cr.set_source_rgb(0.3, 0.3, 0.3);
            cr.rectangle(0.5, 0.5, f64::from(w) - 1.0, f64::from(h) - 1.0);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        });
        swatch.set_tooltip_text(Some(&if p == TRANSPARENT {
            "Transparent".to_string()
        } else {
            format!("#{:06X}", p & 0xFF_FFFF)
        }));
        let click = gtk::GestureClick::new();
        let button = colour.clone();
        click.connect_pressed(move |_, _, _, _| button.set_rgba(&rgba(p)));
        swatch.add_controller(click);
        palette.attach(&swatch, (i % 6) as i32, (i / 6) as i32, 1, 1);
    }
    side.append(&palette);

    side.append(&heading("Preview"));
    let previews = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let small = gtk::DrawingArea::builder()
        .content_width(ICON_SIZE as i32)
        .content_height(ICON_SIZE as i32)
        .valign(gtk::Align::Center)
        .build();
    let double = gtk::DrawingArea::builder()
        .content_width(2 * ICON_SIZE as i32)
        .content_height(2 * ICON_SIZE as i32)
        .build();
    previews.append(&small);
    previews.append(&double);
    side.append(&previews);

    let edits = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let undo = gtk::Button::with_label("Undo");
    undo.set_tooltip_text(Some("Undo the last change (⌘Z)"));
    let flip_h = gtk::Button::with_label("Flip ↔");
    flip_h.set_tooltip_text(Some("Mirror the icon left to right"));
    let flip_v = gtk::Button::with_label("Flip ↕");
    flip_v.set_tooltip_text(Some("Mirror the icon top to bottom"));
    let clear = gtk::Button::with_label("Clear");
    clear.set_tooltip_text(Some("Make every pixel transparent"));
    for b in [&undo, &flip_h, &flip_v, &clear] {
        edits.append(b);
    }
    edits.set_margin_top(8);
    side.append(&edits);

    let spacer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    spacer.set_vexpand(true);
    side.append(&spacer);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label("Cancel");
    let ok = gtk::Button::with_label("OK");
    ok.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&ok);
    side.append(&buttons);
    root.append(&side);
    window.set_child(Some(&root));

    let canvas = Canvas::from_ico(icon);
    let original = canvas.pixels().to_vec();
    let editor = Rc::new(Editor {
        window: window.clone(),
        canvas: RefCell::new(canvas),
        original,
        tool: Cell::new(Tool::Pencil),
        colour,
        areas: vec![big.clone(), small.clone(), double.clone()],
        status,
        undo: undo.clone(),
        last: Cell::new(None),
        done: Cell::new(false),
        on_ok: Box::new(on_ok),
    });
    editor.redraw();

    // Drawing.
    {
        let me = Rc::downgrade(&editor);
        big.set_draw_func(move |_, cr, _, _| {
            let Some(me) = me.upgrade() else { return };
            let zoom = f64::from(ZOOM);
            checkers(cr, f64::from(SIDE), zoom / 2.0);
            draw_pixels(cr, me.canvas.borrow().pixels(), zoom);
            // A faint grid, and a frame.
            cr.set_line_width(1.0);
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.12);
            for i in 1..ICON_SIZE as i32 {
                let at = f64::from(i * ZOOM) + 0.5;
                cr.move_to(at, 0.0);
                cr.line_to(at, f64::from(SIDE));
                cr.move_to(0.0, at);
                cr.line_to(f64::from(SIDE), at);
            }
            let _ = cr.stroke();
            cr.set_source_rgb(0.3, 0.3, 0.3);
            cr.rectangle(0.5, 0.5, f64::from(SIDE), f64::from(SIDE));
            let _ = cr.stroke();
        });
    }
    for (area, cell) in [(&small, 1.0), (&double, 2.0)] {
        let me = Rc::downgrade(&editor);
        area.set_draw_func(move |_, cr, w, h| {
            let Some(me) = me.upgrade() else { return };
            // As it looks in the arena, on white.
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.rectangle(0.0, 0.0, f64::from(w), f64::from(h));
            let _ = cr.fill();
            draw_pixels(cr, me.canvas.borrow().pixels(), cell);
        });
    }

    // Painting with the mouse.
    let drag = gtk::GestureDrag::new();
    drag.set_button(0);
    {
        let me = editor.clone();
        drag.connect_drag_begin(move |g, x, y| {
            let erase = g.current_button() == gdk::BUTTON_SECONDARY;
            me.press(Editor::cell(x, y), erase);
        });
    }
    {
        let me = editor.clone();
        drag.connect_drag_update(move |g, dx, dy| {
            if let Some((x, y)) = g.start_point() {
                me.drag_to(Editor::cell(x + dx, y + dy));
            }
        });
    }
    {
        let me = editor.clone();
        drag.connect_drag_end(move |_, _, _| me.release());
    }
    big.add_controller(drag);
    let motion = gtk::EventControllerMotion::new();
    {
        let me = editor.clone();
        motion.connect_motion(move |_, x, y| me.show_position(Editor::cell(x, y)));
    }
    {
        let me = editor.clone();
        motion.connect_leave(move |_| me.status.set_text(""));
    }
    big.add_controller(motion);

    // Tools and buttons.
    for (button, tool) in [
        (&pencil, Tool::Pencil),
        (&fill, Tool::Fill),
        (&pick, Tool::Pick),
    ] {
        let me = editor.clone();
        button.connect_toggled(move |b| {
            if b.is_active() {
                me.tool.set(tool);
            }
        });
    }
    let on = |button: &gtk::Button, f: fn(&Rc<Editor>)| {
        let me = editor.clone();
        button.connect_clicked(move |_| f(&me));
    };
    on(&undo, |me| {
        me.canvas.borrow_mut().undo();
        me.redraw();
    });
    on(&flip_h, |me| {
        me.canvas.borrow_mut().flip_horizontal();
        me.redraw();
    });
    on(&flip_v, |me| {
        me.canvas.borrow_mut().flip_vertical();
        me.redraw();
    });
    on(&clear, |me| {
        me.canvas.borrow_mut().clear();
        me.redraw();
    });
    on(&ok, |me| me.finish());
    on(&cancel, Editor::cancel);
    window.set_default_widget(Some(&ok));

    // Keys: Undo, the tools, and Escape to cancel.
    let keys = gtk::EventControllerKey::new();
    {
        let me = editor.clone();
        let (pencil, fill, pick) = (pencil.clone(), fill.clone(), pick.clone());
        keys.connect_key_pressed(move |_, key, _, state| {
            let command = state.contains(gdk::ModifierType::META_MASK)
                || state.contains(gdk::ModifierType::CONTROL_MASK);
            match key {
                gdk::Key::z | gdk::Key::Z if command => {
                    me.canvas.borrow_mut().undo();
                    me.redraw();
                }
                gdk::Key::p if !command => pencil.set_active(true),
                gdk::Key::f if !command => fill.set_active(true),
                gdk::Key::k if !command => pick.set_active(true),
                gdk::Key::Escape => me.cancel(),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
    }
    window.add_controller(keys);
    {
        let me = editor.clone();
        window.connect_close_request(move |_| {
            if me.done.get() {
                return glib::Propagation::Proceed;
            }
            me.cancel();
            glib::Propagation::Stop
        });
    }
    window
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_convert_both_ways() {
        for p in PALETTE {
            assert_eq!(argb(&rgba(p)), p);
        }
        assert_eq!(argb(&rgba(0xFF123456)), 0xFF123456);
        // Mostly see-through is transparent.
        assert_eq!(argb(&gdk::RGBA::new(1.0, 0.0, 0.0, 0.2)), TRANSPARENT);
    }

    #[test]
    fn view_points_map_to_icon_pixels() {
        assert_eq!(Editor::cell(0.0, 0.0), (0, 0));
        assert_eq!(Editor::cell(f64::from(ZOOM) - 0.1, f64::from(ZOOM)), (0, 1));
        assert_eq!(Editor::cell(f64::from(SIDE) - 1.0, 5.0), (31, 0));
        assert_eq!(Editor::cell(-3.0, 0.0), (-1, 0));
    }
}
