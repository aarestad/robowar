use super::interrupts::{Interrupt, Interrupts, Sense};
use super::registers::RobotIo;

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

impl Register {
    /// Whether `STORE` accepts the register. Storing to any other register
    /// is the *Illegal 'STORE' parameter* error (`BuggyStore`).
    pub fn is_writable(&self) -> bool {
        use Register::*;
        matches!(
            self,
            Var(_)
                | Aim
                | Look
                | Scan
                | SpeedX
                | SpeedY
                | MoveX
                | MoveY
                | Shield
                | Fire
                | Bullet
                | Missile
                | Nuke
                | MegaNuke
                | Hellbore
                | Stunner
                | Mine
                | Laser
                | Drone
                | History
                | Signal
                | Channel
        )
    }

    /// Whether `RECALL` accepts the register. Recalling any other register
    /// is the *Variable not provided* error (`BuggyRecall`).
    pub fn is_readable(&self) -> bool {
        use Register::*;
        matches!(
            self,
            Var(_)
                | X
                | Y
                | Aim
                | Look
                | Scan
                | SpeedX
                | SpeedY
                | Range
                | Radar
                | Doppler
                | Nearest
                | Wall
                | Collision
                | Friend
                | Energy
                | Shield
                | Damage
                | Chronon
                | Random
                | Id
                | Kills
                | Robots
                | Teammates
                | Probe
                | History
                | Signal
                | Channel
        )
    }

    /// The register a stack value names, if any.
    pub fn from_operand(value: i32) -> Option<Self> {
        i16::try_from(value).ok().and_then(Self::from_magic)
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

impl Register {
    /// The register's name as RoboWar 5 prints it (`S()`), e.g. `AIM'`.
    pub fn name(&self) -> String {
        match self {
            Register::Var(n) => format!("{}'", (b'A' + n) as char),
            other => format!("{other:?}'").to_uppercase(),
        }
    }
}

impl Instruction {
    /// The instruction's name as RoboWar 5 prints it (`S()`), e.g. `+`,
    /// `IFG` or `AIM'`.
    pub fn name(&self) -> String {
        match self {
            Instruction::Plus => "+".into(),
            Instruction::Minus => "-".into(),
            Instruction::Times => "*".into(),
            Instruction::Division => "/".into(),
            Instruction::More => ">".into(),
            Instruction::Less => "<".into(),
            Instruction::Same => "=".into(),
            Instruction::NotSame => "!".into(),
            Instruction::Distance => "DIST".into(),
            Instruction::Icon(n) => format!("ICON{n}"),
            Instruction::Sound(n) => format!("SND{n}"),
            Instruction::Register(r) => r.name(),
            other => format!("{other:?}").to_uppercase(),
        }
    }
}

/// Name of any opcode or number literal, as RoboWar 5's `S()` gives it.
pub fn opcode_name(magic: i16) -> String {
    match Instruction::from_magic(magic) {
        Some(instr) => instr.name(),
        None => magic.to_string(),
    }
}

/// Name of a stack value used as an operand: an opcode name if it is one.
fn operand_name(operand: i32) -> String {
    i16::try_from(operand).map_or(operand.to_string(), opcode_name)
}

/// Smallest number literal RoboTalk allows.
pub const MIN_NUMBER: i16 = -19999;
/// Largest number literal RoboTalk allows. Opcodes start above this, at 20000.
pub const MAX_NUMBER: i16 = 19999;

/// Most entries the data stack can hold.
pub const STACK_SIZE: usize = 100;
/// Highest index of the `VSTORE` / `VRECALL` vector (it holds 0..=100).
pub const VECTOR_MAX: i32 = 100;
/// Jump targets must lie in 0..=4999.
pub const MAX_DESTINATION: i32 = 4999;

const END: i16 = 20110;

/// π / 180 and 180 / π, with the precision RoboWar 5 uses. The extra digits
/// matter: `30 100 SIN` gives 50 with these and 49 with the exact value.
pub(crate) const PIO: f64 = 0.01745329252;
pub(crate) const TPI: f64 = 57.2957795131;

/// Why a robot crashed. Each kind matches one of RoboWar 5's `Buggy*` codes
/// and its message in `ShowErrorMessage` (`MainWindow.frm`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmErrorKind {
    StackUnderflow,
    StackOverflow,
    NumberOutOfBounds,
    /// `/` by zero (`BuggyDivision`).
    DivisionByZero,
    /// `MOD` by zero.
    ModByZero,
    /// A division by zero inside a trig instruction (VB runtime error 11).
    TrigDivisionByZero,
    SquareRootOfNegative,
    JumpDestination,
    UnknownOrIllegal,
    /// Execution reached `END` (or ran past the end of the code).
    EndOfCode,
    /// `END` is the very first instruction: the robot has no code.
    NotCompiled,
    /// A VB runtime error with no message of its own (for example
    /// `ARCSIN` of a value above 1). VB reports these as a bug in the game.
    Internal,
    /// `STORE` to something that is not a writable register (`BuggyStore`).
    /// Holds the operand.
    IllegalStore(i32),
    /// `RECALL` of something that is not a readable register
    /// (`BuggyRecall`).
    VariableNotProvided,
    /// `SETINT` on a register that has no interrupt (`BuggySetint`). Holds
    /// the operand.
    IllegalSetint(i32),
    /// `SETPARAM` on a register that takes no parameter
    /// (`BuggySetparam`). Holds the operand.
    IllegalSetparam(i32),
    /// NEAREST used with a processor faster than 10 (`BuggyNearest`).
    NearestTooFast,
    /// PROBE used without probe hardware (`BuggyProbes`).
    ProbesNotEnabled,
    /// A weapon the robot does not have (`BuggyMissiles`, `BuggyStunners`,
    /// ...): the hardware name as VB spells it, such as "TacNukes".
    NotEnabled(&'static str),
    /// CHANNEL set outside 1–10 (`BuggyChannel`).
    InvalidChannel,
    /// An instruction or register this implementation does not support yet.
    /// Holds its opcode.
    NotImplemented(i16),
}

/// A runtime error, with the instruction that caused it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VmError {
    pub kind: VmErrorKind,
    /// Position of the failing instruction (VB's "Instruction No.").
    pub ip: usize,
    /// Opcode of the failing instruction.
    pub opcode: i16,
}

impl std::fmt::Display for VmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = opcode_name(self.opcode);
        match self.kind {
            VmErrorKind::StackUnderflow => write!(f, "Stack underflow {name}"),
            VmErrorKind::StackOverflow => write!(f, "Stack overflow {name}"),
            VmErrorKind::NumberOutOfBounds => write!(f, "Number out of bounds {name}"),
            VmErrorKind::DivisionByZero => write!(f, "Division by zero /"),
            VmErrorKind::ModByZero => write!(f, "Mod by zero"),
            VmErrorKind::TrigDivisionByZero => write!(f, "Division by zero {name}"),
            VmErrorKind::SquareRootOfNegative => write!(f, "Square root of negative number"),
            VmErrorKind::JumpDestination => write!(f, "Jump destination not in program {name}"),
            VmErrorKind::UnknownOrIllegal => write!(f, "Unknown or illegal instruction {name}"),
            VmErrorKind::EndOfCode => write!(f, "End of code reached"),
            VmErrorKind::NotCompiled => write!(f, "Robot not compiled"),
            VmErrorKind::Internal => {
                write!(f, "Bug in the game. Please report this bug. {name}")
            }
            VmErrorKind::IllegalStore(operand) => {
                write!(f, "Illegal 'STORE' parameter {}", operand_name(operand))
            }
            VmErrorKind::IllegalSetint(operand) => {
                write!(f, "Illegal 'SETINT' parameter {}", operand_name(operand))
            }
            VmErrorKind::IllegalSetparam(operand) => {
                write!(f, "Illegal 'SETPARAM' parameter {}", operand_name(operand))
            }
            VmErrorKind::VariableNotProvided => write!(f, "Variable not provided RECALL"),
            VmErrorKind::NearestTooFast => {
                write!(f, "Processor speed to high to use NEAREST")
            }
            VmErrorKind::ProbesNotEnabled => write!(f, "Probes not enabled."),
            VmErrorKind::NotEnabled(what) => write!(f, "{what} not enabled."),
            VmErrorKind::InvalidChannel => {
                write!(f, "Invalid channel (Channels ranges from 1 to 10)")
            }
            VmErrorKind::NotImplemented(opcode) => {
                write!(f, "{} is not implemented yet", opcode_name(opcode))
            }
        }
    }
}

impl std::error::Error for VmError {}

type Exec = Result<(), VmErrorKind>;

#[derive(Debug, Clone, Default)]
pub struct VmAction {
    pub print_text: Option<String>,
    pub play_sound: Option<u8>,
    pub set_icon: Option<u8>,
    /// `BEEP` ran: play the system beep.
    pub beep: bool,
    /// `DEBUG` ran. If the robot is not being debugged yet, RoboWar 5 starts
    /// the debugger on it (unless DEBUG is deactivated in the preferences).
    pub debug_requested: bool,
    /// `DEBUG` ran while this robot was being debugged: stop at a breakpoint.
    pub breakpoint: bool,
}

#[derive(Debug, Clone)]
pub struct Vm {
    pub code: Vec<i16>,
    pub stack: Vec<i32>,
    /// User variables A–Z, by letter index. The X and Y slots are unused:
    /// X' and Y' are the robot's position.
    pub variables: [i32; 26],
    /// The `VSTORE` / `VRECALL` vector, indices 0..=100.
    pub vector: [i32; VECTOR_MAX as usize + 1],
    /// Interrupt handlers, parameters and the pending queue.
    pub interrupts: Interrupts,
    /// Whether this robot is being debugged, which makes `DEBUG` a
    /// breakpoint.
    pub debugging: bool,
    pub ip: usize,
    pub error: Option<VmError>,
    pub action: VmAction,
    /// Set by a branch that changed `ip`, so the fetch loop does not also
    /// advance past the branch target.
    jumped: bool,
    /// Set by `SYNC`: the robot gives up the rest of this chronon.
    synced: bool,
}

