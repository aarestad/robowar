//! The debugger (RoboWar 5's `Debugger.frm` and `PrintDebuggingInfo`):
//! one robot's code, stack, registers and interrupts while the battle
//! stops before each of its instructions.
//!
//! The window only shows the state and reports the buttons; the main
//! window runs the battle (see `Arena::advance`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib};
use gtk4 as gtk;

use crate::arena::compiler;
use crate::arena::engine::{Arena, Pause};
use crate::arena::interrupts::Interrupt;
use crate::arena::robot::Robot;
use crate::arena::vm::opcode_name;
use crate::text_search::char_offset;

/// What the user asked the debugger to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Run one instruction, then stop before the next.
    Step,
    /// Run to the robot's first instruction next chronon.
    Chronon,
    /// Run the battle on, without stopping.
    Go,
    /// Stop before the robot's next instruction.
    Pause,
    /// Stop debugging and deactivate the DEBUG instruction (VB's
    /// Terminate); the battle carries on.
    Terminate,
    /// The window was closed: stop debugging; the battle carries on.
    Closed,
}

/// The robot's code as the debugger shows it, and where each instruction
/// is in it.
struct CodeText {
    text: String,
    /// Byte range of each instruction in `text`.
    spans: Vec<(usize, usize)>,
}

impl CodeText {
    /// The robot's RoboTalk, if it compiles to the code it is running;
    /// otherwise a numbered listing of the instructions.
    fn for_robot(robot: &Robot) -> Self {
        let source = robot.source.replace("\r\n", "\n").replace('\r', "\n");
        if let Ok(compiled) = compiler::compile_unchecked(&source)
            && compiled.code == robot.code
        {
            return Self {
                spans: compiled.spans.iter().map(|s| (s.start, s.end)).collect(),
                text: source,
            };
        }
        let mut text = String::new();
        let mut spans = Vec::with_capacity(robot.code.len());
        for (n, &op) in robot.code.iter().enumerate() {
            let start = text.len();
            text.push_str(&format!("{n:>5}  {}", opcode_name(op)));
            spans.push((start, text.len()));
            text.push('\n');
        }
        Self { text, spans }
    }
}

/// Why the robot is stopped, in words.
pub fn pause_text(arena: &Arena, robot: usize, pause: Option<Pause>) -> String {
    let r = &arena.robots[robot];
    match pause {
        Some(Pause::Instruction) => format!(
            "Stopped before instruction {}: {}",
            r.vm.ip,
            opcode_name(r.vm.code.get(r.vm.ip).copied().unwrap_or(20110))
        ),
        Some(Pause::Frozen) if r.stunned > 0 => {
            format!("Stunned: can't act for {} more chronons", r.stunned)
        }
        Some(Pause::Frozen) => "Out of energy: can't act this chronon".into(),
        Some(Pause::Crashed) => match r.bug() {
            Some(bug) => format!("Crashed: {}", bug.error),
            None => "Crashed".into(),
        },
        None if !r.alive => match &r.death {
            Some(d) => d.to_string(),
            None => "Dead".into(),
        },
        None if !arena.running && arena.chronon == 0 => {
            "Press Step or Chronon to start a battle, stopped at this robot".into()
        }
        None if !arena.running => "The battle is over".into(),
        None if arena.debug.is_some_and(|d| d.from_chronon == i32::MAX) => "Running".into(),
        None => "Press Step or Chronon to run the battle to this robot".into(),
    }
}

/// The robot's stack, registers and sensor readings (VB's debugging
/// info), one per line.
pub fn state_text(arena: &Arena, robot: usize) -> String {
    let r = &arena.robots[robot];
    let regs = &r.registers;
    let mut out = format!("{}\nChronon {}\n", r.name, arena.chronon);
    if let Some(used) = arena.turn_used() {
        out.push_str(&format!(
            "Processor position {} of {}\n",
            used + 1,
            r.processor_speed
        ));
    }
    out.push_str(&format!(
        "\nStack ({} of 100), top first:\n",
        r.vm.stack.len()
    ));
    if r.vm.stack.is_empty() {
        out.push_str("  (empty)\n");
    }
    for (depth, value) in r.vm.stack.iter().rev().enumerate() {
        let name = i16::try_from(*value).map_or(value.to_string(), |v| {
            let name = opcode_name(v);
            if name == v.to_string() {
                name
            } else {
                format!("{v}  {name}")
            }
        });
        out.push_str(&format!("  {:>3}: {name}\n", r.vm.stack.len() - depth));
    }
    let readings = arena.readings(robot);
    let ranging = readings
        .ranging
        .map_or("nothing".to_string(), |i| arena.robots[i].name.clone());
    out.push_str(&format!(
        "\nEnergy {}\nDamage {}\nShield {}\nAim {}\nLook {}\nScan {}\nRange {}  ({ranging})\nRadar {}\nx {}  y {}\nSpeedx {}  Speedy {}\n",
        regs.energy,
        regs.damage,
        regs.shield,
        regs.aim,
        regs.look,
        regs.scan,
        readings.range,
        readings.radar,
        regs.x,
        regs.y,
        regs.speed_x,
        regs.speed_y,
    ));
    out
}

