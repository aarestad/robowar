use std::collections::HashMap;

/// A RoboTalk register (operand). In compiled code a register appears as its
/// "quoted" opcode (e.g. `AIM'` = 20330); `STORE`, `RECALL`, `SETINT`,
/// `SETPARAM` and `PROBE` take it from the stack.
///
/// Opcode numbers follow RoboWar 5 (`original source/MainWindow.frm`, the
/// `insA`..`insMEGANUKE` constants).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Register {
    /// User variable A-Z, by letter index (0 = A). X and Y are not
    /// variables: see [`Register::X`] and [`Register::Y`].
    Var(u8),
    X,
    Y,
    Fire,
    Energy,
    Shield,
    Range,
    Aim,
    SpeedX,
    SpeedY,
    Damage,
    Random,
    Missile,
    Nuke,
    Collision,
    Channel,
    Signal,
    MoveX,
    MoveY,
    Radar,
    Look,
    Scan,
    Chronon,
    Hellbore,
    Drone,
    Mine,
    Laser,
    Robots,
    Friend,
    Bullet,
    Doppler,
    Stunner,
    Top,
    Bot,
    Left,
    Right,
    Wall,
    Teammates,
    Probe,
    History,
    Id,
    Kills,
    Nearest,
    MegaNuke,
}

/// Named registers from `FIRE'` (20326) upward, with their opcodes.
/// 20342 and 20351 are unused in RoboWar 5.
const NAMED_REGISTERS: [(i16, Register); 41] = [
    (20326, Register::Fire),
    (20327, Register::Energy),
    (20328, Register::Shield),
    (20329, Register::Range),
    (20330, Register::Aim),
    (20331, Register::SpeedX),
    (20332, Register::SpeedY),
    (20333, Register::Damage),
    (20334, Register::Random),
    (20335, Register::Missile),
    (20336, Register::Nuke),
    (20337, Register::Collision),
    (20338, Register::Channel),
    (20339, Register::Signal),
    (20340, Register::MoveX),
    (20341, Register::MoveY),
    (20343, Register::Radar),
    (20344, Register::Look),
    (20345, Register::Scan),
    (20346, Register::Chronon),
    (20347, Register::Hellbore),
    (20348, Register::Drone),
    (20349, Register::Mine),
    (20350, Register::Laser),
    (20352, Register::Robots),
    (20353, Register::Friend),
    (20354, Register::Bullet),
    (20355, Register::Doppler),
    (20356, Register::Stunner),
    (20357, Register::Top),
    (20358, Register::Bot),
    (20359, Register::Left),
    (20360, Register::Right),
    (20361, Register::Wall),
    (20362, Register::Teammates),
    (20363, Register::Probe),
    (20364, Register::History),
    (20365, Register::Id),
    (20366, Register::Kills),
    (20367, Register::Nearest),
    (20368, Register::MegaNuke),
];

const REG_A: i16 = 20300;
const REG_X: i16 = 20323;
const REG_Y: i16 = 20324;
const REG_Z: i16 = 20325;

impl Register {
    pub fn from_magic(magic: i16) -> Option<Self> {
        match magic {
            REG_X => Some(Register::X),
            REG_Y => Some(Register::Y),
            REG_A..=REG_Z => Some(Register::Var((magic - REG_A) as u8)),
            _ => NAMED_REGISTERS
                .iter()
                .find(|(m, _)| *m == magic)
                .map(|(_, r)| *r),
        }
    }

    pub fn to_magic(&self) -> i16 {
        match self {
            Register::X => REG_X,
            Register::Y => REG_Y,
            Register::Var(n) => REG_A + *n as i16,
            named => NAMED_REGISTERS
                .iter()
                .find(|(_, r)| r == named)
                .map(|(m, _)| *m)
                .expect("every named register has an opcode"),
        }
    }
}

/// A compiled RoboTalk instruction. Opcode numbers follow RoboWar 5
/// (`original source/MainWindow.frm`, `S()` and the `ins*` constants).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Instruction {
    Plus,
    Minus,
    Times,
    Division,
    More,
    Less,
    Same,
    NotSame,

    Store,
    Drop,
    Swap,
    Roll,
    Jump,
    Call,
    Dup,
    If,
    Ife,
    Recall,
    End,
    Nop,
    And,
    Or,
    Xor,
    Mod,
    Beep,
    Chs,
    Not,
    Arctan,
    Abs,
    Sin,
    Cos,
    Tan,
    Sqrt,
    Icon(u8),
    Print,
    Sync,
    VStore,
    VRecall,
    Distance,
    Ifg,
    Ifeg,
    Debug,
    Sound(u8),
    IntOn,
    IntOff,
    Rti,
    SetInt,
    SetParam,
    DropAll,
    FlushInt,
    Max,
    Min,
    ArcCos,
    ArcSin,

    /// A quoted register operand, e.g. `AIM'`.
    Register(Register),
}

