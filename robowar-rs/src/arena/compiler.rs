//! The RoboTalk compiler and decompiler, following RoboWar 5's Drafting
//! Board (`DraftingBoard.frm`: `SyntaxCheck`, `Compile`,
//! `SkrivKodenSamtCompilera`, `Inst2MagicNumber`, `CountInst_Click`) and
//! the debugger's `S()` (`MainWindow.frm`).
//!
//! Compiling works the way VB's text pipeline does:
//!
//! 1. `{...}` comments are cut out first, with VB's nesting rule, then `#`
//!    comments to the end of the line. A comment separates tokens.
//! 2. Tabs, `;`, `,` and line breaks are spaces; everything is upper-cased.
//! 3. A bare register name or variable (`AIM`, `A`) becomes `AIM' RECALL`,
//!    and the aliases (`STO`, `COSINE`, `RETURN`, `HELL'`, ...) are renamed.
//! 4. Any token containing `:` defines a label at the next instruction; the
//!    `:`s are dropped from its name. Each label, in order, replaces every
//!    token equal to its name with that instruction number.
//! 5. Numbers (anything VB's `IsNumeric` takes) are stored as they are,
//!    rounded half to even; other tokens become their opcodes; `END` is
//!    appended.

use super::vm::{Instruction, MAX_NUMBER, MIN_NUMBER};

/// A robot's code holds at most this many instructions, `END` included.
pub const INSTRUCTION_LIMIT: usize = 5000;
/// At most this many labels.
pub const LABEL_LIMIT: usize = 400;
/// What VB stores for a token it doesn't know when it compiles without the
/// syntax check (`iUNKOWN`).
pub const UNKNOWN_TOKEN: i16 = -32768;
const END: i16 = 20110;

/// Bytes `start..end` of the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompileErrorKind {
    /// A token that is neither a number, an instruction nor a label.
    UnknownToken(String),
    /// The same label defined twice.
    DuplicateLabel(String),
    /// More `}` than `{`.
    TooManyCloseBraces,
    /// More `{` than `}`.
    CommentNotClosed,
    /// More than [`LABEL_LIMIT`] labels.
    TooManyLabels,
    /// A number outside -32768..=32767. (VB itself stops with an Overflow
    /// error here.)
    Overflow(String),
}

impl std::fmt::Display for CompileErrorKind {
    /// RoboWar 5's messages.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CompileErrorKind::UnknownToken(t) => write!(f, "Unknown token. {t}"),
            CompileErrorKind::DuplicateLabel(_) => write!(f, "Duplic label."),
            CompileErrorKind::TooManyCloseBraces => write!(f, "You have too many }}."),
            CompileErrorKind::CommentNotClosed => write!(f, "Comment not closed."),
            CompileErrorKind::TooManyLabels => write!(
                f,
                "Your robot's code exceedes 400 labels. Please reduce the number of labels."
            ),
            CompileErrorKind::Overflow(t) => write!(f, "Overflow. {t}"),
        }
    }
}

/// A compile error and where in the source it is, for the editor to
/// highlight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileError {
    pub kind: CompileErrorKind,
    pub span: Span,
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.kind.fmt(f)
    }
}

impl std::error::Error for CompileError {}

/// Compiled code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compiled {
    pub code: Vec<i16>,
    /// Where each instruction came from (`END` gets an empty span at the end
    /// of the source).
    pub spans: Vec<Span>,
    /// Whether the code went over [`INSTRUCTION_LIMIT`] and was cut short,
    /// with `END` as the last instruction (VB warns and does the same).
    pub truncated: bool,
}