/// The robot's interrupt state (VB's `PrintInts`): whether interrupts are
/// on, each installed handler with its parameter, and the queue.
pub fn interrupts_text(arena: &Arena, robot: usize) -> String {
    let ints = &arena.robots[robot].vm.interrupts;
    let mut out = format!("Interrupts {}\n", if ints.enabled { "on" } else { "off" });
    let all = [
        (Interrupt::Top, "Top"),
        (Interrupt::Bottom, "Bot"),
        (Interrupt::Left, "Left"),
        (Interrupt::Right, "Right"),
        (Interrupt::Range, "Range"),
        (Interrupt::Radar, "Radar"),
        (Interrupt::Chronon, "Chronon"),
        (Interrupt::Shield, "Shield"),
        (Interrupt::Damage, "Damage"),
        (Interrupt::Wall, "Wall"),
        (Interrupt::Collision, "Collision"),
        (Interrupt::Robots, "Robots"),
        (Interrupt::Teammates, "Teammates"),
        (Interrupt::Signal, "Signal"),
    ];
    let mut any = false;
    for (kind, name) in all {
        if let Some(handler) = ints.handler(kind) {
            any = true;
            if kind.has_param() {
                out.push_str(&format!("{name}: {} → {handler}\n", ints.param(kind)));
            } else {
                out.push_str(&format!("{name}: → {handler}\n"));
            }
        }
    }
    if !any {
        out.push_str("No handlers set\n");
    }
    if ints.queue.is_empty() {
        out.push_str("Queue empty");
    } else {
        out.push_str("Queue, next first:");
        for q in ints.queue.iter().rev() {
            let name = all
                .iter()
                .find(|(k, _)| *k == q.kind)
                .map_or("?", |(_, n)| n);
            out.push_str(&format!("\n  {name} → {}", q.handler));
        }
    }
    out
}

/// The debugger window.
pub struct DebuggerWindow {
    pub window: gtk::Window,
    title: gtk::Label,
    reason: gtk::Label,
    code_view: gtk::TextView,
    state: gtk::Label,
    interrupts: gtk::Label,
    current: gtk::TextTag,
    code: RefCell<Option<(usize, CodeText)>>,
    step: gtk::Button,
    chronon: gtk::Button,
    go: gtk::Button,
    pause: gtk::Button,
    /// Set when the main window closes it, so closing doesn't report
    /// `Command::Closed`.
    quiet: Cell<bool>,
}