impl Instruction {
    pub fn from_magic(magic: i16) -> Option<Self> {
        let instr = match magic {
            20000 => Instruction::Plus,
            20001 => Instruction::Minus,
            20002 => Instruction::Times,
            20003 => Instruction::Division,
            20004 => Instruction::More,
            20005 => Instruction::Less,
            20006 => Instruction::Same,
            20007 => Instruction::NotSame,

            20100 => Instruction::Store,
            20101 => Instruction::Drop,
            20102 => Instruction::Swap,
            20103 => Instruction::Roll,
            20104 => Instruction::Jump,
            20105 => Instruction::Call,
            20106 => Instruction::Dup,
            20107 => Instruction::If,
            20108 => Instruction::Ife,
            20109 => Instruction::Recall,
            20110 => Instruction::End,
            20111 => Instruction::Nop,
            20112 => Instruction::And,
            20113 => Instruction::Or,
            20114 => Instruction::Xor,
            20115 => Instruction::Mod,
            20116 => Instruction::Beep,
            20117 => Instruction::Chs,
            20118 => Instruction::Not,
            20119 => Instruction::Arctan,
            20120 => Instruction::Abs,
            20121 => Instruction::Sin,
            20122 => Instruction::Cos,
            20123 => Instruction::Tan,
            20124 => Instruction::Sqrt,
            20125..=20134 => Instruction::Icon((magic - 20125) as u8),
            20135 => Instruction::Print,
            20136 => Instruction::Sync,
            20137 => Instruction::VStore,
            20138 => Instruction::VRecall,
            20139 => Instruction::Distance,
            20140 => Instruction::Ifg,
            20141 => Instruction::Ifeg,
            20142 => Instruction::Debug,
            20143..=20152 => Instruction::Sound((magic - 20143) as u8),
            20153 => Instruction::IntOn,
            20154 => Instruction::IntOff,
            20155 => Instruction::Rti,
            20156 => Instruction::SetInt,
            20157 => Instruction::SetParam,
            // 20158 (MRB) is unused in RoboWar 5.
            20159 => Instruction::DropAll,
            20160 => Instruction::FlushInt,
            20161 => Instruction::Max,
            20162 => Instruction::Min,
            20163 => Instruction::ArcCos,
            20164 => Instruction::ArcSin,

            _ => return Register::from_magic(magic).map(Instruction::Register),
        };
        Some(instr)
    }

    pub fn to_magic(&self) -> i16 {
        match self {
            Instruction::Plus => 20000,
            Instruction::Minus => 20001,
            Instruction::Times => 20002,
            Instruction::Division => 20003,
            Instruction::More => 20004,
            Instruction::Less => 20005,
            Instruction::Same => 20006,
            Instruction::NotSame => 20007,
            Instruction::Store => 20100,
            Instruction::Drop => 20101,
            Instruction::Swap => 20102,
            Instruction::Roll => 20103,
            Instruction::Jump => 20104,
            Instruction::Call => 20105,
            Instruction::Dup => 20106,
            Instruction::If => 20107,
            Instruction::Ife => 20108,
            Instruction::Recall => 20109,
            Instruction::End => 20110,
            Instruction::Nop => 20111,
            Instruction::And => 20112,
            Instruction::Or => 20113,
            Instruction::Xor => 20114,
            Instruction::Mod => 20115,
            Instruction::Beep => 20116,
            Instruction::Chs => 20117,
            Instruction::Not => 20118,
            Instruction::Arctan => 20119,
            Instruction::Abs => 20120,
            Instruction::Sin => 20121,
            Instruction::Cos => 20122,
            Instruction::Tan => 20123,
            Instruction::Sqrt => 20124,
            Instruction::Icon(n) => 20125 + *n as i16,
            Instruction::Print => 20135,
            Instruction::Sync => 20136,
            Instruction::VStore => 20137,
            Instruction::VRecall => 20138,
            Instruction::Distance => 20139,
            Instruction::Ifg => 20140,
            Instruction::Ifeg => 20141,
            Instruction::Debug => 20142,
            Instruction::Sound(n) => 20143 + *n as i16,
            Instruction::IntOn => 20153,
            Instruction::IntOff => 20154,
            Instruction::Rti => 20155,
            Instruction::SetInt => 20156,
            Instruction::SetParam => 20157,
            Instruction::DropAll => 20159,
            Instruction::FlushInt => 20160,
            Instruction::Max => 20161,
            Instruction::Min => 20162,
            Instruction::ArcCos => 20163,
            Instruction::ArcSin => 20164,
            Instruction::Register(r) => r.to_magic(),
        }
    }
}

/// Smallest number literal RoboTalk allows.
pub const MIN_NUMBER: i16 = -19999;
/// Largest number literal RoboTalk allows. Opcodes start above this, at 20000.
pub const MAX_NUMBER: i16 = 19999;