/// `Inst2MagicNumber`: every token RoboTalk knows, and its opcode.
const OPCODES: &[(&str, i16)] = &[
    ("+", 20000),
    ("-", 20001),
    ("*", 20002),
    ("/", 20003),
    (">", 20004),
    ("<", 20005),
    ("=", 20006),
    ("!", 20007),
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
    ("ICON0", 20125),
    ("ICON1", 20126),
    ("ICON2", 20127),
    ("ICON3", 20128),
    ("ICON4", 20129),
    ("ICON5", 20130),
    ("ICON6", 20131),
    ("ICON7", 20132),
    ("ICON8", 20133),
    ("ICON9", 20134),
    ("PRINT", 20135),
    ("SYNC", 20136),
    ("VSTORE", 20137),
    ("VRECALL", 20138),
    ("DIST", 20139),
    ("IFG", 20140),
    ("IFEG", 20141),
    ("DEBUG", 20142),
    ("SND0", 20143),
    ("SND1", 20144),
    ("SND2", 20145),
    ("SND3", 20146),
    ("SND4", 20147),
    ("SND5", 20148),
    ("SND6", 20149),
    ("SND7", 20150),
    ("SND8", 20151),
    ("SND9", 20152),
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
    ("A'", 20300),
    ("B'", 20301),
    ("C'", 20302),
    ("D'", 20303),
    ("E'", 20304),
    ("F'", 20305),
    ("G'", 20306),
    ("H'", 20307),
    ("I'", 20308),
    ("J'", 20309),
    ("K'", 20310),
    ("L'", 20311),
    ("M'", 20312),
    ("N'", 20313),
    ("O'", 20314),
    ("P'", 20315),
    ("Q'", 20316),
    ("R'", 20317),
    ("S'", 20318),
    ("T'", 20319),
    ("U'", 20320),
    ("V'", 20321),
    ("W'", 20322),
    ("X'", 20323),
    ("Y'", 20324),
    ("Z'", 20325),
    ("FIRE'", 20326),
    ("ENERGY'", 20327),
    ("SHIELD'", 20328),
    ("RANGE'", 20329),
    ("AIM'", 20330),
    ("SPEEDX'", 20331),
    ("SPEEDY'", 20332),
    ("DAMAGE'", 20333),
    ("RANDOM'", 20334),
    ("MISSILE'", 20335),
    ("NUKE'", 20336),
    ("COLLISION'", 20337),
    ("CHANNEL'", 20338),
    ("SIGNAL'", 20339),
    ("MOVEX'", 20340),
    ("MOVEY'", 20341),
    ("RADAR'", 20343),
    ("LOOK'", 20344),
    ("SCAN'", 20345),
    ("CHRONON'", 20346),
    ("HELLBORE'", 20347),
    ("DRONE'", 20348),
    ("MINE'", 20349),
    ("LASER'", 20350),
    ("ROBOTS'", 20352),
    ("FRIEND'", 20353),
    ("BULLET'", 20354),
    ("DOPPLER'", 20355),
    ("STUNNER'", 20356),
    ("TOP'", 20357),
    ("BOT'", 20358),
    ("LEFT'", 20359),
    ("RIGHT'", 20360),
    ("WALL'", 20361),
    ("TEAMMATES'", 20362),
    ("PROBE'", 20363),
    ("HISTORY'", 20364),
    ("ID'", 20365),
    ("KILLS'", 20366),
    ("NEAREST'", 20367),
    ("MEGANUKE'", 20368),
];

/// Names that, written without a quote, mean `NAME' RECALL`.
const RECALLED: &[&str] = &[
    "COLLISION",
    "AIM",
    "FRIEND",
    "DAMAGE",
    "DOPPLER",
    "HISTORY",
    "ID",
    "KILLS",
    "LOOK",
    "RANDOM",
    "RANGE",
    "ROBOTS",
    "SCAN",
    "SHIELD",
    "SPEEDX",
    "SPEEDY",
    "TEAMMATES",
    "WALL",
    "RADAR",
    "SIGNAL",
    "CHANNEL",
    "CHRONON",
    "PROBE",
    "ENERGY",
    "NEAREST",
    "A",
    "B",
    "C",
    "D",
    "E",
    "F",
    "G",
    "H",
    "I",
    "J",
    "K",
    "L",
    "M",
    "N",
    "O",
    "P",
    "Q",
    "R",
    "S",
    "T",
    "U",
    "V",
    "W",
    "X",
    "Y",
    "Z",
];

/// Other spellings VB accepts.
const ALIASES: &[(&str, &str)] = &[
    ("STO", "STORE"),
    ("BOTTOM'", "BOT'"),
    ("COSINE", "COS"),
    ("DEBUGGER", "DEBUG"),
    ("TANGENT", "TAN"),
    ("SINE", "SIN"),
    ("EOR", "XOR"),
    ("RETURN", "JUMP"),
    ("HELL'", "HELLBORE'"),
];