impl DebuggerWindow {
    /// Opens the debugger beside `parent`. `on_command` gets the buttons,
    /// called from the main loop (never from inside a button's handler),
    /// so it can change the battle freely.
    pub fn new(parent: &impl IsA<gtk::Window>, on_command: impl Fn(Command) + 'static) -> Rc<Self> {
        let window = gtk::Window::builder()
            .title("Debugger")
            .transient_for(parent)
            .default_width(760)
            .default_height(620)
            .build();
        let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
        for m in [10, 12] {
            root.set_margin_top(m);
            root.set_margin_bottom(m);
        }
        root.set_margin_start(12);
        root.set_margin_end(12);

        let title = gtk::Label::new(None);
        title.set_halign(gtk::Align::Start);
        title.add_css_class("title-3");
        root.append(&title);
        let reason = gtk::Label::new(None);
        reason.set_halign(gtk::Align::Start);
        reason.set_wrap(true);
        reason.set_selectable(true);
        root.append(&reason);

        let code_view = gtk::TextView::builder()
            .editable(false)
            .monospace(true)
            .cursor_visible(false)
            .wrap_mode(gtk::WrapMode::WordChar)
            .build();
        let current = code_view
            .buffer()
            .create_tag(
                Some("current"),
                &[("background", &"#ffe680"), ("weight", &700i32)],
            )
            .expect("new tag");
        let code_scroll = gtk::ScrolledWindow::builder()
            .child(&code_view)
            .hexpand(true)
            .vexpand(true)
            .has_frame(true)
            .build();

        let mono = |text: &str| {
            let l = gtk::Label::new(Some(text));
            l.set_halign(gtk::Align::Start);
            l.set_valign(gtk::Align::Start);
            l.set_xalign(0.0);
            l.set_selectable(true);
            l.add_css_class("monospace");
            l
        };
        let state = mono("");
        let interrupts = mono("");
        let side = gtk::Box::new(gtk::Orientation::Vertical, 12);
        side.append(&state);
        side.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        side.append(&interrupts);
        let side_scroll = gtk::ScrolledWindow::builder()
            .child(&side)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .width_request(250)
            .build();

        let panes = gtk::Paned::new(gtk::Orientation::Horizontal);
        panes.set_start_child(Some(&code_scroll));
        panes.set_end_child(Some(&side_scroll));
        panes.set_resize_end_child(false);
        panes.set_shrink_end_child(false);
        panes.set_vexpand(true);
        root.append(&panes);

        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let button = |label: &str, tip: &str| {
            let b = gtk::Button::with_label(label);
            b.set_tooltip_text(Some(tip));
            buttons.append(&b);
            b
        };
        let step = button("Step", "Run one instruction (S)");
        let chronon = button("Chronon", "Run to this robot's turn next chronon (C)");
        let go = button("Go", "Run the battle on, without stopping (G)");
        let pause = button("Pause", "Stop before this robot's next instruction (P)");
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        buttons.append(&spacer);
        let stop = button(
            "Stop Debugging",
            "Close the debugger; the battle carries on (Escape)",
        );
        let terminate = button(
            "Terminate",
            "Stop debugging and deactivate the DEBUG instruction; the battle carries on",
        );
        root.append(&buttons);
        window.set_child(Some(&root));
        // Step is the default button, as in VB.
        window.set_default_widget(Some(&step));
        step.grab_focus();

        let debugger = Rc::new(Self {
            window: window.clone(),
            title,
            reason,
            code_view,
            state,
            interrupts,
            current,
            code: RefCell::default(),
            step: step.clone(),
            chronon: chronon.clone(),
            go: go.clone(),
            pause: pause.clone(),
            quiet: Cell::new(false),
        });

        // Commands go out from an idle callback, after the signal handler
        // has returned.
        let on_command: Rc<dyn Fn(Command)> = Rc::new(on_command);
        let send = {
            let on_command = on_command.clone();
            move |c: Command| {
                let on_command = on_command.clone();
                glib::idle_add_local_once(move || on_command(c));
            }
        };
        for (b, c) in [
            (&step, Command::Step),
            (&chronon, Command::Chronon),
            (&go, Command::Go),
            (&pause, Command::Pause),
            (&terminate, Command::Terminate),
        ] {
            let send = send.clone();
            b.connect_clicked(move |_| send(c));
        }
        {
            let window = window.clone();
            stop.connect_clicked(move |_| window.close());
        }
        {
            let (send, d) = (send.clone(), Rc::downgrade(&debugger));
            window.connect_close_request(move |_| {
                if d.upgrade().is_some_and(|d| !d.quiet.get()) {
                    send(Command::Closed);
                }
                glib::Propagation::Proceed
            });
        }
        let keys = gtk::EventControllerKey::new();
        {
            let (send, window) = (send.clone(), window.clone());
            keys.connect_key_pressed(move |_, key, _, mods| {
                if !mods.is_empty() {
                    return glib::Propagation::Proceed;
                }
                let command = match key.to_lower() {
                    gdk::Key::s => Command::Step,
                    gdk::Key::c => Command::Chronon,
                    gdk::Key::g => Command::Go,
                    gdk::Key::p => Command::Pause,
                    gdk::Key::Escape => {
                        window.close();
                        return glib::Propagation::Stop;
                    }
                    _ => return glib::Propagation::Proceed,
                };
                send(command);
                glib::Propagation::Stop
            });
        }
        window.add_controller(keys);
        debugger
    }