impl Default for Vm {
    fn default() -> Self {
        Self::new()
    }
}

/// Result of running one robot for one chronon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChrononRun {
    /// Instructions executed, including the free ones.
    pub executed: u32,
    /// Instructions charged against the processor-speed budget.
    pub charged: u32,
}

/// What `Vm::execute_next` ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Executed {
    /// The instruction didn't count against the processor budget.
    pub free: bool,
    /// It was `SYNC`: the robot's turn is over.
    pub synced: bool,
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

/// Checks a jump target and converts it to an instruction index.
fn destination(addr: i32) -> Result<usize, VmErrorKind> {
    if (0..=MAX_DESTINATION).contains(&addr) {
        Ok(addr as usize)
    } else {
        Err(VmErrorKind::JumpDestination)
    }
}

/// Fails with *Number out of bounds* if `value` is outside ±19999.
fn in_bounds(value: i32) -> Result<i32, VmErrorKind> {
    if value.abs() > MAX_NUMBER as i32 {
        Err(VmErrorKind::NumberOutOfBounds)
    } else {
        Ok(value)
    }
}

/// Converts a VB `Double` result to an integer with `Fix` (truncation).
fn fix(value: f64) -> i32 {
    value.trunc() as i32
}

/// VB's `Sgn`.
fn sgn(value: i32) -> i32 {
    value.signum()
}

/// VB's `Asn` helper: `Atn(x / Sqr(1 - x²))`, computed with a `Single`
/// argument as RoboWar 5 does. Fails where VB raises a runtime error.
fn vb_asn(x: f32) -> Result<f32, VmErrorKind> {
    let d = -x * x + 1.0;
    if d < 0.0 {
        return Err(VmErrorKind::Internal);
    }
    let root = f64::from(d).sqrt();
    if root == 0.0 {
        return Err(VmErrorKind::TrigDivisionByZero);
    }
    Ok((f64::from(x) / root).atan() as f32)
}

/// VB's `Acn` helper: `Atn(-x / Sqr(1 - x²)) + 2 * Atn(1)`.
fn vb_acn(x: f32) -> Result<f32, VmErrorKind> {
    let d = -x * x + 1.0;
    if d < 0.0 {
        return Err(VmErrorKind::Internal);
    }
    let root = f64::from(d).sqrt();
    if root == 0.0 {
        return Err(VmErrorKind::TrigDivisionByZero);
    }
    Ok(((-f64::from(x) / root).atan() + 2.0 * 1f64.atan()) as f32)
}

impl Vm {
    pub fn new() -> Self {
        Self {
            code: Vec::new(),
            stack: Vec::with_capacity(STACK_SIZE),
            variables: [0; 26],
            vector: [0; VECTOR_MAX as usize + 1],
            interrupts: Interrupts::default(),
            debugging: false,
            ip: 0,
            error: None,
            action: VmAction::default(),
            jumped: false,
            synced: false,
        }
    }

    /// Clears the robot's state for a new battle, keeping its code.
    pub fn reset(&mut self) {
        let code = std::mem::take(&mut self.code);
        *self = Self {
            code,
            debugging: self.debugging,
            ..Self::new()
        };
    }

    /// Pushes a value, failing on overflow. For callers outside the
    /// instruction set (tests, the debugger); errors are recorded at `ip`.
    pub fn push(&mut self, value: i32) {
        if let Err(kind) = self.push_value(value) {
            self.fail(kind, self.code.get(self.ip).copied().unwrap_or(END));
        }
    }

    pub fn pop(&mut self) -> Option<i32> {
        self.stack.pop()
    }

    pub fn peek(&self) -> Option<i32> {
        self.stack.last().copied()
    }

    /// Whether the VM can execute another instruction. It stops for good on
    /// its first error, including reaching `END`.
    pub fn can_run(&self) -> bool {
        self.error.is_none()
    }

    fn fail(&mut self, kind: VmErrorKind, opcode: i16) {
        self.error = Some(VmError {
            kind,
            ip: self.ip,
            opcode,
        });
    }

    /// Fetches and executes the instruction at `ip`, then advances `ip`
    /// unless the instruction branched. Returns the opcode executed.
    fn fetch_execute(&mut self, io: &mut dyn RobotIo) -> i16 {
        // Running off the end of the code acts like reaching END.
        let magic = self.code.get(self.ip).copied().unwrap_or(END);
        self.jumped = false;
        self.synced = false;
        match self.execute_instruction(magic, io) {
            Ok(()) => {
                if !self.jumped {
                    self.ip += 1;
                }
            }
            Err(kind) => self.fail(kind, magic),
        }
        magic
    }

    /// Executes a single instruction, ignoring the chronon budget (for the
    /// debugger). Returns whether the VM can keep running.
    pub fn step_instruction(&mut self, io: &mut dyn RobotIo) -> bool {
        if !self.can_run() {
            return false;
        }
        self.fetch_execute(io);
        self.can_run()
    }

    /// Starts the robot's chronon: queues the interrupts that happened and,
    /// if interrupts are enabled, enters the handler of the one that runs
    /// next (RoboWar 5's "INTERUPPSKODEN" block). `run_chronon` calls this;
    /// the debugger calls it at chronon boundaries.
    pub fn begin_chronon(&mut self, io: &mut dyn RobotIo) {
        if !self.can_run() {
            return;
        }
        if let Err(kind) = self.check_interrupts(io) {
            let opcode = self.code.get(self.ip).copied().unwrap_or(END);
            self.fail(kind, opcode);
        }
    }

    fn check_interrupts(&mut self, io: &mut dyn RobotIo) -> Exec {
        let sense = Sense {
            x: io.recall(Register::X)?,
            y: io.recall(Register::Y)?,
            speed_x: io.recall(Register::SpeedX)?,
            speed_y: io.recall(Register::SpeedY)?,
            shield: io.recall(Register::Shield)?,
            damage: io.recall(Register::Damage)?,
            chronon: io.recall(Register::Chronon)?,
            in_wall: io.in_wall(),
            in_collision: io.in_collision(),
        };
        self.interrupts.check(&sense);
        if !self.interrupts.enabled {
            return Ok(());
        }
        // A queued interrupt runs first. Otherwise RADAR, RANGE and CHRONON
        // are checked, in that order.
        let handler = match self.interrupts.queue.pop() {
            Some(next) => Some(next.handler),
            None => self
                .interrupts
                .radar_fires(io.radar_distance())
                .or_else(|| self.interrupts.range_fires(io.range_distance()))
                .or_else(|| self.interrupts.chronon_fires(sense.chronon)),
        };
        if let Some(handler) = handler {
            // Nothing has run yet this chronon, so the robot resumes at ip.
            self.push_value(self.ip as i32)?;
            self.enter_handler(handler);
        }
        Ok(())
    }

    /// Jumps to an interrupt handler and disables interrupts. The caller
    /// has pushed the return address.
    fn enter_handler(&mut self, handler: i32) {
        // SETINT only installs handlers in 0..=4999.
        self.ip = handler as usize;
        self.interrupts.enabled = false;
    }

    /// After STORE to AIM, LOOK or SCAN, RoboWar 5 checks RADAR (AIM, SCAN)
    /// and RANGE (AIM, LOOK) at once, and a hit calls the handler straight
    /// away, returning to the instruction after the STORE.
    fn turret_moved(&mut self, reg: Register, io: &mut dyn RobotIo) {
        if !self.interrupts.enabled {
            return;
        }
        let radar = matches!(reg, Register::Aim | Register::Scan);
        let range = matches!(reg, Register::Aim | Register::Look);
        if !radar && !range {
            return;
        }
        let mut handler = None;
        if radar {
            handler = self.interrupts.radar_fires(io.radar_distance());
        }
        if handler.is_none() && range {
            handler = self.interrupts.range_fires(io.range_distance());
        }
        if let Some(handler) = handler {
            // STORE just popped two values, so there is room.
            self.stack.push(self.return_address());
            self.enter_handler(handler);
            self.jumped = true;
        }
    }

    /// Runs the robot for one chronon: up to `budget` instructions (its
    /// processor speed), not counting free ones. Stops early on `SYNC` or an
    /// error (`END` is one). The VM keeps its state, so the next call
    /// resumes where this one stopped.
    pub fn run_chronon(&mut self, budget: u32, io: &mut dyn RobotIo) -> ChrononRun {
        let mut run = ChrononRun {
            executed: 0,
            charged: 0,
        };
        self.begin_chronon(io);
        while run.charged < budget && self.can_run() {
            let done = self.execute_next(io);
            run.executed += 1;
            if !done.free {
                run.charged += 1;
            }
            if done.synced {
                break;
            }
        }
        run
    }

    /// Runs the instruction at `ip`, as one step of `run_chronon` (which
    /// the engine's debugger drives one instruction at a time). The caller
    /// checks `can_run` first.
    pub fn execute_next(&mut self, io: &mut dyn RobotIo) -> Executed {
        let magic = self.fetch_execute(io);
        Executed {
            free: Instruction::from_magic(magic).is_some_and(|i| i.is_free()),
            synced: self.synced,
        }
    }

    // Stack helpers. Each checks for underflow/overflow first, so a failing
    // instruction leaves the stack as it found it (VB checks before it
    // changes anything, too).

    fn push_value(&mut self, value: i32) -> Exec {
        if self.stack.len() >= STACK_SIZE {
            return Err(VmErrorKind::StackOverflow);
        }
        self.stack.push(value);
        Ok(())
    }

    fn need(&self, n: usize) -> Exec {
        if self.stack.len() < n {
            Err(VmErrorKind::StackUnderflow)
        } else {
            Ok(())
        }
    }

    fn pop1(&mut self) -> Result<i32, VmErrorKind> {
        self.stack.pop().ok_or(VmErrorKind::StackUnderflow)
    }