/// The opcode for an instruction name (`Inst2MagicNumber`).
pub fn opcode(name: &str) -> Option<i16> {
    OPCODES.iter().find(|(n, _)| *n == name).map(|&(_, v)| v)
}

/// A token as it comes out of the comment and delimiter passes: upper-cased,
/// with its place in the source.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Token {
    text: String,
    span: Span,
}

/// Steps 1 and 2: the source's tokens.
fn tokenize(source: &str) -> Vec<Token> {
    let kept = strip_braces(source);
    let kept = strip_hash_comments(&kept);
    let mut tokens = Vec::new();
    let mut current: Option<Token> = None;
    for item in kept {
        match item {
            Some((pos, c)) if !matches!(c, ' ' | '\t' | ';' | ',' | '\r' | '\n') => {
                let t = current.get_or_insert_with(|| Token {
                    text: String::new(),
                    span: Span {
                        start: pos,
                        end: pos,
                    },
                });
                t.text.extend(c.to_uppercase());
                t.span.end = pos + c.len_utf8();
            }
            _ => tokens.extend(current.take()),
        }
    }
    tokens.extend(current);
    tokens
}

/// The characters outside `{}` comments, with their byte positions; `None`
/// marks a comment (which separates tokens).
///
/// VB splits the text at each `}`. A piece is kept up to its first `{`; a
/// piece with k `{`s makes the next k − 1 pieces part of the comment too.
/// `{`s inside those pieces don't count, so `{a{b} c{d} e}` leaves `e`.
fn strip_braces(source: &str) -> Vec<Option<(usize, char)>> {
    let mut out = Vec::with_capacity(source.len());
    let mut skip = 0usize;
    let mut piece_start = 0;
    let mut pieces: Vec<(usize, &str)> = Vec::new();
    for (i, c) in source.char_indices() {
        if c == '}' {
            pieces.push((piece_start, &source[piece_start..i]));
            piece_start = i + 1;
        }
    }
    pieces.push((piece_start, &source[piece_start..]));
    for (start, piece) in pieces {
        out.push(None);
        if skip > 0 {
            skip -= 1;
            continue;
        }
        let opens = piece.matches('{').count();
        let kept = piece.find('{').map_or(piece, |i| &piece[..i]);
        out.extend(kept.char_indices().map(|(i, c)| Some((start + i, c))));
        skip = opens.saturating_sub(1);
    }
    out
}

/// Drops `#` comments from what is left: from `#` to the end of its line.
/// The line break stays as a separator. (VB drops it as well, but its
/// editor ends lines with CR LF, which leaves one behind.)
fn strip_hash_comments(kept: &[Option<(usize, char)>]) -> Vec<Option<(usize, char)>> {
    let mut out = Vec::with_capacity(kept.len());
    let mut in_comment = false;
    for &item in kept {
        match item {
            Some((_, '#')) => in_comment = true,
            Some((_, '\r' | '\n')) => {
                in_comment = false;
                out.push(None);
            }
            _ if in_comment => {}
            other => out.push(other),
        }
    }
    out
}

/// `SyntaxCheck`: unbalanced braces and duplicate labels.
///
/// Like VB, braces are counted everywhere, even after a `#`, and only the
/// totals matter. Duplicate labels are looked for outside comments, by
/// name.
pub fn syntax_check(source: &str) -> Result<(), CompileError> {
    let at = |i: usize| Span {
        start: i,
        end: i + 1,
    };
    let opens: Vec<usize> = source.match_indices('{').map(|(i, _)| i).collect();
    let closes: Vec<usize> = source.match_indices('}').map(|(i, _)| i).collect();
    if closes.len() > opens.len() {
        return Err(CompileError {
            kind: CompileErrorKind::TooManyCloseBraces,
            span: at(*closes.last().unwrap()),
        });
    }
    if opens.len() > closes.len() {
        return Err(CompileError {
            kind: CompileErrorKind::CommentNotClosed,
            span: at(*opens.last().unwrap()),
        });
    }
    let mut seen: Vec<String> = Vec::new();
    for t in tokenize(source) {
        if t.text.contains(':') {
            let name = t.text.replace(':', "");
            if seen.contains(&name) {
                return Err(CompileError {
                    kind: CompileErrorKind::DuplicateLabel(name),
                    span: t.span,
                });
            }
            seen.push(name);
        }
    }
    Ok(())
}