#[derive(Debug, Clone, Default)]
pub struct VmAction {
    pub print_text: Option<String>,
    pub play_sound: Option<u8>,
    pub set_icon: Option<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct Vm {
    pub code: Vec<i16>,
    pub stack: Vec<i32>,
    pub variables: HashMap<i32, i32>,
    pub call_stack: Vec<usize>,
    pub ip: usize,
    pub running: bool,
    pub error: Option<String>,
    pub action: VmAction,
    /// Set by a branch that changed `ip`, so the fetch loop does not also
    /// advance past the branch target.
    jumped: bool,
    /// Set by `SYNC`: the robot gives up the rest of this chronon.
    synced: bool,
}

/// Result of running one robot for one chronon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChrononRun {
    /// Instructions executed, including the free ones.
    pub executed: u32,
    /// Instructions charged against the processor-speed budget.
    pub charged: u32,
}

impl Instruction {
    /// Whether the instruction is free, i.e. does not use up one of the
    /// robot's instructions for the chronon. RoboWar 5 refunds the cycle
    /// for ICONx, SNDx, BEEP, PRINT and DEBUG (`MainWindow.frm`,
    /// `ChrononExecutor1 = ChrononExecutor1 - 1`).
    pub fn is_free(&self) -> bool {
        matches!(
            self,
            Instruction::Icon(_)
                | Instruction::Sound(_)
                | Instruction::Beep
                | Instruction::Print
                | Instruction::Debug
        )
    }
}

impl Vm {
    pub fn new() -> Self {
        Self {
            code: Vec::new(),
            stack: Vec::with_capacity(100),
            variables: HashMap::new(),
            call_stack: Vec::new(),
            ip: 0,
            running: true,
            error: None,
            action: VmAction::default(),
            jumped: false,
            synced: false,
        }
    }

    pub fn reset(&mut self) {
        self.stack.clear();
        self.variables.clear();
        self.call_stack.clear();
        self.ip = 0;
        self.running = true;
        self.error = None;
        self.action = VmAction::default();
    }

    pub fn push(&mut self, value: i32) {
        if self.stack.len() < 100 {
            self.stack.push(value);
        } else {
            self.error = Some("Stack overflow".to_string());
        }
    }

    pub fn pop(&mut self) -> Option<i32> {
        self.stack.pop()
    }

    pub fn peek(&self) -> Option<i32> {
        self.stack.last().copied()
    }

    /// Whether the VM can execute another instruction.
    pub fn can_run(&self) -> bool {
        self.running && self.error.is_none() && self.ip < self.code.len()
    }

    /// Fetches and executes the instruction at `ip`, then advances `ip`
    /// unless the instruction branched. Returns the opcode executed.
    fn fetch_execute(&mut self) -> i16 {
        let magic = self.code[self.ip];
        self.jumped = false;
        self.synced = false;
        self.execute_instruction(magic);
        if self.error.is_none() && !self.jumped {
            self.ip += 1;
        }
        magic
    }

    /// Executes a single instruction, ignoring the chronon budget (for the
    /// debugger). Returns whether the VM can keep running.
    pub fn step_instruction(&mut self) -> bool {
        if !self.can_run() {
            return false;
        }
        self.fetch_execute();
        self.can_run()
    }

    /// Runs the robot for one chronon: up to `budget` instructions (its
    /// processor speed), not counting free ones. Stops early on `SYNC`,
    /// `END` or an error. The VM keeps its state, so the next call resumes
    /// where this one stopped.
    pub fn run_chronon(&mut self, budget: u32) -> ChrononRun {
        let mut run = ChrononRun {
            executed: 0,
            charged: 0,
        };
        while run.charged < budget && self.can_run() {
            let magic = self.fetch_execute();
            run.executed += 1;
            let free = Instruction::from_magic(magic).is_some_and(|i| i.is_free());
            if !free {
                run.charged += 1;
            }
            if self.synced {
                break;
            }
        }
        run
    }