    /// Pops two operands, returning `(below, top)`.
    fn pop2(&mut self) -> Result<(i32, i32), VmErrorKind> {
        self.need(2)?;
        let top = self.stack.pop().unwrap();
        let below = self.stack.pop().unwrap();
        Ok((below, top))
    }

    /// Applies a binary operator: `a b OP` pushes `f(a, b)`.
    fn binary(&mut self, f: impl FnOnce(i32, i32) -> Result<i32, VmErrorKind>) -> Exec {
        self.need(2)?;
        let len = self.stack.len();
        let result = f(self.stack[len - 2], self.stack[len - 1])?;
        self.stack.truncate(len - 2);
        self.stack.push(result);
        Ok(())
    }

    /// Applies a unary operator to the top of the stack.
    fn unary(&mut self, f: impl FnOnce(i32) -> Result<i32, VmErrorKind>) -> Exec {
        let top = self.stack.last_mut().ok_or(VmErrorKind::StackUnderflow)?;
        *top = f(*top)?;
        Ok(())
    }

    fn jump_to(&mut self, target: usize) {
        self.ip = target;
        self.jumped = true;
    }

    /// The return address a call pushes: the instruction after this one.
    fn return_address(&self) -> i32 {
        self.ip as i32 + 1
    }

    fn execute_instruction(&mut self, magic: i16, io: &mut dyn RobotIo) -> Exec {
        let Some(instr) = Instruction::from_magic(magic) else {
            if (MIN_NUMBER..=MAX_NUMBER).contains(&magic) {
                return self.push_value(magic as i32);
            }
            return Err(VmErrorKind::UnknownOrIllegal);
        };
        match instr {
            Instruction::End => {
                return Err(if self.ip == 0 {
                    VmErrorKind::NotCompiled
                } else {
                    VmErrorKind::EndOfCode
                });
            }
            Instruction::Nop => {}

            Instruction::Plus => self.binary(|a, b| in_bounds(a + b))?,
            Instruction::Minus => self.binary(|a, b| in_bounds(a - b))?,
            Instruction::Times => self.binary(|a, b| in_bounds(a * b))?,
            Instruction::Division => self.binary(|a, b| {
                if b == 0 {
                    Err(VmErrorKind::DivisionByZero)
                } else {
                    Ok(a / b)
                }
            })?,
            // VB's Mod: the result takes the sign of the dividend, like Rust's %.
            Instruction::Mod => self.binary(|a, b| {
                if b == 0 {
                    Err(VmErrorKind::ModByZero)
                } else {
                    Ok(a % b)
                }
            })?,
            Instruction::Max => self.binary(|a, b| Ok(a.max(b)))?,
            Instruction::Min => self.binary(|a, b| Ok(a.min(b)))?,

            Instruction::More => self.binary(|a, b| Ok(i32::from(a > b)))?,
            Instruction::Less => self.binary(|a, b| Ok(i32::from(a < b)))?,
            Instruction::Same => self.binary(|a, b| Ok(i32::from(a == b)))?,
            Instruction::NotSame => self.binary(|a, b| Ok(i32::from(a != b)))?,

            // The logical operators treat any non-zero value as true and
            // give 0 or 1.
            Instruction::And => self.binary(|a, b| Ok(i32::from(a != 0 && b != 0)))?,
            Instruction::Or => self.binary(|a, b| Ok(i32::from(a != 0 || b != 0)))?,
            Instruction::Xor => self.binary(|a, b| Ok(i32::from((a != 0) != (b != 0))))?,
            Instruction::Not => self.unary(|a| Ok(i32::from(a == 0)))?,

            Instruction::Abs => self.unary(|a| Ok(a.abs()))?,
            Instruction::Chs => self.unary(|a| Ok(-a))?,
            Instruction::Sqrt => self.unary(|a| {
                if a < 0 {
                    Err(VmErrorKind::SquareRootOfNegative)
                } else {
                    Ok(fix(f64::from(a).sqrt()))
                }
            })?,
            // DIST: x y -> sqrt(x² + y²), truncated.
            Instruction::Distance => self.binary(|x, y| {
                let (x, y) = (f64::from(x), f64::from(y));
                Ok(fix((x * x + y * y).sqrt()))
            })?,

            // SIN / COS: angle hyp -> hyp * f(angle), truncated.
            Instruction::Sin => {
                self.binary(|angle, hyp| Ok(fix(f64::from(hyp) * (f64::from(angle) * PIO).sin())))?
            }
            Instruction::Cos => {
                self.binary(|angle, hyp| Ok(fix(f64::from(hyp) * (f64::from(angle) * PIO).cos())))?
            }
            // TAN: angle hyp -> hyp * tan(90 - angle), truncated and clipped
            // to ±19999. (RoboWar 5 measures the angle from the vertical.)
            Instruction::Tan => self.binary(|angle, hyp| {
                let t = (f64::from(hyp) * ((90.0 - f64::from(angle)) * PIO).tan()).trunc();
                let max = f64::from(MAX_NUMBER);
                let clipped = if t.abs() > max { max.copysign(t) } else { t };
                Ok(clipped as i32)
            })?,
            // ARCTAN: x y -> compass heading of (x, y) in degrees, 0 = up,
            // rounded half-to-even like VB's Round.
            Instruction::Arctan => self.binary(|x, y| {
                if x != 0 {
                    let deg = TPI * (f64::from(y) / f64::from(x)).atan() + 90.0
                        - 90.0 * f64::from(sgn(x) - 1);
                    Ok(deg.round_ties_even() as i32)
                } else {
                    Ok(90 * sgn(y) * (sgn(y) + 1))
                }
            })?,
            // ARCSIN / ARCCOS: hyp opp -> degrees, truncated.
            Instruction::ArcSin => self.binary(|hyp, opp| {
                if opp != hyp {
                    let ratio = f64::from(opp) / f64::from(hyp);
                    if !ratio.is_finite() {
                        return Err(VmErrorKind::TrigDivisionByZero);
                    }
                    Ok(fix(TPI * f64::from(vb_asn(ratio as f32)?)))
                } else {
                    Ok(90 * sgn(opp) * sgn(hyp))
                }
            })?,
            Instruction::ArcCos => self.binary(|hyp, adj| {
                if adj != hyp {
                    let ratio = f64::from(adj) / f64::from(hyp);
                    if !ratio.is_finite() {
                        return Err(VmErrorKind::TrigDivisionByZero);
                    }
                    Ok(fix(TPI * f64::from(vb_acn(ratio as f32)?)))
                } else {
                    Ok(if sgn(adj) != sgn(hyp) { 180 } else { 0 })
                }
            })?,

            Instruction::Drop => {
                self.pop1()?;
            }
            Instruction::DropAll => self.stack.clear(),
            Instruction::Dup => {
                let top = self.peek().ok_or(VmErrorKind::StackUnderflow)?;
                self.push_value(top)?;
            }
            Instruction::Swap => {
                self.need(2)?;
                let len = self.stack.len();
                self.stack.swap(len - 1, len - 2);
            }
            // n ROLL: moves the element below the count down n places, so
            // `1 2 3 4 5 2 ROLL` gives `1 2 5 3 4`.
            Instruction::Roll => {
                let n = self.peek().ok_or(VmErrorKind::StackUnderflow)?;
                let len = self.stack.len() as i64;
                if len < i64::from(n) + 2 {
                    return Err(VmErrorKind::StackUnderflow);
                }
                if n < 0 && len - i64::from(n) - 1 > STACK_SIZE as i64 {
                    // VB writes past the end of its stack array (error 9).
                    return Err(VmErrorKind::Internal);
                }
                self.stack.pop();
                if n > 0 {
                    let value = self.stack.pop().unwrap();
                    let at = self.stack.len() - n as usize;
                    self.stack.insert(at, value);
                }
                // n <= 0: VB only removes the count (a negative n writes
                // above the top of the stack, where it is never seen).
            }

            // JUMP (and RETURN, the same opcode): addr ->
            Instruction::Jump => {
                let target = destination(self.peek().ok_or(VmErrorKind::StackUnderflow)?)?;
                self.stack.pop();
                self.jump_to(target);
            }
            // CALL: addr -> return-address
            Instruction::Call => {
                let target = destination(self.peek().ok_or(VmErrorKind::StackUnderflow)?)?;
                let ret = self.return_address();
                *self.stack.last_mut().unwrap() = ret;
                self.jump_to(target);
            }
            // IF: cond addr -> (calls addr, leaving the return address, if
            // cond is non-zero)
            Instruction::If => {
                self.need(2)?;
                let len = self.stack.len();
                let (cond, addr) = (self.stack[len - 2], self.stack[len - 1]);
                if cond != 0 {
                    let target = destination(addr)?;
                    self.stack.truncate(len - 2);
                    self.stack.push(self.return_address());
                    self.jump_to(target);
                } else {
                    self.stack.truncate(len - 2);
                }
            }
            // IFE: cond then else -> return-address (calls `then` if cond is
            // non-zero, otherwise `else`)
            Instruction::Ife => {
                self.need(3)?;
                let len = self.stack.len();
                let (cond, then, other) = (
                    self.stack[len - 3],
                    self.stack[len - 2],
                    self.stack[len - 1],
                );
                let target = destination(if cond != 0 { then } else { other })?;
                self.stack.truncate(len - 3);
                self.stack.push(self.return_address());
                self.jump_to(target);
            }
            // IFG: cond addr -> (jumps to addr if cond is non-zero)
            Instruction::Ifg => {
                self.need(2)?;
                let len = self.stack.len();
                let (cond, addr) = (self.stack[len - 2], self.stack[len - 1]);
                if cond != 0 {
                    let target = destination(addr)?;
                    self.jump_to(target);
                }
                self.stack.truncate(len - 2);
            }
            // IFEG: cond then else -> (jumps to `then` if cond is non-zero,
            // otherwise `else`)
            Instruction::Ifeg => {
                self.need(3)?;
                let len = self.stack.len();
                let (cond, then, other) = (
                    self.stack[len - 3],
                    self.stack[len - 2],
                    self.stack[len - 1],
                );
                let target = destination(if cond != 0 { then } else { other })?;
                self.stack.truncate(len - 3);
                self.jump_to(target);
            }

            // STORE: value register ->
            Instruction::Store => {
                self.need(2)?;
                let len = self.stack.len();
                let (value, operand) = (self.stack[len - 2], self.stack[len - 1]);
                let reg = Register::from_operand(operand)
                    .filter(Register::is_writable)
                    .ok_or(VmErrorKind::IllegalStore(operand))?;
                match reg {
                    Register::Var(n) => self.variables[usize::from(n)] = value,
                    _ => io.store(reg, value)?,
                }
                self.stack.truncate(len - 2);
                self.turret_moved(reg, io);
            }
            // RECALL: register -> value
            Instruction::Recall => {
                let operand = self.peek().ok_or(VmErrorKind::StackUnderflow)?;
                let reg = Register::from_operand(operand)
                    .filter(Register::is_readable)
                    .ok_or(VmErrorKind::VariableNotProvided)?;
                let value = match reg {
                    Register::Var(n) => self.variables[usize::from(n)],
                    _ => io.recall(reg)?,
                };
                *self.stack.last_mut().unwrap() = value;
            }
            // VSTORE: value index -> ; an index outside 0..=100 is ignored.
            Instruction::VStore => {
                let (value, index) = self.pop2()?;
                if (0..=VECTOR_MAX).contains(&index) {
                    self.vector[index as usize] = value;
                }
            }
            // VRECALL: index -> value; an index outside 0..=100 reads 0.
            Instruction::VRecall => {
                let index = self.peek().ok_or(VmErrorKind::StackUnderflow)?;
                let value = if (0..=VECTOR_MAX).contains(&index) {
                    self.vector[index as usize]
                } else {
                    0
                };
                *self.stack.last_mut().unwrap() = value;
            }

            Instruction::Register(r) => {
                // A quoted register is an operand: push its reference for
                // STORE / RECALL / SETINT / SETPARAM to consume.
                self.push_value(i32::from(r.to_magic()))?;
            }

            Instruction::IntOn => {
                self.interrupts.enabled = true;
                if let Some(next) = self.interrupts.queue.last().copied() {
                    self.push_value(self.return_address())?;
                    self.interrupts.queue.pop();
                    self.enter_handler(next.handler);
                    self.jumped = true;
                }
            }
            Instruction::IntOff => self.interrupts.enabled = false,
            // RTI: return-address -> ; or, if another interrupt is queued,
            // goes straight to its handler and keeps the return address.
            Instruction::Rti => {
                let ret = self.peek().ok_or(VmErrorKind::StackUnderflow)?;
                self.interrupts.enabled = true;
                if let Some(next) = self.interrupts.queue.pop() {
                    self.enter_handler(next.handler);
                    self.jumped = true;
                } else {
                    let target = destination(ret)?;
                    self.stack.pop();
                    self.jump_to(target);
                }
            }
            Instruction::FlushInt => self.interrupts.queue.clear(),
            // SETINT: handler register -> ; a handler of -1 removes it.
            Instruction::SetInt => {
                self.need(2)?;
                let len = self.stack.len();
                let (handler, operand) = (self.stack[len - 2], self.stack[len - 1]);
                if !(-1..=MAX_DESTINATION).contains(&handler) {
                    return Err(VmErrorKind::JumpDestination);
                }
                let kind = Register::from_operand(operand)
                    .and_then(Interrupt::from_register)
                    .ok_or(VmErrorKind::IllegalSetint(operand))?;
                let shield = if kind == Interrupt::Shield {
                    io.recall(Register::Shield)?
                } else {
                    0
                };
                self.interrupts.set_handler(kind, handler, shield);
                self.stack.truncate(len - 2);
            }
            // SETPARAM: value register ->
            Instruction::SetParam => {
                self.need(2)?;
                let len = self.stack.len();
                let (value, operand) = (self.stack[len - 2], self.stack[len - 1]);
                let reg = Register::from_operand(operand);
                match reg {
                    Some(reg @ (Register::History | Register::Probe)) => {
                        io.set_selector(reg, value)
                    }
                    _ => {
                        let kind = reg
                            .and_then(Interrupt::from_register)
                            .filter(Interrupt::has_param)
                            .ok_or(VmErrorKind::IllegalSetparam(operand))?;
                        // The DAMAGE threshold can't be above the robot's
                        // current damage.
                        let value = if kind == Interrupt::Damage {
                            value.min(io.recall(Register::Damage)?)
                        } else {
                            value
                        };
                        self.interrupts.set_param(kind, value);
                    }
                }
                self.stack.truncate(len - 2);
            }

            Instruction::Beep => self.action.beep = true,
            // PRINT shows the top of the stack and leaves it there.
            Instruction::Print => {
                let value = self.peek().ok_or(VmErrorKind::StackUnderflow)?;
                self.action.print_text = Some(value.to_string());
            }
            Instruction::Sync => self.synced = true,
            Instruction::Debug => {
                self.action.debug_requested = true;
                if self.debugging {
                    self.action.breakpoint = true;
                    self.synced = true;
                }
            }
            Instruction::Icon(n) => self.action.set_icon = Some(n),
            Instruction::Sound(n) => self.action.play_sound = Some(n),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::interrupts::{Interrupt, Queued};
    use crate::arena::registers::Registers;

    /// A queued ROBOTS interrupt with the given handler.
    fn queued(handler: i32) -> Queued {
        Queued {
            kind: Interrupt::Robots,
            handler,
        }
    }

    const END: i16 = 20110;

    /// Runs `code` (an `END` is appended) until it stops.
    fn run_to_stop(code: &[i16]) -> Vm {
        let mut vm = Vm::new();
        vm.code = code.to_vec();
        vm.code.push(END);
        for _ in 0..10_000 {
            if !vm.step_instruction(&mut Registers::default()) {
                return vm;
            }
        }
        panic!("program did not finish");
    }

    /// Runs `code` (an `END` is appended), checks that it got as far as the
    /// `END` without crashing, and returns the VM.
    fn run(code: &[i16]) -> Vm {
        let vm = run_to_stop(code);
        let error = vm.error.expect("stopped");
        assert_eq!(error.kind, VmErrorKind::EndOfCode, "crashed: {error}");
        vm
    }

    /// Runs `code` (an `END` is appended) and returns the error it crashed
    /// with before reaching the `END`.
    fn crash(code: &[i16]) -> VmError {
        let error = run_to_stop(code).error.expect("stopped");
        assert_ne!(error.kind, VmErrorKind::EndOfCode, "did not crash");
        error
    }

    fn crash_kind(code: &[i16]) -> VmErrorKind {
        crash(code).kind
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
        vm.execute_instruction(Instruction::Plus.to_magic(), &mut Registers::default())
            .unwrap();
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
        assert_eq!(
            crash_kind(&[1, 0, op(Instruction::Division)]),
            VmErrorKind::DivisionByZero
        );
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
        vm.execute_instruction(op(Instruction::Abs), &mut Registers::default())
            .unwrap();
        assert_eq!(vm.stack, vec![8]);
        assert_eq!(run(&[3, op(Instruction::Chs)]).stack, vec![-3]);
    }

    #[test]
    fn nop_does_nothing() {
        assert_eq!(run(&[7, op(Instruction::Nop)]).stack, vec![7]);
    }

    #[test]
    fn reaching_end_crashes_the_robot() {
        // RoboWar 5 treats END as "End of code reached", a fatal error.
        let vm = run(&[1, END, 2]);
        assert_eq!(vm.stack, vec![1]);
        assert_eq!(vm.error.unwrap().ip, 1);
        assert!(!vm.can_run());
    }

    #[test]
    fn end_as_first_instruction_means_not_compiled() {
        let vm = run_to_stop(&[]);
        assert_eq!(vm.error.unwrap().kind, VmErrorKind::NotCompiled);
        assert_eq!(vm.error.unwrap().to_string(), "Robot not compiled");
    }

    #[test]
    fn running_off_the_end_of_the_code_is_end_of_code() {
        let mut vm = vm_with(&[1]);
        vm.run_chronon(50, &mut Registers::default());
        assert_eq!(vm.error.unwrap().kind, VmErrorKind::EndOfCode);
    }

    #[test]
    fn binary_operator_on_short_stack_underflows() {
        assert_eq!(
            crash_kind(&[1, op(Instruction::Plus)]),
            VmErrorKind::StackUnderflow
        );
        assert_eq!(
            crash_kind(&[op(Instruction::Dup)]),
            VmErrorKind::StackUnderflow
        );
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
        vm.execute_instruction(20115, &mut Registers::default())
            .unwrap();
        assert_eq!(vm.stack, vec![-69]);
    }

    #[test]
    fn unimplemented_registers_report_an_error() {
        let error = crash(&[Register::Doppler.to_magic(), op(Instruction::Recall)]);
        assert_eq!(error.to_string(), "DOPPLER' is not implemented yet");
    }

    #[test]
    fn number_literals_across_the_full_range_are_pushed() {
        let vm = run(&[0, 999, 1000, 4982, 19999, -1, -3, -19999]);
        assert_eq!(vm.stack, vec![0, 999, 1000, 4982, 19999, -1, -3, -19999]);
    }

    #[test]
    fn negative_literals_work_in_arithmetic() {
        assert_eq!(run(&[-8, 3, op(Instruction::Plus)]).stack, vec![-5]);
    }

    #[test]
    fn unknown_opcodes_are_illegal_instructions() {
        for magic in [-20000, 20158, 20342, 20369, i16::MAX, i16::MIN] {
            let error = crash(&[magic]);
            assert_eq!(error.kind, VmErrorKind::UnknownOrIllegal, "{magic}");
            assert_eq!(
                error.to_string(),
                format!("Unknown or illegal instruction {magic}")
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
        let vm = run(&[1, TARGET, op(Instruction::Ifg), 111, 333]);
        assert_eq!(vm.stack, vec![333]);
        // IF is a call: it leaves the return address (3).
        let vm = run(&[1, TARGET, op(Instruction::If), 111, 333]);
        assert_eq!(vm.stack, vec![3, 333]);
        // 0: cond  1: 5  2: 4  3: branch  4: 111  5: 333  6: END
        for (cond, expected) in [(1, vec![333]), (0, vec![111, 333])] {
            let vm = run(&[cond, 5, 4, op(Instruction::Ifeg), 111, 333]);
            assert_eq!(vm.stack, expected, "IFEG {cond}");
        }
        for (cond, expected) in [(1, vec![4, 333]), (0, vec![4, 111, 333])] {
            let vm = run(&[cond, 5, 4, op(Instruction::Ife), 111, 333]);
            assert_eq!(vm.stack, expected, "IFE {cond}");
        }
    }

    #[test]
    fn untaken_branch_continues_with_next_instruction() {
        let vm = run(&[0, TARGET, op(Instruction::If), 111, 333]);
        assert_eq!(vm.stack, vec![111, 333]);
    }

    #[test]
    fn call_lands_on_its_target() {
        // CALL replaces the address with the return address (2).
        let vm = run(&[3, op(Instruction::Call), 111, 333]);
        assert_eq!(vm.stack, vec![2, 333]);
    }

    #[test]
    fn step_instruction_stops_on_branch_target() {
        // 0: 0  1: JUMP -- an endless loop back to the start.
        let mut vm = Vm::new();
        vm.code = vec![0, op(Instruction::Jump)];
        assert!(vm.step_instruction(&mut Registers::default()));
        assert_eq!(vm.ip, 1);
        assert!(vm.step_instruction(&mut Registers::default()));
        assert_eq!(vm.ip, 0);
        assert!(vm.stack.is_empty());
    }

    #[test]
    fn step_instruction_reports_end_of_code() {
        let mut vm = Vm::new();
        vm.code = vec![1, 2];
        assert!(vm.step_instruction(&mut Registers::default()));
        assert!(vm.step_instruction(&mut Registers::default()));
        // The next step runs off the end, which acts like END.
        assert!(!vm.step_instruction(&mut Registers::default()));
        assert_eq!(vm.stack, vec![1, 2]);
        assert_eq!(vm.error.unwrap().kind, VmErrorKind::EndOfCode);
    }

    #[test]
    fn jump_out_of_bounds_is_an_error() {
        assert_eq!(
            crash_kind(&[5000, op(Instruction::Jump)]),
            VmErrorKind::JumpDestination
        );
        assert_eq!(
            crash_kind(&[-1, op(Instruction::Jump)]),
            VmErrorKind::JumpDestination
        );
    }

    /// 0: 1  1: 0  2: JUMP -- pushes a 1 every three instructions, forever.
    fn endless_pusher() -> Vm {
        vm_with(&[1, 0, op(Instruction::Jump)])
    }

    #[test]
    fn run_chronon_stops_at_the_budget() {
        let mut vm = endless_pusher();
        let run = vm.run_chronon(10, &mut Registers::default());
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
        vm.run_chronon(10, &mut Registers::default());
        vm.run_chronon(5, &mut Registers::default());
        // Resumes at ip 1: 0 JUMP | 1 0 JUMP -> one more 1, back at ip 0.
        assert_eq!(vm.stack, vec![1; 5]);
        assert_eq!(vm.ip, 0);
    }

    #[test]
    fn processor_speeds_give_matching_budgets() {
        for speed in [5, 10, 15, 30, 50] {
            let mut vm = endless_pusher();
            assert_eq!(
                vm.run_chronon(speed, &mut Registers::default()).charged,
                speed
            );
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
        let run = vm.run_chronon(2, &mut Registers::default());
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
        let run = vm.run_chronon(50, &mut Registers::default());
        assert_eq!(
            run,
            ChrononRun {
                executed: 2,
                charged: 2
            }
        );
        assert_eq!(vm.stack, vec![1]);
        assert_eq!(vm.ip, 2);

        vm.run_chronon(50, &mut Registers::default());
        assert_eq!(vm.stack, vec![1, 2, 3]);
    }

    #[test]
    fn run_chronon_stops_at_end_and_on_error() {
        let mut vm = vm_with(&[1, END, 2]);
        assert_eq!(vm.run_chronon(50, &mut Registers::default()).executed, 2);
        assert!(!vm.can_run());
        assert_eq!(vm.run_chronon(50, &mut Registers::default()).executed, 0);

        let mut vm = vm_with(&[op(Instruction::Plus), 1, 2]);
        assert_eq!(vm.run_chronon(50, &mut Registers::default()).executed, 1);
        assert_eq!(vm.error.unwrap().kind, VmErrorKind::StackUnderflow);
    }

    #[test]
    fn run_chronon_with_zero_budget_does_nothing() {
        let mut vm = endless_pusher();
        assert_eq!(vm.run_chronon(0, &mut Registers::default()).executed, 0);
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

    // ---- P1: semantics of the existing ops, checked against Combat() ----

    use Instruction as I;

    #[test]
    fn arithmetic_results_outside_19999_are_out_of_bounds() {
        let error = crash(&[19999, 1, op(I::Plus)]);
        assert_eq!(error.kind, VmErrorKind::NumberOutOfBounds);
        assert_eq!(error.to_string(), "Number out of bounds +");
        assert_eq!(
            crash_kind(&[-19999, 1, op(I::Minus)]),
            VmErrorKind::NumberOutOfBounds
        );
        assert_eq!(
            crash_kind(&[200, 100, op(I::Times)]),
            VmErrorKind::NumberOutOfBounds
        );
        // The limit itself is fine.
        assert_eq!(run(&[19998, 1, op(I::Plus)]).stack, vec![19999]);
        assert_eq!(run(&[-19998, 1, op(I::Minus)]).stack, vec![-19999]);
    }

    #[test]
    fn division_truncates_toward_zero() {
        assert_eq!(run(&[-7, 2, op(I::Division)]).stack, vec![-3]);
    }

    #[test]
    fn mod_by_zero_is_an_error() {
        let error = crash(&[5, 0, op(I::Mod)]);
        assert_eq!(error.kind, VmErrorKind::ModByZero);
        assert_eq!(error.to_string(), "Mod by zero");
    }

    #[test]
    fn appendix_e_examples() {
        assert_eq!(
            run(&[1, 2, 3, 4, 5, 2, op(I::Roll)]).stack,
            vec![1, 2, 5, 3, 4]
        );
        assert_eq!(run(&[-5, 0, op(I::Arctan)]).stack, vec![270]);
        assert_eq!(run(&[30, 100, op(I::Sin)]).stack, vec![50]);
        assert_eq!(run(&[-69, 360, op(I::Mod)]).stack, vec![-69]);
    }

    #[test]
    fn logical_operators_give_0_or_1() {
        for (a, b, and, or, xor) in [
            (0, 0, 0, 0, 0),
            (0, 5, 0, 1, 1),
            (6, 0, 0, 1, 1),
            (6, 5, 1, 1, 0),
        ] {
            assert_eq!(run(&[a, b, op(I::And)]).stack, vec![and], "{a} AND {b}");
            assert_eq!(run(&[a, b, op(I::Or)]).stack, vec![or], "{a} OR {b}");
            assert_eq!(run(&[a, b, op(I::Xor)]).stack, vec![xor], "{a} XOR {b}");
        }
        assert_eq!(run(&[0, op(I::Not)]).stack, vec![1]);
        assert_eq!(run(&[7, op(I::Not)]).stack, vec![0]);
        assert_eq!(run(&[-1, op(I::Not)]).stack, vec![0]);
    }

    #[test]
    fn roll_moves_the_element_down_n_places() {
        assert_eq!(run(&[1, 2, 3, 1, op(I::Roll)]).stack, vec![1, 3, 2]);
        // 0 ROLL only removes the count.
        assert_eq!(run(&[1, 2, 3, 0, op(I::Roll)]).stack, vec![1, 2, 3]);
        // Rolling all the way to the bottom.
        assert_eq!(run(&[1, 2, 3, 2, op(I::Roll)]).stack, vec![3, 1, 2]);
    }

    #[test]
    fn roll_needs_n_plus_one_elements_below_the_count() {
        assert_eq!(
            crash_kind(&[1, 2, 2, op(I::Roll)]),
            VmErrorKind::StackUnderflow
        );
        assert_eq!(crash_kind(&[op(I::Roll)]), VmErrorKind::StackUnderflow);
    }

    #[test]
    fn call_and_return_use_the_data_stack() {
        // 0: 5  1: CALL  2: 7  3: 9  4: (pad)  5: 4  6: SWAP  7: JUMP(=RETURN)
        // The subroutine at 5 pushes 4, swaps it under the return address,
        // and returns to 2.
        let code = [5, op(I::Call), 7, END, 0, 4, op(I::Swap), op(I::Jump)];
        let vm = run_to_stop(&code);
        assert_eq!(vm.stack, vec![4, 7]);
        assert_eq!(vm.error.unwrap().ip, 3);
    }

    #[test]
    fn ifg_branches_on_any_non_zero_value() {
        // 0: cond  1: 4  2: IFG  3: 111  4: 333
        let vm = run(&[-1, TARGET, op(I::Ifg), 111, 333]);
        assert_eq!(vm.stack, vec![333]);
        let vm = run(&[0, TARGET, op(I::Ifg), 111, 333]);
        assert_eq!(vm.stack, vec![111, 333]);
    }

    #[test]
    fn ife_and_ifeg_need_three_operands() {
        assert_eq!(crash_kind(&[1, 4, op(I::Ife)]), VmErrorKind::StackUnderflow);
        assert_eq!(
            crash_kind(&[1, 4, op(I::Ifeg)]),
            VmErrorKind::StackUnderflow
        );
    }

    #[test]
    fn branches_to_bad_destinations_crash_without_changing_the_stack() {
        for code in [
            vec![1, 5000, op(I::If)],
            vec![1, 5000, op(I::Ifg)],
            vec![1, 5000, 0, op(I::Ife)],
            vec![0, 0, -1, op(I::Ifeg)],
            vec![5000, op(I::Call)],
        ] {
            let vm = run_to_stop(&code);
            let error = vm.error.unwrap();
            assert_eq!(error.kind, VmErrorKind::JumpDestination, "{code:?}");
            assert_eq!(
                vm.stack,
                code[..code.len() - 1]
                    .iter()
                    .map(|&v| v as i32)
                    .collect::<Vec<_>>()
            );
        }
        // An untaken branch never looks at its destination.
        assert!(run(&[0, 5000, op(I::If)]).stack.is_empty());
    }

    #[test]
    fn trig_follows_vb_rounding() {
        assert_eq!(run(&[0, 100, op(I::Cos)]).stack, vec![100]);
        // VB's rounded π/180 puts 60° just past 60, so this truncates to 49.
        assert_eq!(run(&[60, 100, op(I::Cos)]).stack, vec![49]);
        assert_eq!(run(&[-30, 100, op(I::Sin)]).stack, vec![-50]);
        assert_eq!(run(&[45, 100, op(I::Tan)]).stack, vec![100]);
        assert_eq!(run(&[90, 100, op(I::Tan)]).stack, vec![0]);
    }

    #[test]
    fn tan_is_clipped_to_19999() {
        // 1000 * tan(89°) is about 57290.
        assert_eq!(run(&[1, 1000, op(I::Tan)]).stack, vec![19999]);
        assert_eq!(run(&[1, -1000, op(I::Tan)]).stack, vec![-19999]);
        // VB's rounded π/180 puts tan(90°) just past the asymptote, so it is
        // hugely negative there.
        assert_eq!(run(&[0, 100, op(I::Tan)]).stack, vec![-19999]);
    }

    #[test]
    fn arctan_gives_compass_headings() {
        for (x, y, heading) in [
            (0, -5, 0),
            (5, 0, 90),
            (0, 5, 180),
            (-5, 0, 270),
            (5, 5, 135),
            (-5, -5, 315),
            (0, 0, 0),
        ] {
            assert_eq!(run(&[x, y, op(I::Arctan)]).stack, vec![heading], "{x} {y}");
        }
    }

    #[test]
    fn arcsin_and_arccos_give_degrees() {
        assert_eq!(run(&[100, 50, op(I::ArcSin)]).stack, vec![30]);
        assert_eq!(run(&[100, -50, op(I::ArcSin)]).stack, vec![-30]);
        assert_eq!(run(&[10, 7, op(I::ArcSin)]).stack, vec![44]);
        assert_eq!(run(&[100, 100, op(I::ArcSin)]).stack, vec![90]);
        assert_eq!(run(&[-100, -100, op(I::ArcSin)]).stack, vec![90]);
        assert_eq!(run(&[100, 50, op(I::ArcCos)]).stack, vec![60]);
        assert_eq!(run(&[100, -50, op(I::ArcCos)]).stack, vec![120]);
        assert_eq!(run(&[100, 0, op(I::ArcCos)]).stack, vec![90]);
        assert_eq!(run(&[100, 100, op(I::ArcCos)]).stack, vec![0]);
    }

    #[test]
    fn arcsin_and_arccos_crash_where_vb_does() {
        // Ratio above 1: VB's Sqr of a negative number.
        assert_eq!(crash_kind(&[50, 100, op(I::ArcSin)]), VmErrorKind::Internal);
        assert_eq!(crash_kind(&[50, 100, op(I::ArcCos)]), VmErrorKind::Internal);
        // Zero hypotenuse, and a ratio of exactly -1, divide by zero.
        let error = crash(&[0, 5, op(I::ArcSin)]);
        assert_eq!(error.kind, VmErrorKind::TrigDivisionByZero);
        assert_eq!(error.to_string(), "Division by zero ARCSIN");
        assert_eq!(
            crash_kind(&[100, -100, op(I::ArcCos)]),
            VmErrorKind::TrigDivisionByZero
        );
    }

    #[test]
    fn dist_takes_two_operands() {
        assert_eq!(run(&[3, 4, op(I::Distance)]).stack, vec![5]);
        assert_eq!(run(&[9, -3, 4, op(I::Distance)]).stack, vec![9, 5]);
        assert_eq!(run(&[1, 1, op(I::Distance)]).stack, vec![1]);
    }

    #[test]
    fn sqrt_truncates_and_rejects_negatives() {
        assert_eq!(run(&[10, op(I::Sqrt)]).stack, vec![3]);
        let error = crash(&[-4, op(I::Sqrt)]);
        assert_eq!(error.kind, VmErrorKind::SquareRootOfNegative);
        assert_eq!(error.to_string(), "Square root of negative number");
    }

    #[test]
    fn drop_on_an_empty_stack_underflows() {
        let error = crash(&[op(I::Drop)]);
        assert_eq!(error.to_string(), "Stack underflow DROP");
    }

    #[test]
    fn dropall_max_and_min() {
        assert!(run(&[1, 2, 3, op(I::DropAll)]).stack.is_empty());
        assert!(run(&[op(I::DropAll)]).stack.is_empty());
        assert_eq!(run(&[3, -8, op(I::Max)]).stack, vec![3]);
        assert_eq!(run(&[3, -8, op(I::Min)]).stack, vec![-8]);
    }

    #[test]
    fn print_leaves_its_value_on_the_stack() {
        let vm = run(&[42, op(I::Print)]);
        assert_eq!(vm.stack, vec![42]);
        assert_eq!(vm.action.print_text.as_deref(), Some("42"));
        assert_eq!(crash_kind(&[op(I::Print)]), VmErrorKind::StackUnderflow);
    }

    #[test]
    fn beep_is_its_own_action() {
        let vm = run(&[op(I::Beep)]);
        assert!(vm.action.beep);
        assert_eq!(vm.action.play_sound, None);
    }

    #[test]
    fn vector_holds_101_entries() {
        // 7 0 VSTORE  9 100 VSTORE  0 VRECALL  100 VRECALL
        let vm = run(&[
            7,
            0,
            op(I::VStore),
            9,
            100,
            op(I::VStore),
            0,
            op(I::VRecall),
            100,
            op(I::VRecall),
        ]);
        assert_eq!(vm.stack, vec![7, 9]);
    }

    #[test]
    fn vector_ignores_out_of_range_indices() {
        let vm = run(&[
            5,
            101,
            op(I::VStore),
            5,
            -1,
            op(I::VStore),
            101,
            op(I::VRecall),
            -1,
            op(I::VRecall),
        ]);
        assert_eq!(vm.stack, vec![0, 0]);
        assert_eq!(vm.vector, [0; 101]);
    }

    #[test]
    fn debug_is_a_breakpoint_only_while_debugging() {
        // DEBUG 1 2
        let mut vm = vm_with(&[op(I::Debug), 1, 2]);
        vm.run_chronon(50, &mut Registers::default());
        assert!(vm.action.debug_requested);
        assert!(!vm.action.breakpoint);
        assert_eq!(vm.stack, vec![1, 2]);

        let mut vm = vm_with(&[op(I::Debug), 1, 2]);
        vm.debugging = true;
        let run = vm.run_chronon(50, &mut Registers::default());
        assert!(vm.action.breakpoint);
        assert_eq!(
            run,
            ChrononRun {
                executed: 1,
                charged: 0
            }
        );
        assert_eq!(vm.ip, 1);
    }

    #[test]
    fn inton_and_intoff_toggle_interrupts() {
        let mut vm = vm_with(&[op(I::IntOn), op(I::IntOff), op(I::IntOn), 1]);
        assert!(!vm.interrupts.enabled);
        vm.step_instruction(&mut Registers::default());
        assert!(vm.interrupts.enabled);
        vm.step_instruction(&mut Registers::default());
        assert!(!vm.interrupts.enabled);
    }

    #[test]
    fn inton_runs_a_queued_interrupt() {
        // 0: INTON  1: 111  2: (handler) 222
        let mut vm = vm_with(&[op(I::IntOn), 111, 222]);
        vm.interrupts.queue = vec![queued(2)];
        vm.step_instruction(&mut Registers::default());
        assert_eq!(vm.ip, 2);
        assert_eq!(vm.stack, vec![1]);
        assert!(!vm.interrupts.enabled);
        assert!(vm.interrupts.queue.is_empty());
    }

    #[test]
    fn rti_returns_or_chains_to_the_next_interrupt() {
        // 0: 3  1: RTI  2: 111  3: 222
        let mut vm = vm_with(&[3, op(I::Rti), 111, 222]);
        vm.run_chronon(2, &mut Registers::default());
        assert_eq!(vm.ip, 3);
        assert!(vm.stack.is_empty());
        assert!(vm.interrupts.enabled);

        // With another interrupt queued, RTI goes to its handler and keeps
        // the return address for it.
        let mut vm = vm_with(&[3, op(I::Rti), 111, 222]);
        vm.interrupts.queue = vec![queued(2)];
        vm.run_chronon(2, &mut Registers::default());
        assert_eq!(vm.ip, 2);
        assert_eq!(vm.stack, vec![3]);
        assert!(!vm.interrupts.enabled);

        assert_eq!(crash_kind(&[op(I::Rti)]), VmErrorKind::StackUnderflow);
        assert_eq!(
            crash_kind(&[5000, op(I::Rti)]),
            VmErrorKind::JumpDestination
        );
    }

    #[test]
    fn flushint_empties_the_queue() {
        let mut vm = vm_with(&[op(I::FlushInt), 1]);
        vm.interrupts.queue = vec![queued(1), queued(2), queued(3)];
        vm.step_instruction(&mut Registers::default());
        assert!(vm.interrupts.queue.is_empty());
    }

    #[test]
    fn errors_record_the_failing_instruction() {
        // 0: 1  1: 2  2: SQRT ok  3: -1  4: SQRT crash
        let error = crash(&[1, 2, op(I::Sqrt), -1, op(I::Sqrt)]);
        assert_eq!(error.ip, 4);
        assert_eq!(error.opcode, op(I::Sqrt));
    }

    #[test]
    fn stack_overflow_names_the_instruction() {
        let mut code = vec![1; 100];
        code.push(op(I::Dup));
        let error = crash(&code);
        assert_eq!(error.to_string(), "Stack overflow DUP");
        assert_eq!(error.ip, 100);
    }

    #[test]
    fn reset_clears_battle_state_but_keeps_code() {
        let mut vm = vm_with(&[1, 2, 3, 0, op(I::VStore)]);
        vm.run_chronon(50, &mut Registers::default());
        vm.interrupts.enabled = true;
        vm.reset();
        assert_eq!(vm.code.len(), 5);
        assert!(vm.stack.is_empty() && vm.error.is_none() && !vm.interrupts.enabled);
        assert_eq!(vm.vector[0], 0);
        assert_eq!(vm.ip, 0);
    }

    #[test]
    fn names_match_vb() {
        assert_eq!(opcode_name(20007), "!");
        assert_eq!(opcode_name(20139), "DIST");
        assert_eq!(opcode_name(20127), "ICON2");
        assert_eq!(opcode_name(20152), "SND9");
        assert_eq!(opcode_name(20300), "A'");
        assert_eq!(opcode_name(20331), "SPEEDX'");
        assert_eq!(opcode_name(20368), "MEGANUKE'");
        assert_eq!(opcode_name(20159), "DROPALL");
        assert_eq!(opcode_name(-12), "-12");
    }

    // ---- Registers: STORE / RECALL dispatch ----

    fn reg(r: Register) -> i16 {
        r.to_magic()
    }

    /// Runs `code` with the given registers until it stops.
    fn run_with(code: &[i16], regs: &mut Registers) -> Vm {
        let mut vm = vm_with(code);
        vm.code.push(END);
        while vm.step_instruction(regs) {}
        vm
    }

    #[test]
    fn all_26_variables_are_separate() {
        let mut code = Vec::new();
        for (i, magic) in (20300..=20325).enumerate() {
            if magic == 20323 || magic == 20324 {
                continue; // X' and Y'
            }
            code.extend([i as i16, magic, op(I::Store)]);
        }
        code.extend([
            20300,
            op(I::Recall),
            20322,
            op(I::Recall),
            20325,
            op(I::Recall),
        ]);
        let vm = run(&code);
        // A = 0, W = 22, Z = 25.
        assert_eq!(vm.stack, vec![0, 22, 25]);
    }

    #[test]
    fn store_and_recall_reach_the_robot() {
        let mut regs = Registers {
            energy: 100,
            max_energy: 100,
            ..Registers::default()
        };
        // 90 AIM' STORE  20 SHIELD' STORE  AIM' RECALL  ENERGY' RECALL
        let code = [
            90,
            reg(Register::Aim),
            op(I::Store),
            20,
            reg(Register::Shield),
            op(I::Store),
            reg(Register::Aim),
            op(I::Recall),
            reg(Register::Energy),
            op(I::Recall),
        ];
        let vm = run_with(&code, &mut regs);
        assert_eq!(vm.error.unwrap().kind, VmErrorKind::EndOfCode);
        assert_eq!(vm.stack, vec![90, 80]);
        assert_eq!((regs.aim, regs.shield), (90, 20));
    }

    #[test]
    fn storing_to_a_read_only_register_is_illegal() {
        for r in [
            Register::X,
            Register::Y,
            Register::Energy,
            Register::Damage,
            Register::Range,
            Register::Chronon,
            Register::Top,
        ] {
            let error = crash(&[5, reg(r), op(I::Store)]);
            assert_eq!(
                error.kind,
                VmErrorKind::IllegalStore(i32::from(reg(r))),
                "{r:?}"
            );
            assert_eq!(
                error.to_string(),
                format!("Illegal 'STORE' parameter {}", r.name())
            );
        }
        // A plain number is not a register either.
        let error = crash(&[5, 12, op(I::Store)]);
        assert_eq!(error.to_string(), "Illegal 'STORE' parameter 12");
    }

    #[test]
    fn failed_store_leaves_the_stack_alone() {
        let vm = run_to_stop(&[5, reg(Register::X), op(I::Store)]);
        assert_eq!(vm.stack, vec![5, i32::from(reg(Register::X))]);
        assert_eq!(
            crash_kind(&[reg(Register::Aim), op(I::Store)]),
            VmErrorKind::StackUnderflow
        );
    }

    #[test]
    fn recalling_a_write_only_register_is_an_error() {
        for r in [
            Register::Fire,
            Register::Missile,
            Register::MoveX,
            Register::Left,
            Register::Bot,
        ] {
            let error = crash(&[reg(r), op(I::Recall)]);
            assert_eq!(error.kind, VmErrorKind::VariableNotProvided, "{r:?}");
            assert_eq!(error.to_string(), "Variable not provided RECALL");
        }
        assert_eq!(
            crash_kind(&[7, op(I::Recall)]),
            VmErrorKind::VariableNotProvided
        );
        assert_eq!(crash_kind(&[op(I::Recall)]), VmErrorKind::StackUnderflow);
    }

    #[test]
    fn register_errors_from_the_robot_crash_the_vm() {
        let error = crash(&[0, reg(Register::Channel), op(I::Store)]);
        assert_eq!(error.kind, VmErrorKind::InvalidChannel);
        assert_eq!(
            error.to_string(),
            "Invalid channel (Channels ranges from 1 to 10)"
        );
        let error = crash(&[reg(Register::Radar), op(I::Recall)]);
        assert_eq!(error.to_string(), "RADAR' is not implemented yet");
    }

    #[test]
    fn read_and_write_lists_match_vb() {
        // From the STORE and RECALL cases in Combat().
        let writable = [
            "AIM'",
            "SPEEDX'",
            "SPEEDY'",
            "MISSILE'",
            "FIRE'",
            "SHIELD'",
            "STUNNER'",
            "MOVEX'",
            "MOVEY'",
            "HELLBORE'",
            "LOOK'",
            "BULLET'",
            "NUKE'",
            "MEGANUKE'",
            "MINE'",
            "LASER'",
            "DRONE'",
            "SCAN'",
            "HISTORY'",
            "SIGNAL'",
            "CHANNEL'",
        ];
        let readable = [
            "RANGE'",
            "AIM'",
            "X'",
            "Y'",
            "RADAR'",
            "SPEEDX'",
            "SPEEDY'",
            "ENERGY'",
            "SHIELD'",
            "LOOK'",
            "DOPPLER'",
            "NEAREST'",
            "ROBOTS'",
            "CHRONON'",
            "COLLISION'",
            "PROBE'",
            "WALL'",
            "DAMAGE'",
            "RANDOM'",
            "SCAN'",
            "ID'",
            "HISTORY'",
            "KILLS'",
            "SIGNAL'",
            "FRIEND'",
            "CHANNEL'",
            "TEAMMATES'",
        ];
        for magic in 20300..=20368 {
            let Some(r) = Register::from_magic(magic) else {
                continue;
            };
            let name = r.name();
            let var = matches!(r, Register::Var(_));
            assert_eq!(
                r.is_writable(),
                var || writable.contains(&name.as_str()),
                "{name}"
            );
            assert_eq!(
                r.is_readable(),
                var || readable.contains(&name.as_str()),
                "{name}"
            );
        }
    }

    // ---- Interrupts ----

    /// Registers plus a stub arena for the interrupt checks.
    #[derive(Default)]
    struct TestIo {
        regs: Registers,
        wall: bool,
        collision: bool,
        radar: Option<i32>,
        range: Option<i32>,
    }

    impl RobotIo for TestIo {
        fn recall(&mut self, reg: Register) -> Result<i32, VmErrorKind> {
            self.regs.recall(reg)
        }
        fn store(&mut self, reg: Register, value: i32) -> Result<(), VmErrorKind> {
            self.regs.store(reg, value)
        }
        fn set_selector(&mut self, reg: Register, value: i32) {
            self.regs.set_selector(reg, value)
        }
        fn in_wall(&mut self) -> bool {
            self.wall
        }
        fn in_collision(&mut self) -> bool {
            self.collision
        }
        fn radar_distance(&mut self) -> Option<i32> {
            self.radar
        }
        fn range_distance(&mut self) -> Option<i32> {
            self.range
        }
    }

    fn io() -> TestIo {
        TestIo {
            regs: Registers {
                energy: 100,
                max_energy: 100,
                damage: 100,
                shield: 50,
                x: 150,
                y: 150,
                ..Registers::default()
            },
            ..TestIo::default()
        }
    }

    #[test]
    fn setint_installs_and_removes_handlers() {
        let mut vm = vm_with(&[
            7,
            reg(Register::Collision),
            op(I::SetInt),
            -1,
            reg(Register::Radar),
            op(I::SetInt),
            1,
        ]);
        vm.run_chronon(3, &mut io());
        assert_eq!(vm.interrupts.handler(Interrupt::Collision), Some(7));
        assert_eq!(vm.interrupts.handler(Interrupt::Radar), None);
        assert!(vm.stack.is_empty());
    }

    #[test]
    fn setint_rejects_bad_handlers_and_registers() {
        assert_eq!(
            crash_kind(&[5000, reg(Register::Wall), op(I::SetInt)]),
            VmErrorKind::JumpDestination
        );
        assert_eq!(
            crash_kind(&[-2, reg(Register::Wall), op(I::SetInt)]),
            VmErrorKind::JumpDestination
        );
        let error = crash(&[5, reg(Register::Aim), op(I::SetInt)]);
        assert_eq!(
            error.kind,
            VmErrorKind::IllegalSetint(i32::from(reg(Register::Aim)))
        );
        assert_eq!(error.to_string(), "Illegal 'SETINT' parameter AIM'");
        // PROBE and HISTORY take a parameter but have no interrupt.
        assert_eq!(
            crash_kind(&[5, reg(Register::Probe), op(I::SetInt)]),
            VmErrorKind::IllegalSetint(i32::from(reg(Register::Probe)))
        );
        assert_eq!(crash_kind(&[5, op(I::SetInt)]), VmErrorKind::StackUnderflow);
    }

    #[test]
    fn setparam_sets_interrupt_parameters() {
        let mut vm = vm_with(&[
            100,
            reg(Register::Top),
            op(I::SetParam),
            300,
            reg(Register::Radar),
            op(I::SetParam),
            1,
        ]);
        vm.run_chronon(6, &mut io());
        assert_eq!(vm.interrupts.param(Interrupt::Top), 100);
        assert_eq!(vm.interrupts.param(Interrupt::Radar), 300);
    }

    #[test]
    fn setparam_caps_damage_at_current_damage() {
        let mut io = io();
        io.regs.damage = 40;
        let mut vm = vm_with(&[
            90,
            reg(Register::Damage),
            op(I::SetParam),
            30,
            reg(Register::Damage),
            op(I::SetParam),
            1,
        ]);
        vm.run_chronon(3, &mut io);
        assert_eq!(vm.interrupts.param(Interrupt::Damage), 40);
        vm.run_chronon(3, &mut io);
        assert_eq!(vm.interrupts.param(Interrupt::Damage), 30);
    }

    #[test]
    fn setparam_chooses_history_and_probe_entries() {
        let mut io = io();
        io.regs.history[7] = 70;
        // 7 HISTORY' SETPARAM  ENERGY' PROBE' SETPARAM  HISTORY' RECALL
        let code = [
            7,
            reg(Register::History),
            op(I::SetParam),
            reg(Register::Energy),
            reg(Register::Probe),
            op(I::SetParam),
            reg(Register::History),
            op(I::Recall),
            1,
        ];
        let mut vm = vm_with(&code);
        vm.run_chronon(8, &mut io);
        assert_eq!(vm.stack, vec![70]);
        assert_eq!(io.regs.probe, Register::Energy);
    }

    #[test]
    fn setparam_rejects_registers_without_a_parameter() {
        for r in [Register::Wall, Register::Collision, Register::Aim] {
            let error = crash(&[5, reg(r), op(I::SetParam)]);
            assert_eq!(
                error.kind,
                VmErrorKind::IllegalSetparam(i32::from(reg(r))),
                "{r:?}"
            );
            assert_eq!(
                error.to_string(),
                format!("Illegal 'SETPARAM' parameter {}", r.name())
            );
        }
    }

    /// 0: handler SETINT for `r`  3: INTON  4: 1  5: 0 JUMP back to 4
    /// ... 10: the handler pushes 99 and SYNCs.
    fn handler_program(r: Register) -> Vm {
        let mut code = vec![10, reg(r), op(I::SetInt), op(I::IntOn), 1, 4, op(I::Jump)];
        code.resize(10, op(I::Nop));
        code.extend([99, op(I::Sync)]);
        vm_with(&code)
    }

    #[test]
    fn queued_interrupt_runs_at_the_start_of_the_next_chronon() {
        let mut io = io();
        let mut vm = handler_program(Register::Collision);
        // Chronon 1: install, enable, loop.
        vm.run_chronon(5, &mut io);
        assert_eq!(vm.stack, vec![1]);
        assert_eq!(vm.ip, 5);
        // Chronon 2: a collision. The handler runs before anything else,
        // with the return address (5) on the stack.
        io.collision = true;
        let run = vm.run_chronon(5, &mut io);
        assert_eq!(vm.stack, vec![1, 5, 99]);
        assert_eq!(run.charged, 2);
        assert!(!vm.interrupts.enabled);
        assert!(vm.interrupts.queue.is_empty());
    }

    #[test]
    fn interrupts_wait_in_the_queue_while_disabled() {
        let mut io = io();
        // 0: 10 COLLISION' SETINT  3: 1  4: 3 JUMP  ... 10: 99 SYNC
        let mut code = vec![
            10,
            reg(Register::Collision),
            op(I::SetInt),
            1,
            3,
            op(I::Jump),
        ];
        code.resize(10, op(I::Nop));
        code.extend([99, op(I::Sync)]);
        let mut vm = vm_with(&code);
        vm.run_chronon(3, &mut io);
        io.collision = true;
        vm.run_chronon(3, &mut io);
        assert_eq!(vm.interrupts.queue.len(), 1);
        assert!(!vm.stack.contains(&99));
        // INTON runs it straight away.
        vm.code[3] = op(I::IntOn);
        vm.ip = 3;
        vm.step_instruction(&mut io);
        assert_eq!(vm.ip, 10);
        assert_eq!(vm.stack.last(), Some(&4));
    }

    #[test]
    fn rti_returns_from_a_handler() {
        let mut io = io();
        // 0: 10 CHRONON' SETINT  3: INTON  4: 1  5: 4 JUMP  ... 10: 99 DROP RTI
        let mut code = vec![
            10,
            reg(Register::Chronon),
            op(I::SetInt),
            op(I::IntOn),
            1,
            4,
            op(I::Jump),
        ];
        code.resize(10, op(I::Nop));
        code.extend([99, op(I::Drop), op(I::Rti)]);
        let mut vm = vm_with(&code);
        vm.run_chronon(5, &mut io); // 10 CHRONON' SETINT INTON 1
        io.regs.start_chronon(1);
        // CHRONON fires (param 0 <= 1): 99 DROP RTI, back to 5.
        vm.run_chronon(3, &mut io);
        assert_eq!(vm.stack, vec![1]);
        assert_eq!(vm.ip, 5);
        assert!(vm.interrupts.enabled);
    }

    #[test]
    fn radar_range_and_chronon_fire_in_that_order() {
        let cases: [(Option<i32>, Option<i32>, i32); 3] = [
            (Some(50), Some(50), 20),
            (None, Some(50), 30),
            (None, None, 40),
        ];
        for (radar, range, handler) in cases {
            let mut vm = vm_with(&[op(I::IntOn), 1, 1, op(I::Jump)]);
            vm.code.resize(50, op(I::Sync));
            vm.interrupts.set_handler(Interrupt::Radar, 20, 0);
            vm.interrupts.set_handler(Interrupt::Range, 30, 0);
            vm.interrupts.set_handler(Interrupt::Chronon, 40, 0);
            let mut io = io();
            vm.run_chronon(1, &mut io);
            io.radar = radar;
            io.range = range;
            vm.begin_chronon(&mut io);
            assert_eq!(vm.ip, handler as usize, "{radar:?} {range:?}");
        }
    }

    #[test]
    fn queued_interrupts_beat_radar() {
        let mut vm = vm_with(&[op(I::IntOn), 1, 1, op(I::Jump)]);
        vm.code.resize(50, op(I::Sync));
        vm.interrupts.set_handler(Interrupt::Radar, 20, 0);
        vm.interrupts.set_handler(Interrupt::Wall, 30, 0);
        let mut io = io();
        vm.run_chronon(1, &mut io);
        io.radar = Some(10);
        io.wall = true;
        vm.begin_chronon(&mut io);
        assert_eq!(vm.ip, 30);
    }

    #[test]
    fn storing_aim_can_fire_range_mid_chronon() {
        // 0: INTON  1: 90 AIM' STORE  4: 111  ... 20: 99 SYNC
        let mut code = vec![op(I::IntOn), 90, reg(Register::Aim), op(I::Store), 111];
        code.resize(20, op(I::Nop));
        code.extend([99, op(I::Sync)]);
        let mut vm = vm_with(&code);
        vm.interrupts.set_handler(Interrupt::Range, 20, 0);
        let mut io = io();
        io.range = Some(100);
        vm.run_chronon(50, &mut io);
        // The STORE took effect, then the handler ran with return address 4.
        assert_eq!(io.regs.aim, 90);
        assert_eq!(vm.stack, vec![4, 99]);
        assert!(!vm.interrupts.enabled);
    }

    #[test]
    fn look_checks_only_range_and_scan_only_radar() {
        for (r, radar, range, fires) in [
            (Register::Look, Some(10), None, false),
            (Register::Look, None, Some(10), true),
            (Register::Scan, None, Some(10), false),
            (Register::Scan, Some(10), None, true),
        ] {
            let mut code = vec![op(I::IntOn), 5, reg(r), op(I::Store), 111, op(I::Sync)];
            code.resize(20, op(I::Nop));
            code.extend([99, op(I::Sync)]);
            let mut vm = vm_with(&code);
            vm.interrupts.set_handler(Interrupt::Radar, 20, 0);
            vm.interrupts.set_handler(Interrupt::Range, 20, 0);
            let mut io = io();
            io.radar = radar;
            io.range = range;
            vm.run_chronon(50, &mut io);
            assert_eq!(vm.stack.contains(&99), fires, "{r:?} {radar:?} {range:?}");
        }
    }

    #[test]
    fn mid_chronon_checks_need_interrupts_enabled() {
        let mut vm = vm_with(&[90, reg(Register::Aim), op(I::Store), 111, op(I::Sync)]);
        vm.interrupts.set_handler(Interrupt::Range, 0, 0);
        let mut io = io();
        io.range = Some(1);
        vm.run_chronon(50, &mut io);
        assert_eq!(vm.stack, vec![111]);
    }

    #[test]
    fn interrupt_entry_can_overflow_the_stack() {
        let mut vm = vm_with(&[op(I::IntOn), 1, 1, op(I::Jump)]);
        vm.interrupts.set_handler(Interrupt::Chronon, 0, 0);
        let mut io = io();
        vm.run_chronon(1, &mut io);
        vm.stack = vec![0; 100];
        vm.begin_chronon(&mut io);
        assert_eq!(vm.error.unwrap().kind, VmErrorKind::StackOverflow);
    }
}