/// Compiles RoboTalk the way the Drafting Board's Compile button does: the
/// syntax check first, and an unknown token is an error.
pub fn compile(source: &str) -> Result<Compiled, CompileError> {
    syntax_check(source)?;
    compile_with(source, true)
}

/// Compiles without the syntax check, the way VB auto-compiles a robot when
/// the Drafting Board closes: an unknown token becomes [`UNKNOWN_TOKEN`].
pub fn compile_unchecked(source: &str) -> Result<Compiled, CompileError> {
    compile_with(source, false)
}

/// What the Drafting Board's syntax colouring marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Highlight {
    /// `{...}` and `#` comments, by the compiler's own rules.
    Comment,
    /// Label definitions (tokens with a `:`).
    Label,
}

/// The parts of `source` to colour, in order (VB colours comments and
/// labels; everything else stays black).
pub fn highlights(source: &str) -> Vec<(Span, Highlight)> {
    let kept = strip_hash_comments(&strip_braces(source));
    let mut is_code = vec![false; source.len()];
    for (pos, c) in kept.iter().flatten() {
        is_code[*pos..*pos + c.len_utf8()].fill(true);
    }
    let mut out: Vec<(Span, Highlight)> = Vec::new();
    for (i, c) in source.char_indices() {
        if is_code[i] || c.is_whitespace() {
            continue;
        }
        let end = i + c.len_utf8();
        match out.last_mut() {
            // Join with the previous comment if only whitespace is between.
            Some((span, Highlight::Comment))
                if source[span.end..i].chars().all(char::is_whitespace) =>
            {
                span.end = end
            }
            _ => out.push((Span { start: i, end }, Highlight::Comment)),
        }
    }
    out.extend(
        tokenize(source)
            .into_iter()
            .filter(|t| t.text.contains(':'))
            .map(|t| (t.span, Highlight::Label)),
    );
    out.sort_by_key(|(span, _)| span.start);
    out
}

/// Where instruction `n` of the compiled robot comes from in `source`
/// (the Drafting Board's Find Instruction, VB's `SearchInst`). Both
/// instructions of a recalled variable point at its name. `None` if the
/// source doesn't compile or has fewer instructions; the final `END` has an
/// empty span at the end of the text.
pub fn instruction_span(source: &str, n: usize) -> Option<Span> {
    compile_unchecked(source).ok()?.spans.get(n).copied()
}

fn compile_with(source: &str, strict: bool) -> Result<Compiled, CompileError> {
    // Step 3: recalls and aliases.
    let mut entries: Vec<Token> = Vec::new();
    for t in tokenize(source) {
        if RECALLED.contains(&t.text.as_str()) {
            entries.push(Token {
                text: format!("{}'", t.text),
                span: t.span,
            });
            entries.push(Token {
                text: "RECALL".into(),
                span: t.span,
            });
        } else {
            let text = ALIASES
                .iter()
                .find(|(alias, _)| *alias == t.text)
                .map_or(t.text, |(_, name)| name.to_string());
            entries.push(Token { text, ..t });
        }
    }

    // Step 4: labels.
    let mut labels: Vec<(String, usize)> = Vec::new();
    let mut code_tokens: Vec<Token> = Vec::with_capacity(entries.len());
    for t in entries {
        if t.text.contains(':') {
            if labels.len() == LABEL_LIMIT {
                return Err(CompileError {
                    kind: CompileErrorKind::TooManyLabels,
                    span: t.span,
                });
            }
            labels.push((t.text.replace(':', ""), code_tokens.len()));
        } else {
            code_tokens.push(t);
        }
    }
    for (name, at) in &labels {
        let number = at.to_string();
        for t in code_tokens.iter_mut().filter(|t| t.text == *name) {
            t.text = number.clone();
        }
    }

    // Step 5: numbers and opcodes.
    let mut code = Vec::with_capacity(code_tokens.len() + 1);
    let mut spans = Vec::with_capacity(code_tokens.len() + 1);
    for t in &code_tokens {
        let value = match vb_number(&t.text) {
            Some(Ok(n)) => n,
            Some(Err(())) => {
                return Err(CompileError {
                    kind: CompileErrorKind::Overflow(t.text.clone()),
                    span: t.span,
                });
            }
            None => match opcode(&t.text) {
                Some(op) => op,
                None if strict => {
                    return Err(CompileError {
                        kind: CompileErrorKind::UnknownToken(t.text.clone()),
                        span: t.span,
                    });
                }
                None => UNKNOWN_TOKEN,
            },
        };
        code.push(value);
        spans.push(t.span);
    }
    code.push(END);
    spans.push(Span {
        start: source.len(),
        end: source.len(),
    });
    let truncated = code.len() > INSTRUCTION_LIMIT;
    if truncated {
        code.truncate(INSTRUCTION_LIMIT);
        spans.truncate(INSTRUCTION_LIMIT);
        code[INSTRUCTION_LIMIT - 1] = END;
    }
    Ok(Compiled {
        code,
        spans,
        truncated,
    })
}