    /// Shows robot `robot` (the roster's `source`) as `arena` has it now.
    /// `pause` says why the battle stopped, if it did; `playing` whether
    /// it is running on.
    pub fn show(
        &self,
        arena: &Arena,
        robot: usize,
        source: &Robot,
        pause: Option<Pause>,
        playing: bool,
    ) {
        let Some(r) = arena.robots.get(robot) else {
            return;
        };
        self.window
            .set_title(Some(&format!("Debugger — {}", r.name)));
        self.title.set_text(&format!("Debugging {}", r.name));
        self.reason.set_text(&pause_text(arena, robot, pause));
        self.state.set_text(&state_text(arena, robot));
        self.interrupts.set_text(&interrupts_text(arena, robot));

        let buffer = self.code_view.buffer();
        {
            let mut code = self.code.borrow_mut();
            if code.as_ref().is_none_or(|(i, _)| *i != robot) {
                let text = CodeText::for_robot(source);
                buffer.set_text(&text.text);
                *code = Some((robot, text));
            }
        }
        let (start, end) = buffer.bounds();
        buffer.remove_tag(&self.current, &start, &end);
        let code = self.code.borrow();
        let Some((_, text)) = code.as_ref() else {
            return;
        };
        // The instruction it stopped at, or the one that crashed.
        let at = match pause {
            Some(Pause::Crashed) => r.bug().map(|b| b.error.ip),
            Some(Pause::Instruction) => Some(r.vm.ip),
            _ => None,
        };
        if let Some(&(s, e)) = at.and_then(|ip| text.spans.get(ip)) {
            let iter = |byte: usize| buffer.iter_at_offset(char_offset(&text.text, byte) as i32);
            let (mut a, b) = (iter(s), iter(e));
            buffer.apply_tag(&self.current, &a, &b);
            // An empty span (the final END) marks the character before it.
            if s == e && a.backward_char() {
                buffer.apply_tag(&self.current, &a, &b);
            }
            let mark = buffer.create_mark(None, &iter(s), true);
            self.code_view.scroll_to_mark(&mark, 0.1, true, 0.0, 0.3);
            buffer.delete_mark(&mark);
        }

        let can_run = arena.running && r.alive;
        self.step
            .set_sensitive(!playing && (can_run || !arena.running));
        self.chronon
            .set_sensitive(!playing && (can_run || !arena.running));
        self.go.set_sensitive(!playing && arena.running);
        self.pause.set_sensitive(playing && r.alive);
    }

    /// Closes the window without reporting `Command::Closed`.
    pub fn close_quietly(&self) {
        self.quiet.set(true);
        self.window.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::engine::{Advance, Debugging};
    use crate::arena::vm::Instruction;

    fn robot(source: &str) -> Robot {
        let mut robot = Robot {
            source: source.into(),
            code: compiler::compile(source).unwrap().code,
            ..Robot::default()
        };
        robot.hardware.processor = 5;
        robot
    }

    #[test]
    fn code_is_the_source_when_it_matches_else_a_listing() {
        let r = robot("main: 1 2 + drop main jump");
        let code = CodeText::for_robot(&r);
        assert_eq!(code.text, r.source);
        assert_eq!(&code.text[code.spans[2].0..code.spans[2].1], "+");
        let mut changed = r.clone();
        changed.code[0] = 7;
        let listing = CodeText::for_robot(&changed);
        assert!(listing.text.starts_with("    0  7\n    1  2\n"));
        assert_eq!(
            &listing.text[listing.spans[2].0..listing.spans[2].1],
            format!("    2  {}", Instruction::Plus.name())
        );
    }

    #[test]
    fn the_text_describes_the_stopped_robot() {
        let mut arena = Arena::new();
        arena.add_robot(&robot("10 20 30 intoff 5 range' setparam main: main jump"));
        arena.add_robot(&robot("main: main jump"));
        arena.start_with_seed(3);
        arena.debug = Some(Debugging {
            robot: 0,
            from_chronon: 0,
        });
        // Stop before instructions 0 to 3: 10 20 30 are pushed.
        for _ in 0..4 {
            assert!(matches!(
                arena.advance(),
                Advance::Paused(Pause::Instruction)
            ));
        }
        let text = pause_text(&arena, 0, Some(Pause::Instruction));
        assert_eq!(text, "Stopped before instruction 3: INTOFF");
        let state = state_text(&arena, 0);
        assert!(state.contains("Processor position 4 of 5"), "{state}");
        assert!(
            state.contains("Stack (3 of 100), top first:\n    3: 30\n    2: 20\n    1: 10\n"),
            "{state}"
        );
        let ints = interrupts_text(&arena, 0);
        assert!(
            ints.starts_with("Interrupts off\nNo handlers set\nQueue empty"),
            "{ints}"
        );
    }
}