    fn execute_instruction(&mut self, magic: i16) {
        if let Some(instr) = Instruction::from_magic(magic) {
            match instr {
                Instruction::End => {
                    self.running = false;
                }
                Instruction::Nop => {}

                Instruction::Plus => {
                    if let (Some(a), Some(b)) = (self.pop(), self.pop()) {
                        self.push(a.wrapping_add(b));
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Minus => {
                    if let (Some(a), Some(b)) = (self.pop(), self.pop()) {
                        self.push(b.wrapping_sub(a));
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Times => {
                    if let (Some(a), Some(b)) = (self.pop(), self.pop()) {
                        self.push(a.wrapping_mul(b));
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Division => {
                    if let (Some(a), Some(b)) = (self.pop(), self.pop()) {
                        if a != 0 {
                            self.push(b.wrapping_div(a));
                        } else {
                            self.error = Some("Division by zero".to_string());
                        }
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Mod => {
                    if let (Some(a), Some(b)) = (self.pop(), self.pop()) {
                        if a != 0 {
                            self.push(b.wrapping_rem(a));
                        } else {
                            self.error = Some("Mod by zero".to_string());
                        }
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::More => {
                    if let (Some(a), Some(b)) = (self.pop(), self.pop()) {
                        self.push(if b > a { 1 } else { 0 });
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Less => {
                    if let (Some(a), Some(b)) = (self.pop(), self.pop()) {
                        self.push(if b < a { 1 } else { 0 });
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Same => {
                    if let (Some(a), Some(b)) = (self.pop(), self.pop()) {
                        self.push(if b == a { 1 } else { 0 });
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::NotSame => {
                    if let (Some(a), Some(b)) = (self.pop(), self.pop()) {
                        self.push(if b != a { 1 } else { 0 });
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::And => {
                    if let (Some(a), Some(b)) = (self.pop(), self.pop()) {
                        self.push(b & a);
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Or => {
                    if let (Some(a), Some(b)) = (self.pop(), self.pop()) {
                        self.push(b | a);
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Xor => {
                    if let (Some(a), Some(b)) = (self.pop(), self.pop()) {
                        self.push(b ^ a);
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Not => {
                    if let Some(a) = self.pop() {
                        self.push(!a);
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Store => {
                    if let (Some(addr), Some(value)) = (self.pop(), self.pop()) {
                        self.variables.insert(addr, value);
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Drop => {
                    self.pop();
                }
                Instruction::Swap => {
                    if let (Some(a), Some(b)) = (self.pop(), self.pop()) {
                        self.push(a);
                        self.push(b);
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Roll => {
                    if let Some(count) = self.pop() {
                        if count > 0 && count as usize <= self.stack.len() {
                            let len = self.stack.len();
                            let idx = len - count as usize;
                            let value = self.stack.remove(idx);
                            self.push(value);
                        }
                    }
                }
                Instruction::Dup => {
                    if let Some(top) = self.peek() {
                        self.push(top);
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Jump => {
                    if let Some(addr) = self.pop() {
                        if addr >= 0 && (addr as usize) < 5000 {
                            self.ip = addr as usize;
                            self.jumped = true;
                        } else {
                            self.error = Some("Jump destination out of bounds".to_string());
                        }
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Call => {
                    if let Some(addr) = self.pop() {
                        if addr >= 0 && (addr as usize) < 5000 {
                            self.call_stack.push(self.ip);
                            self.ip = addr as usize;
                            self.jumped = true;
                        } else {
                            self.error = Some("Call destination out of bounds".to_string());
                        }
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::If => {
                    if let (Some(addr), Some(cond)) = (self.pop(), self.pop()) {
                        if cond != 0 {
                            if addr >= 0 && (addr as usize) < 5000 {
                                self.ip = addr as usize;
                                self.jumped = true;
                            } else {
                                self.error = Some("Jump destination out of bounds".to_string());
                            }
                        }
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Ife => {
                    if let (Some(addr), Some(cond)) = (self.pop(), self.pop()) {
                        if cond == 0 {
                            if addr >= 0 && (addr as usize) < 5000 {
                                self.ip = addr as usize;
                                self.jumped = true;
                            } else {
                                self.error = Some("Jump destination out of bounds".to_string());
                            }
                        }
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Ifg => {
                    if let (Some(addr), Some(cond)) = (self.pop(), self.pop()) {
                        if cond > 0 {
                            if addr >= 0 && (addr as usize) < 5000 {
                                self.ip = addr as usize;
                                self.jumped = true;
                            } else {
                                self.error = Some("Jump destination out of bounds".to_string());
                            }
                        }
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Ifeg => {
                    if let (Some(addr), Some(cond)) = (self.pop(), self.pop()) {
                        if cond >= 0 {
                            if addr >= 0 && (addr as usize) < 5000 {
                                self.ip = addr as usize;
                                self.jumped = true;
                            } else {
                                self.error = Some("Jump destination out of bounds".to_string());
                            }
                        }
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Recall => {
                    if let Some(addr) = self.pop() {
                        self.push(*self.variables.get(&addr).unwrap_or(&0));
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::VStore => {
                    if let Some(value) = self.pop() {
                        self.variables.insert(0, value);
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::VRecall => {
                    self.push(*self.variables.get(&0).unwrap_or(&0));
                }
                Instruction::Sin => {
                    if let Some(a) = self.pop() {
                        self.push((a as f64).sin() as i32);
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Cos => {
                    if let Some(a) = self.pop() {
                        self.push((a as f64).cos() as i32);
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Tan => {
                    if let Some(a) = self.pop() {
                        self.push((a as f64).tan() as i32);
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Arctan => {
                    if let Some(a) = self.pop() {
                        self.push((a as f64).atan() as i32);
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Abs => {
                    if let Some(a) = self.pop() {
                        self.push(a.abs());
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Sqrt => {
                    if let Some(a) = self.pop() {
                        self.push((a as f64).sqrt() as i32);
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Chs => {
                    if let Some(a) = self.pop() {
                        self.push(-a);
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
                Instruction::Register(r) => {
                    // A quoted register is an operand: push its reference
                    // for STORE / RECALL / SETINT / SETPARAM to consume.
                    self.push(r.to_magic() as i32);
                }
                Instruction::IntOn
                | Instruction::IntOff
                | Instruction::Rti
                | Instruction::SetInt
                | Instruction::SetParam
                | Instruction::DropAll
                | Instruction::FlushInt
                | Instruction::Max
                | Instruction::Min
                | Instruction::ArcCos
                | Instruction::ArcSin => {
                    self.error = Some(format!("{instr:?} is not implemented yet"));
                }
                Instruction::Beep => {
                    self.action.play_sound = Some(0);
                }
                Instruction::Print => {
                    if let Some(text) = self.pop() {
                        self.action.print_text = Some(format!("{}", text));
                    }
                }
                Instruction::Sync => {
                    self.synced = true;
                }
                Instruction::Debug => {}
                Instruction::Icon(n) => {
                    self.action.set_icon = Some(n);
                }
                Instruction::Sound(n) => {
                    self.action.play_sound = Some(n);
                }
                Instruction::Distance => {
                    if let (Some(x1), Some(y1), Some(x2), Some(y2)) =
                        (self.pop(), self.pop(), self.pop(), self.pop())
                    {
                        let dx = x2 as f64 - x1 as f64;
                        let dy = y2 as f64 - y1 as f64;
                        self.push(((dx * dx + dy * dy).sqrt()) as i32);
                    } else {
                        self.error = Some("Stack underflow".to_string());
                    }
                }
            }
        } else if (MIN_NUMBER..=MAX_NUMBER).contains(&magic) {
            self.push(magic as i32);
        } else {
            self.error = Some(format!("Unknown or illegal instruction {magic}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const END: i16 = 20110;

    /// Runs `code` (an `END` is appended) to completion and returns the VM.
    fn run(code: &[i16]) -> Vm {
        let mut vm = Vm::new();
        vm.code = code.to_vec();
        vm.code.push(END);
        for _ in 0..10_000 {
            if !vm.step_instruction() {
                return vm;
            }
        }
        panic!("program did not finish");
    }

    fn vm_with(code: &[i16]) -> Vm {
        let mut vm = Vm::new();
        vm.code = code.to_vec();
        vm
    }

    fn op(i: Instruction) -> i16 {
        i.to_magic()
    }

    #[test]
    fn test_vm_basic_math() {
        let mut vm = Vm::new();
        vm.stack = vec![3, 5];
        vm.execute_instruction(Instruction::Plus.to_magic());
        assert_eq!(vm.stack.last(), Some(&8));
    }

    #[test]
    fn arithmetic_operators() {
        assert_eq!(run(&[4, 5, op(Instruction::Plus)]).stack, vec![9]);
        assert_eq!(run(&[9, 3, op(Instruction::Minus)]).stack, vec![6]);
        assert_eq!(run(&[2, 4, op(Instruction::Times)]).stack, vec![8]);
    }

    #[test]
    fn division_truncates() {
        assert_eq!(run(&[22, 3, op(Instruction::Division)]).stack, vec![7]);
    }

    #[test]
    fn division_by_zero_is_an_error() {
        assert!(run(&[1, 0, op(Instruction::Division)]).error.is_some());
    }

    #[test]
    fn comparison_operators() {
        assert_eq!(run(&[2, 2, op(Instruction::Same)]).stack, vec![1]);
        assert_eq!(run(&[2, 1, op(Instruction::Same)]).stack, vec![0]);
        assert_eq!(run(&[5, 5, op(Instruction::NotSame)]).stack, vec![0]);
        assert_eq!(run(&[5, 4, op(Instruction::NotSame)]).stack, vec![1]);
        assert_eq!(run(&[5, 4, op(Instruction::More)]).stack, vec![1]);
        assert_eq!(run(&[4, 5, op(Instruction::More)]).stack, vec![0]);
        assert_eq!(run(&[7, 3, op(Instruction::Less)]).stack, vec![0]);
        assert_eq!(run(&[3, 7, op(Instruction::Less)]).stack, vec![1]);
    }

    #[test]
    fn swap_and_dup() {
        assert_eq!(run(&[1, 2, op(Instruction::Swap)]).stack, vec![2, 1]);
        assert_eq!(run(&[5, op(Instruction::Dup)]).stack, vec![5, 5]);
    }

    #[test]
    fn abs_and_chs() {
        let mut vm = Vm::new();
        vm.stack = vec![-8];
        vm.execute_instruction(op(Instruction::Abs));
        assert_eq!(vm.stack, vec![8]);
        assert_eq!(run(&[3, op(Instruction::Chs)]).stack, vec![-3]);
    }

    #[test]
    fn nop_does_nothing() {
        assert_eq!(run(&[7, op(Instruction::Nop)]).stack, vec![7]);
    }

    #[test]
    fn end_stops_execution() {
        let vm = run(&[1, END, 2]);
        assert_eq!(vm.stack, vec![1]);
        assert!(!vm.running);
    }

    #[test]
    fn binary_operator_on_short_stack_underflows() {
        assert!(run(&[1, op(Instruction::Plus)]).error.is_some());
        assert!(run(&[op(Instruction::Dup)]).error.is_some());
    }

    #[test]
    fn stack_is_capped_at_100_entries() {
        let mut vm = Vm::new();
        for i in 0..100 {
            vm.push(i);
        }
        assert!(vm.error.is_none());
        vm.push(100);
        assert!(vm.error.is_some());
        assert_eq!(vm.stack.len(), 100);
    }

    /// Every opcode defined in RoboWar 5 (`MainWindow.frm`, `Const ins*`).
    const VB_OPCODES: &[(&str, i16)] = &[
        ("PLUS", 20000),
        ("MINUS", 20001),
        ("TIMES", 20002),
        ("DIVISION", 20003),
        ("MORE", 20004),
        ("LESS", 20005),
        ("SAME", 20006),
        ("NOT_SAME", 20007),
        ("STORE", 20100),
        ("DROP", 20101),
        ("SWAP", 20102),
        ("ROLL", 20103),
        ("JUMP", 20104),
        ("CALL", 20105),
        ("DUP", 20106),
        ("IF", 20107),
        ("IFE", 20108),
        ("RECALL", 20109),
        ("END", 20110),
        ("NOP", 20111),
        ("AND", 20112),
        ("OR", 20113),
        ("XOR", 20114),
        ("MOD", 20115),
        ("BEEP", 20116),
        ("CHS", 20117),
        ("NOT", 20118),
        ("ARCTAN", 20119),
        ("ABS", 20120),
        ("SIN", 20121),
        ("COS", 20122),
        ("TAN", 20123),
        ("SQRT", 20124),
        ("PRINT", 20135),
        ("SYNC", 20136),
        ("VSTORE", 20137),
        ("VRECALL", 20138),
        ("DIST", 20139),
        ("IFG", 20140),
        ("IFEG", 20141),
        ("DEBUG", 20142),
        ("INTON", 20153),
        ("INTOFF", 20154),
        ("RTI", 20155),
        ("SETINT", 20156),
        ("SETPARAM", 20157),
        ("DROPALL", 20159),
        ("FLUSHINT", 20160),
        ("MAX", 20161),
        ("MIN", 20162),
        ("ARCCOS", 20163),
        ("ARCSIN", 20164),
        ("FIRE", 20326),
        ("ENERGY", 20327),
        ("SHIELD", 20328),
        ("RANGE", 20329),
        ("AIM", 20330),
        ("SPEEDX", 20331),
        ("SPEEDY", 20332),
        ("DAMAGE", 20333),
        ("RANDOM", 20334),
        ("MISSILE", 20335),
        ("NUKE", 20336),
        ("COLLISION", 20337),
        ("CHANNEL", 20338),
        ("SIGNAL", 20339),
        ("MOVEX", 20340),
        ("MOVEY", 20341),
        ("RADAR", 20343),
        ("LOOK", 20344),
        ("SCAN", 20345),
        ("CHRONON", 20346),
        ("HELLBORE", 20347),
        ("DRONE", 20348),
        ("MINE", 20349),
        ("LASER", 20350),
        ("ROBOTS", 20352),
        ("FRIEND", 20353),
        ("BULLET", 20354),
        ("DOPPLER", 20355),
        ("STUNNER", 20356),
        ("TOP", 20357),
        ("BOT", 20358),
        ("LEFT", 20359),
        ("RIGHT", 20360),
        ("WALL", 20361),
        ("TEAMMATES", 20362),
        ("PROBE", 20363),
        ("HISTORY", 20364),
        ("ID", 20365),
        ("KILLS", 20366),
        ("NEAREST", 20367),
        ("MEGANUKE", 20368),
    ];

    #[test]
    fn every_vb_opcode_decodes() {
        for (name, magic) in VB_OPCODES {
            assert!(
                Instruction::from_magic(*magic).is_some(),
                "{name} ({magic})"
            );
        }
        for magic in (20125..=20134).chain(20143..=20152).chain(20300..=20325) {
            assert!(Instruction::from_magic(magic).is_some(), "{magic}");
        }
    }

    #[test]
    fn opcodes_match_vb_names() {
        use Instruction as I;
        use Register as R;
        let expected = [
            (20115, I::Mod),
            (20153, I::IntOn),
            (20154, I::IntOff),
            (20155, I::Rti),
            (20156, I::SetInt),
            (20157, I::SetParam),
            (20159, I::DropAll),
            (20160, I::FlushInt),
            (20161, I::Max),
            (20162, I::Min),
            (20163, I::ArcCos),
            (20164, I::ArcSin),
            (20125, I::Icon(0)),
            (20134, I::Icon(9)),
            (20143, I::Sound(0)),
            (20152, I::Sound(9)),
            (20300, I::Register(R::Var(0))),
            (20322, I::Register(R::Var(22))),
            (20323, I::Register(R::X)),
            (20324, I::Register(R::Y)),
            (20325, I::Register(R::Var(25))),
            (20326, I::Register(R::Fire)),
            (20330, I::Register(R::Aim)),
            (20343, I::Register(R::Radar)),
            (20346, I::Register(R::Chronon)),
            (20364, I::Register(R::History)),
            (20367, I::Register(R::Nearest)),
            (20368, I::Register(R::MegaNuke)),
        ];
        for (magic, instr) in expected {
            assert_eq!(Instruction::from_magic(magic), Some(instr), "{magic}");
        }
    }

    #[test]
    fn unused_opcodes_do_not_decode() {
        // MRB, JOCE and SUSIE are reserved; nothing exists past MEGANUKE.
        for magic in [20008, 20099, 20158, 20165, 20299, 20342, 20351, 20369] {
            assert_eq!(Instruction::from_magic(magic), None, "{magic}");
        }
    }

    #[test]
    fn sample_robot_prologue_decodes() {
        // Start of Dialectix.RWR: DEBUG CHRONON' RECALL 4982 40 RADAR' SETPARAM IFG
        let code = [20142, 20346, 20109, 20343, 20157, 20140];
        let decoded: Vec<_> = code.iter().map(|m| Instruction::from_magic(*m)).collect();
        assert_eq!(
            decoded,
            vec![
                Some(Instruction::Debug),
                Some(Instruction::Register(Register::Chronon)),
                Some(Instruction::Recall),
                Some(Instruction::Register(Register::Radar)),
                Some(Instruction::SetParam),
                Some(Instruction::Ifg),
            ]
        );
    }

    #[test]
    fn register_operand_pushes_its_reference() {
        let aim = Register::Aim.to_magic();
        assert_eq!(run(&[aim]).stack, vec![aim as i32]);
    }

    #[test]
    fn user_variables_store_and_recall() {
        // 7 a' STORE  a' RECALL
        let a = Register::Var(0).to_magic();
        let vm = run(&[7, a, op(Instruction::Store), a, op(Instruction::Recall)]);
        assert_eq!(vm.stack, vec![7]);
    }

    #[test]
    fn mod_uses_vb_opcode_and_c_sign_rules() {
        assert_eq!(run(&[10, 3, 20115]).stack, vec![1]);
        let mut vm = Vm::new();
        vm.stack = vec![-69, 360];
        vm.execute_instruction(20115);
        assert_eq!(vm.stack, vec![-69]);
    }

    #[test]
    fn unimplemented_instructions_report_an_error() {
        let vm = run(&[op(Instruction::IntOn)]);
        assert_eq!(vm.error.as_deref(), Some("IntOn is not implemented yet"));
    }

    #[test]
    fn number_literals_across_the_full_range_are_pushed() {
        let vm = run(&[0, 999, 1000, 4982, 19999, -1, -3, -19999]);
        assert_eq!(vm.stack, vec![0, 999, 1000, 4982, 19999, -1, -3, -19999]);
        assert!(vm.error.is_none());
    }

    #[test]
    fn negative_literals_work_in_arithmetic() {
        assert_eq!(run(&[-8, 3, op(Instruction::Plus)]).stack, vec![-5]);
    }

    #[test]
    fn unknown_opcodes_are_illegal_instructions() {
        for magic in [-20000, 20158, 20342, 20369, i16::MAX, i16::MIN] {
            let vm = run(&[magic]);
            assert_eq!(
                vm.error,
                Some(format!("Unknown or illegal instruction {magic}")),
                "{magic}"
            );
        }
    }

    /// Index of `JUMP`'s target in the branch tests below.
    const TARGET: i16 = 4;

    #[test]
    fn jump_lands_on_its_target() {
        // 0: 4  1: JUMP  2: 111  3: 222  4: 333  5: END
        let vm = run(&[TARGET, op(Instruction::Jump), 111, 222, 333]);
        assert_eq!(vm.stack, vec![333]);
    }

    #[test]
    fn taken_conditional_branches_land_on_their_target() {
        // 0: cond  1: 4  2: branch  3: 111  4: 333  5: END
        for (branch, cond) in [
            (Instruction::If, 1),
            (Instruction::Ife, 0),
            (Instruction::Ifg, 1),
            (Instruction::Ifeg, 0),
        ] {
            let vm = run(&[cond, TARGET, op(branch), 111, 333]);
            assert_eq!(vm.stack, vec![333], "{branch:?}");
        }
    }

    #[test]
    fn untaken_branch_continues_with_next_instruction() {
        let vm = run(&[0, TARGET, op(Instruction::If), 111, 333]);
        assert_eq!(vm.stack, vec![111, 333]);
    }

    #[test]
    fn call_lands_on_its_target() {
        let vm = run(&[3, op(Instruction::Call), 111, 333]);
        assert_eq!(vm.stack, vec![333]);
    }

    #[test]
    fn step_instruction_stops_on_branch_target() {
        // 0: 0  1: JUMP -- an endless loop back to the start.
        let mut vm = Vm::new();
        vm.code = vec![0, op(Instruction::Jump)];
        assert!(vm.step_instruction());
        assert_eq!(vm.ip, 1);
        assert!(vm.step_instruction());
        assert_eq!(vm.ip, 0);
        assert!(vm.stack.is_empty());
    }

    #[test]
    fn step_instruction_reports_end_of_code() {
        let mut vm = Vm::new();
        vm.code = vec![1, 2];
        assert!(vm.step_instruction());
        assert!(!vm.step_instruction());
        assert_eq!(vm.stack, vec![1, 2]);
    }

    #[test]
    fn jump_out_of_bounds_is_an_error() {
        assert!(run(&[5000, op(Instruction::Jump)]).error.is_some());
        assert!(run(&[-1, op(Instruction::Jump)]).error.is_some());
    }

    /// 0: 1  1: 0  2: JUMP -- pushes a 1 every three instructions, forever.
    fn endless_pusher() -> Vm {
        vm_with(&[1, 0, op(Instruction::Jump)])
    }

    #[test]
    fn run_chronon_stops_at_the_budget() {
        let mut vm = endless_pusher();
        let run = vm.run_chronon(10);
        assert_eq!(
            run,
            ChrononRun {
                executed: 10,
                charged: 10
            }
        );
        // 1 0 JUMP | 1 0 JUMP | 1 0 JUMP | 1
        assert_eq!(vm.stack, vec![1, 1, 1, 1]);
        assert_eq!(vm.ip, 1);
    }

    #[test]
    fn run_chronon_resumes_where_it_stopped() {
        let mut vm = endless_pusher();
        vm.run_chronon(10);
        vm.run_chronon(5);
        // Resumes at ip 1: 0 JUMP | 1 0 JUMP -> one more 1, back at ip 0.
        assert_eq!(vm.stack, vec![1; 5]);
        assert_eq!(vm.ip, 0);
    }

    #[test]
    fn processor_speeds_give_matching_budgets() {
        for speed in [5, 10, 15, 30, 50] {
            let mut vm = endless_pusher();
            assert_eq!(vm.run_chronon(speed).charged, speed);
        }
    }

    #[test]
    fn free_instructions_do_not_use_the_budget() {
        // ICON1 SND2 BEEP DEBUG 7 PRINT 8 9
        let mut vm = vm_with(&[
            op(Instruction::Icon(1)),
            op(Instruction::Sound(2)),
            op(Instruction::Beep),
            op(Instruction::Debug),
            7,
            op(Instruction::Print),
            8,
            9,
        ]);
        let run = vm.run_chronon(2);
        assert_eq!(
            run,
            ChrononRun {
                executed: 7,
                charged: 2
            }
        );
        // Stopped after charging "7" and "8"; "9" was not reached.
        assert_eq!(vm.stack.last(), Some(&8));
        assert_eq!(vm.ip, 7);
    }

    #[test]
    fn sync_ends_the_chronon_and_resumes_after_it() {
        // 1 SYNC 2 3
        let mut vm = vm_with(&[1, op(Instruction::Sync), 2, 3]);
        let run = vm.run_chronon(50);
        assert_eq!(
            run,
            ChrononRun {
                executed: 2,
                charged: 2
            }
        );
        assert_eq!(vm.stack, vec![1]);
        assert_eq!(vm.ip, 2);

        vm.run_chronon(50);
        assert_eq!(vm.stack, vec![1, 2, 3]);
    }

    #[test]
    fn run_chronon_stops_at_end_and_on_error() {
        let mut vm = vm_with(&[1, END, 2]);
        assert_eq!(vm.run_chronon(50).executed, 2);
        assert!(!vm.can_run());
        assert_eq!(vm.run_chronon(50).executed, 0);

        let mut vm = vm_with(&[op(Instruction::Plus), 1, 2]);
        assert_eq!(vm.run_chronon(50).executed, 1);
        assert!(vm.error.is_some());
    }

    #[test]
    fn run_chronon_with_zero_budget_does_nothing() {
        let mut vm = endless_pusher();
        assert_eq!(vm.run_chronon(0).executed, 0);
        assert_eq!(vm.ip, 0);
    }

    #[test]
    fn instruction_magic_numbers_round_trip() {
        for magic in 20000..20400 {
            if let Some(instr) = Instruction::from_magic(magic) {
                assert_eq!(instr.to_magic(), magic, "{instr:?}");
            }
        }
    }
}