/// VB's `IsNumeric` followed by `CInt`: `None` if it isn't a number,
/// `Some(Err)` if it doesn't fit in an Integer.
///
/// Accepts an optional sign, then digits with an optional fraction and
/// exponent (`E` or `D`), or `&H` hex / `&O` octal. Fractions round half to
/// even.
fn vb_number(text: &str) -> Option<Result<i16, ()>> {
    let (negative, body) = match text.as_bytes().first()? {
        b'-' => (true, &text[1..]),
        b'+' => (false, &text[1..]),
        _ => (false, text),
    };
    let fit = |v: f64| {
        let v = if negative { -v } else { v };
        let r = v.round_ties_even();
        if (-32768.0..=32767.0).contains(&r) {
            Ok(r as i16)
        } else {
            Err(())
        }
    };
    if let Some(digits) = body.strip_prefix("&H").or_else(|| body.strip_prefix("&O")) {
        let radix = if body.starts_with("&H") { 16 } else { 8 };
        if digits.is_empty() || negative {
            return None;
        }
        let v = u32::from_str_radix(digits, radix).ok()?;
        // Up to 16 bits read as an Integer's bit pattern, as VB does.
        let v = if v <= 0xFFFF {
            f64::from(v as u16 as i16)
        } else {
            f64::from(v)
        };
        return Some(fit(v));
    }
    let bytes = body.as_bytes();
    let mut i = 0;
    let digits = |i: &mut usize| {
        let s = *i;
        while *i < bytes.len() && bytes[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - s
    };
    let whole = digits(&mut i);
    let mut frac = 0;
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        frac = digits(&mut i);
    }
    if whole + frac == 0 {
        return None;
    }
    if i < bytes.len() && matches!(bytes[i], b'E' | b'D') {
        i += 1;
        if i < bytes.len() && matches!(bytes[i], b'+' | b'-') {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return None;
        }
    }
    if i != bytes.len() {
        return None;
    }
    let v: f64 = body.replace('D', "E").parse().ok()?;
    Some(fit(v))
}

/// The instructions in a selection, as `CountInst_Click` counts them: a
/// bare register name counts as two (it compiles to `NAME' RECALL`);
/// labels and the zero-time instructions (ICONx, SNDx, BEEP, DEBUG) don't
/// count.
pub fn count_instructions(selection: &str) -> usize {
    tokenize(selection)
        .iter()
        .map(|t| {
            let numbered = |prefix: &str| {
                t.text
                    .strip_prefix(prefix)
                    .is_some_and(|d| d.len() == 1 && d.as_bytes()[0].is_ascii_digit())
            };
            let zero_time = matches!(t.text.as_str(), "BEEP" | "DEBUG" | "DEBUGGER")
                || numbered("ICON")
                || numbered("SND");
            if t.text.contains(':') || zero_time {
                0
            } else if RECALLED.contains(&t.text.as_str()) {
                2
            } else {
                1
            }
        })
        .sum()
}

/// One instruction as the debugger shows it (`S()`): a number from -19999
/// to 19999 as itself, an opcode by name, anything else as `????`.
pub fn decompile_op(value: i16) -> String {
    if (MIN_NUMBER..=MAX_NUMBER).contains(&value) {
        value.to_string()
    } else {
        Instruction::from_magic(value).map_or_else(|| "????".into(), |i| i.name())
    }
}

/// A listing of compiled code, one instruction per line, numbered like the
/// Drafting Board's machine-code view (`12:   STORE`).
pub fn listing(code: &[i16]) -> String {
    code.iter()
        .enumerate()
        .map(|(i, &v)| format!("{i}:   {}\n", decompile_op(v)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(source: &str) -> Vec<i16> {
        compile(source).unwrap().code
    }

    fn names(source: &str) -> Vec<String> {
        code(source).into_iter().map(decompile_op).collect()
    }

    fn err(source: &str) -> CompileErrorKind {
        compile(source).unwrap_err().kind
    }

    #[test]
    fn every_opcode_name_matches_the_vm() {
        for &(name, op) in OPCODES {
            assert_eq!(decompile_op(op), name, "{op}");
        }
    }

    #[test]
    fn basic_code_ends_with_end() {
        assert_eq!(code(""), vec![END]);
        assert_eq!(names("100 aim' store"), ["100", "AIM'", "STORE", "END"]);
        assert_eq!(names("-5 chs +3"), ["-5", "CHS", "3", "END"]);
    }

    #[test]
    fn bare_registers_and_variables_are_recalled() {
        assert_eq!(
            names("aim a +"),
            ["AIM'", "RECALL", "A'", "RECALL", "+", "END"]
        );
        // Only readable registers: FIRE has no quote-less form.
        assert_eq!(err("fire"), CompileErrorKind::UnknownToken("FIRE".into()));
    }

    #[test]
    fn aliases() {
        assert_eq!(
            names("1 a' sto cosine sine tangent eor debugger return bottom' hell'"),
            [
                "1",
                "A'",
                "STORE",
                "COS",
                "SIN",
                "TAN",
                "XOR",
                "DEBUG",
                "JUMP",
                "BOT'",
                "HELLBORE'",
                "END"
            ]
        );
    }

    #[test]
    fn delimiters_and_comments_separate_tokens() {
        assert_eq!(names("1;2,3\t4\r\n5"), ["1", "2", "3", "4", "5", "END"]);
        assert_eq!(names("1{comment}2 # to the end\n3"), ["1", "2", "3", "END"]);
        // Nested comments.
        assert_eq!(names("1 { a { b } c } 2"), ["1", "2", "END"]);
        // VB doesn't count a `{` inside a part it is already skipping.
        // VB doesn't count a `{` inside a part it is already skipping, so
        // `e` is code here (and, being a variable, is recalled).
        assert_eq!(
            names("{a{b} c{d} e} f"),
            ["E'", "RECALL", "F'", "RECALL", "END"]
        );
    }

    #[test]
    fn braces_come_before_hash_comments() {
        // The `{` in the # comment still opens a comment, which eats the
        // line break, so the # comment runs on to the next line.
        assert_eq!(names("1 # see {note\n} 2\n3"), ["1", "3", "END"]);
    }

    #[test]
    fn labels_number_the_next_instruction() {
        assert_eq!(
            names("start: 1 a' sto loop: start jump"),
            ["1", "A'", "STORE", "0", "JUMP", "END"]
        );
        assert_eq!(
            names("lbl jump lbl: aim"),
            ["2", "JUMP", "AIM'", "RECALL", "END"]
        );
        // Labels are counted after recalls are expanded.
        assert_eq!(names("aim here: here"), ["AIM'", "RECALL", "2", "END"]);
        // A label may be referenced before it's defined, and colons go
        // anywhere in the definition.
        assert_eq!(names("foo jump :foo: nop"), ["2", "JUMP", "NOP", "END"]);
    }

    #[test]
    fn label_names_can_shadow_instructions() {
        // As in VB, every NOP token becomes the label's number.
        assert_eq!(names("nop: nop"), ["0", "END"]);
    }

    #[test]
    fn numbers_as_vb_reads_them() {
        assert_eq!(
            code("1.5 2.5 -0.5 1e2 &H10 &HFFFF &O17 .5"),
            vec![2, 2, 0, 100, 16, -1, 15, 0, END]
        );
        assert_eq!(err("40000"), CompileErrorKind::Overflow("40000".into()));
        // Numbers above 19999 are kept, and run as opcodes.
        assert_eq!(code("20100"), vec![20100, END]);
        assert_eq!(err("1.2.3"), CompileErrorKind::UnknownToken("1.2.3".into()));
    }

    #[test]
    fn errors_point_at_the_source() {
        let e = compile("100 aim' storr").unwrap_err();
        assert_eq!(e.to_string(), "Unknown token. STORR");
        assert_eq!(e.span, Span { start: 9, end: 14 });
        let e = compile("a: 1 a: 2").unwrap_err();
        assert_eq!(
            (e.to_string(), e.span),
            ("Duplic label.".into(), Span { start: 5, end: 7 })
        );
        assert_eq!(err("1 { 2"), CompileErrorKind::CommentNotClosed);
        assert_eq!(err("1 } 2"), CompileErrorKind::TooManyCloseBraces);
    }

    #[test]
    fn unchecked_compiles_keep_going() {
        let c = compile_unchecked("1 bogus { open").unwrap();
        assert_eq!(c.code, vec![1, UNKNOWN_TOKEN, END]);
    }

    #[test]
    fn spans_follow_each_instruction() {
        let c = compile("aim\n5").unwrap();
        assert_eq!(c.spans[0], Span { start: 0, end: 3 });
        assert_eq!(c.spans[1], Span { start: 0, end: 3 });
        assert_eq!(c.spans[2], Span { start: 4, end: 5 });
    }

    #[test]
    fn highlights_comments_and_labels() {
        let src = "{a {b} c} main: 1 # note: x\nloop: {x}jump";
        let marks: Vec<(&str, Highlight)> = highlights(src)
            .into_iter()
            .map(|(s, h)| (&src[s.start..s.end], h))
            .collect();
        assert_eq!(
            marks,
            vec![
                ("{a {b} c}", Highlight::Comment),
                ("main:", Highlight::Label),
                ("# note: x", Highlight::Comment),
                ("loop:", Highlight::Label),
                ("{x}", Highlight::Comment),
            ]
        );
        assert!(highlights("").is_empty());
    }

    #[test]
    fn instruction_span_finds_the_token_behind_an_instruction() {
        let src = "main: aim 5 + aim' store\nmain jump";
        // 0 AIM' 1 RECALL 2 5 3 + 4 AIM' 5 STORE 6 main 7 JUMP 8 END
        let text = |n| instruction_span(src, n).map(|s| &src[s.start..s.end]);
        assert_eq!(text(0), Some("aim"));
        assert_eq!(text(1), Some("aim"));
        assert_eq!(text(2), Some("5"));
        assert_eq!(text(5), Some("store"));
        assert_eq!(text(6), Some("main"));
        assert_eq!(text(7), Some("jump"));
        assert_eq!(text(8), Some(""));
        assert_eq!(text(9), None);
    }

    #[test]
    fn too_many_labels_or_instructions() {
        let many: String = (0..=LABEL_LIMIT).map(|i| format!("l{i}: ")).collect();
        assert_eq!(err(&many), CompileErrorKind::TooManyLabels);
        let long = "nop ".repeat(6000);
        let c = compile(&long).unwrap();
        assert!(c.truncated);
        assert_eq!(c.code.len(), INSTRUCTION_LIMIT);
        assert_eq!(c.code[INSTRUCTION_LIMIT - 1], END);
    }

    #[test]
    fn counting_a_selection() {
        assert_eq!(
            count_instructions("aim 5 + top: icon3 snd1 beep debug print"),
            5
        );
    }

    #[test]
    fn decompiling() {
        assert_eq!(decompile_op(-19999), "-19999");
        assert_eq!(decompile_op(-20000), "????");
        assert_eq!(decompile_op(20158), "????");
        assert_eq!(
            listing(&[5, 20330, 20100]),
            "0:   5\n1:   AIM'\n2:   STORE\n"
        );
    }

    #[test]
    fn sample_robots_compile_to_the_code_vb_stored() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/robots");
        let robots = super::super::robot::load_sample_robots(&dir);
        assert!(robots.len() >= 9);
        let mut checked = 0;
        for r in &robots {
            match compile(&r.source) {
                Ok(c) => {
                    assert_eq!(c.code, r.code, "{}", r.name);
                    checked += 1;
                }
                // Some recompile-locked robots carry a write-up instead of
                // their source.
                Err(_) => assert!(r.recompile_lock, "{}", r.name),
            }
        }
        assert!(checked >= 9);
    }
}
