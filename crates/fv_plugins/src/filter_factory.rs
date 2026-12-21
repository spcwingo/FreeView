//! Native Filter Factory expression compiler and deterministic per-pixel VM.
//!
//! Scripts use the conventional `R:`, `G:`, `B:`, and `A:` sections. Missing
//! sections preserve the corresponding source channel. Trigonometric functions
//! use degrees, and color channel indices are 0=R, 1=G, 2=B, 3=A.

use std::fmt;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FilterFactoryError {
    #[error("Filter Factory parse error in {channel} at byte {position}: {message}")]
    Parse {
        channel: char,
        position: usize,
        message: String,
    },
    #[error("Filter Factory input error: {0}")]
    InvalidInput(String),
    #[error("Filter Factory script has not been compiled")]
    NotCompiled,
}

type VmResult<T> = std::result::Result<T, FilterFactoryError>;

/// A compiled Filter Factory script, controls, and an optional RGBA input.
pub struct FilterFactoryVM {
    program: Option<Program>,
    controls: [i32; 8],
    seed: u64,
    input: Vec<u8>,
    output: Vec<u8>,
    width: i32,
    height: i32,
}

impl Default for FilterFactoryVM {
    fn default() -> Self {
        Self::new()
    }
}

impl FilterFactoryVM {
    pub fn new() -> Self {
        Self {
            program: None,
            controls: [0; 8],
            seed: 0,
            input: Vec::new(),
            output: Vec::new(),
            width: 0,
            height: 0,
        }
    }

    pub fn from_script(source: &str) -> VmResult<Self> {
        let mut vm = Self::new();
        vm.compile(source)?;
        Ok(vm)
    }

    /// Compile a new script. The previous program remains if compilation fails.
    pub fn compile(&mut self, source: &str) -> VmResult<()> {
        let program = Program::parse(source)?;
        self.program = Some(program);
        Ok(())
    }

    pub fn set_controls(&mut self, controls: [i32; 8]) {
        self.controls = controls;
    }

    pub fn set_control(&mut self, index: usize, value: i32) -> VmResult<()> {
        let control = self.controls.get_mut(index).ok_or_else(|| {
            FilterFactoryError::InvalidInput(format!("control index {index} is outside 0..8"))
        })?;
        *control = value;
        Ok(())
    }

    pub fn controls(&self) -> &[i32; 8] {
        &self.controls
    }

    /// Set the seed used by `rnd`; equal seeds and coordinates produce equal noise.
    pub fn set_seed(&mut self, seed: u64) {
        self.seed = seed;
    }

    pub fn set_input(&mut self, data: &[u8], width: i32, height: i32) {
        self.input.clear();
        self.input.extend_from_slice(data);
        self.output.clear();
        self.width = width;
        self.height = height;
    }

    pub fn get_output(&self) -> &[u8] {
        &self.output
    }

    pub fn run(&mut self) -> VmResult<()> {
        let program = self
            .program
            .as_ref()
            .ok_or(FilterFactoryError::NotCompiled)?;
        let expected = expected_len(self.width, self.height)?;
        if self.input.len() != expected {
            return Err(FilterFactoryError::InvalidInput(format!(
                "RGBA buffer has {} bytes; expected {expected} for {}x{}",
                self.input.len(),
                self.width,
                self.height
            )));
        }

        let width = self.width as usize;
        let height = self.height as usize;
        let mut output = vec![0; expected];
        for y in 0..height {
            for x in 0..width {
                let index = (y * width + x) * 4;
                let source: [u8; 4] = self.input[index..index + 4].try_into().map_err(|_| {
                    FilterFactoryError::InvalidInput("truncated source pixel".into())
                })?;
                for channel in Channel::ALL {
                    let context = EvalContext {
                        input: &self.input,
                        width,
                        height,
                        x,
                        y,
                        channel,
                        source,
                        controls: &self.controls,
                        seed: self.seed,
                    };
                    output[index + channel.index()] =
                        to_channel(program[channel.index()].evaluate(&context));
                }
            }
        }
        self.output = output;
        Ok(())
    }
}

fn expected_len(width: i32, height: i32) -> VmResult<usize> {
    if width < 0 || height < 0 {
        return Err(FilterFactoryError::InvalidInput(format!(
            "negative dimensions {width}x{height}"
        )));
    }
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| FilterFactoryError::InvalidInput("image dimensions overflow".into()))
}

fn to_channel(value: f64) -> u8 {
    if value.is_nan() {
        0
    } else {
        value.clamp(0.0, 255.0).round() as u8
    }
}

struct Program {
    expressions: [Expr; 4],
}

impl std::ops::Index<usize> for Program {
    type Output = Expr;

    fn index(&self, index: usize) -> &Self::Output {
        &self.expressions[index]
    }
}

impl Program {
    fn parse(source: &str) -> VmResult<Self> {
        let sections = split_sections(source)?;
        let mut expressions = std::array::from_fn(|index| {
            Expr::Variable(match Channel::ALL[index] {
                Channel::R => Variable::R,
                Channel::G => Variable::G,
                Channel::B => Variable::B,
                Channel::A => Variable::A,
            })
        });
        for (channel, expression) in sections {
            let tokens = Lexer::new(&expression, channel).lex()?;
            let mut parser = Parser::new(tokens, channel);
            let parsed = parser.parse()?;
            expressions[channel.index()] = parsed;
        }
        Ok(Self { expressions })
    }
}

#[derive(Clone, Copy)]
enum Channel {
    R,
    G,
    B,
    A,
}

impl Channel {
    const ALL: [Self; 4] = [Self::R, Self::G, Self::B, Self::A];

    const fn index(self) -> usize {
        match self {
            Self::R => 0,
            Self::G => 1,
            Self::B => 2,
            Self::A => 3,
        }
    }

    const fn label(self) -> char {
        match self {
            Self::R => 'R',
            Self::G => 'G',
            Self::B => 'B',
            Self::A => 'A',
        }
    }

    fn from_label(label: char) -> Option<Self> {
        match label.to_ascii_uppercase() {
            'R' => Some(Self::R),
            'G' => Some(Self::G),
            'B' => Some(Self::B),
            'A' => Some(Self::A),
            _ => None,
        }
    }
}

fn split_sections(source: &str) -> VmResult<Vec<(Channel, String)>> {
    let mut sections: Vec<(Channel, String)> = Vec::new();
    let mut seen = [false; 4];
    let mut current: Option<usize> = None;

    for line in source.lines() {
        let line = line.split_once("//").map_or(line, |(prefix, _)| prefix);
        for segment in line.split(';') {
            let trimmed = segment.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some((channel, expression)) = parse_label(segment) {
                if seen[channel.index()] {
                    return Err(parse_error(
                        channel,
                        0,
                        format!("duplicate {} section", channel.label()),
                    ));
                }
                seen[channel.index()] = true;
                sections.push((channel, expression.trim().to_owned()));
                current = Some(sections.len() - 1);
            } else if let Some(index) = current {
                let section = &mut sections[index].1;
                if !section.is_empty() {
                    section.push(' ');
                }
                section.push_str(trimmed);
            } else {
                return Err(parse_error('?', 0, "expected an R:, G:, B:, or A: section"));
            }
        }
    }

    if sections.is_empty() {
        return Err(parse_error('?', 0, "script contains no channel sections"));
    }
    for (channel, expression) in &sections {
        if expression.is_empty() {
            return Err(parse_error(*channel, 0, "empty channel expression"));
        }
    }
    Ok(sections)
}

fn parse_label(segment: &str) -> Option<(Channel, &str)> {
    let trimmed = segment.trim_start();
    let label = trimmed.chars().next()?;
    let channel = Channel::from_label(label)?;
    let after_label = &trimmed[label.len_utf8()..];
    let colon = after_label.find(':')?;
    if !after_label[..colon].trim().is_empty() {
        return None;
    }
    Some((channel, &after_label[colon + 1..]))
}

#[derive(Clone)]
enum Expr {
    Constant(f64),
    Variable(Variable),
    Unary(UnaryOp, Box<Self>),
    Binary(BinaryOp, Box<Self>, Box<Self>),
    Conditional(Box<Self>, Box<Self>, Box<Self>),
    Call(Function, Vec<Self>),
}

impl Expr {
    fn evaluate(&self, context: &EvalContext<'_>) -> f64 {
        match self {
            Self::Constant(value) => *value,
            Self::Variable(variable) => variable.evaluate(context),
            Self::Unary(operator, value) => {
                let value = value.evaluate(context);
                match operator {
                    UnaryOp::Plus => value,
                    UnaryOp::Negate => -value,
                    UnaryOp::Not => bool_number(value == 0.0),
                    UnaryOp::BitNot => !(value as i32) as f64,
                }
            }
            Self::Binary(BinaryOp::And, left, right) => {
                if left.evaluate(context) == 0.0 {
                    0.0
                } else {
                    bool_number(right.evaluate(context) != 0.0)
                }
            }
            Self::Binary(BinaryOp::Or, left, right) => {
                if left.evaluate(context) != 0.0 {
                    1.0
                } else {
                    bool_number(right.evaluate(context) != 0.0)
                }
            }
            Self::Binary(operator, left, right) => {
                let left = left.evaluate(context);
                let right = right.evaluate(context);
                match operator {
                    BinaryOp::Add => left + right,
                    BinaryOp::Subtract => left - right,
                    BinaryOp::Multiply => left * right,
                    BinaryOp::Divide => safe_divide(left, right),
                    BinaryOp::Remainder => {
                        if right == 0.0 {
                            0.0
                        } else {
                            left % right
                        }
                    }
                    BinaryOp::Less => bool_number(left < right),
                    BinaryOp::LessEqual => bool_number(left <= right),
                    BinaryOp::Greater => bool_number(left > right),
                    BinaryOp::GreaterEqual => bool_number(left >= right),
                    BinaryOp::Equal => bool_number(left == right),
                    BinaryOp::NotEqual => bool_number(left != right),
                    BinaryOp::BitAnd => ((left as i32) & (right as i32)) as f64,
                    BinaryOp::BitOr => ((left as i32) | (right as i32)) as f64,
                    BinaryOp::BitXor => ((left as i32) ^ (right as i32)) as f64,
                    BinaryOp::ShiftLeft => (left as i32).wrapping_shl(right as u32) as f64,
                    BinaryOp::ShiftRight => (left as i32).wrapping_shr(right as u32) as f64,
                    BinaryOp::And | BinaryOp::Or => unreachable!(),
                }
            }
            Self::Conditional(condition, if_true, if_false) => {
                if condition.evaluate(context) != 0.0 {
                    if_true.evaluate(context)
                } else {
                    if_false.evaluate(context)
                }
            }
            Self::Call(function, arguments) => function.evaluate(arguments, context),
        }
    }
}

const fn bool_number(value: bool) -> f64 {
    if value { 1.0 } else { 0.0 }
}

fn safe_divide(left: f64, right: f64) -> f64 {
    if right == 0.0 { 0.0 } else { left / right }
}

#[derive(Clone, Copy)]
enum Variable {
    R,
    G,
    B,
    A,
    C,
    I,
    U,
    V,
    XCoord,
    YCoord,
    Width,
    Height,
    Channels,
    Distance,
    MaxDistance,
    Angle,
    Pi,
    E,
}

impl Variable {
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "r" => Some(Self::R),
            "g" => Some(Self::G),
            "b" => Some(Self::B),
            "a" => Some(Self::A),
            "c" => Some(Self::C),
            "i" => Some(Self::I),
            "u" => Some(Self::U),
            "v" => Some(Self::V),
            "x" => Some(Self::XCoord),
            "y" => Some(Self::YCoord),
            "X" => Some(Self::Width),
            "Y" => Some(Self::Height),
            "Z" => Some(Self::Channels),
            "d" => Some(Self::Distance),
            "D" => Some(Self::MaxDistance),
            "t" | "T" => Some(Self::Angle),
            "pi" | "PI" => Some(Self::Pi),
            "e" => Some(Self::E),
            _ => None,
        }
    }

    fn evaluate(self, context: &EvalContext<'_>) -> f64 {
        let r = context.source[0] as f64;
        let g = context.source[1] as f64;
        let b = context.source[2] as f64;
        match self {
            Self::R => r,
            Self::G => g,
            Self::B => b,
            Self::A => context.source[3] as f64,
            Self::C => context.source[context.channel.index()] as f64,
            Self::I => (r + g + b) / 3.0,
            Self::U => r - g,
            Self::V => b - g,
            Self::XCoord => context.x as f64,
            Self::YCoord => context.y as f64,
            Self::Width => context.width as f64,
            Self::Height => context.height as f64,
            Self::Channels => 4.0,
            Self::Distance => {
                let (dx, dy) = context.center_offset();
                dx.hypot(dy)
            }
            Self::MaxDistance => context.max_distance(),
            Self::Angle => {
                let (dx, dy) = context.center_offset();
                let angle = dy.atan2(dx).to_degrees();
                if angle < 0.0 { angle + 360.0 } else { angle }
            }
            Self::Pi => std::f64::consts::PI,
            Self::E => std::f64::consts::E,
        }
    }
}

#[derive(Clone, Copy)]
enum UnaryOp {
    Plus,
    Negate,
    Not,
    BitNot,
}

#[derive(Clone, Copy)]
enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
    NotEqual,
    And,
    Or,
    BitAnd,
    BitOr,
    BitXor,
    ShiftLeft,
    ShiftRight,
}

#[derive(Clone, Copy)]
enum Function {
    Abs,
    Neg,
    Add,
    Sub,
    Dif,
    Mul,
    Div,
    Mod,
    Min,
    Max,
    Sqr,
    Sqrt,
    Cbrt,
    Pow,
    Hypot,
    Exp,
    Log,
    Log2,
    Log10,
    Floor,
    Ceil,
    Round,
    Trunc,
    Fract,
    Sign,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Atan2,
    Sinh,
    Cosh,
    Tanh,
    Degrees,
    Radians,
    Clamp,
    Mix,
    Step,
    SmoothStep,
    Ctl,
    Val,
    Src,
    Rnd,
}

impl Function {
    fn from_name(name: &str) -> Option<(Self, Arity)> {
        use Arity::{Exact, Range};
        let lower = name.to_ascii_lowercase();
        let function = match lower.as_str() {
            "abs" => (Self::Abs, Exact(1)),
            "neg" => (Self::Neg, Exact(1)),
            "add" => (Self::Add, Exact(2)),
            "sub" => (Self::Sub, Exact(2)),
            "dif" => (Self::Dif, Exact(2)),
            "mul" => (Self::Mul, Exact(2)),
            "div" => (Self::Div, Exact(2)),
            "mod" => (Self::Mod, Exact(2)),
            "min" => (Self::Min, Range(2, 2)),
            "max" => (Self::Max, Range(2, 2)),
            "sqr" => (Self::Sqr, Exact(1)),
            "sqrt" => (Self::Sqrt, Exact(1)),
            "cbrt" => (Self::Cbrt, Exact(1)),
            "pow" => (Self::Pow, Exact(2)),
            "hypot" => (Self::Hypot, Exact(2)),
            "exp" => (Self::Exp, Exact(1)),
            "log" | "ln" => (Self::Log, Exact(1)),
            "log2" => (Self::Log2, Exact(1)),
            "log10" => (Self::Log10, Exact(1)),
            "floor" => (Self::Floor, Exact(1)),
            "ceil" => (Self::Ceil, Exact(1)),
            "round" => (Self::Round, Exact(1)),
            "trunc" | "int" => (Self::Trunc, Exact(1)),
            "fract" | "frac" => (Self::Fract, Exact(1)),
            "sign" | "sgn" => (Self::Sign, Exact(1)),
            "sin" => (Self::Sin, Exact(1)),
            "cos" => (Self::Cos, Exact(1)),
            "tan" => (Self::Tan, Exact(1)),
            "asin" => (Self::Asin, Exact(1)),
            "acos" => (Self::Acos, Exact(1)),
            "atan" | "atn" => (Self::Atan, Exact(1)),
            "atan2" => (Self::Atan2, Exact(2)),
            "sinh" => (Self::Sinh, Exact(1)),
            "cosh" => (Self::Cosh, Exact(1)),
            "tanh" => (Self::Tanh, Exact(1)),
            "degrees" | "deg" => (Self::Degrees, Exact(1)),
            "radians" | "rad" => (Self::Radians, Exact(1)),
            "clamp" => (Self::Clamp, Exact(3)),
            "mix" | "lerp" => (Self::Mix, Exact(3)),
            "step" => (Self::Step, Exact(2)),
            "smoothstep" => (Self::SmoothStep, Exact(3)),
            "ctl" => (Self::Ctl, Exact(1)),
            "val" => (Self::Val, Exact(3)),
            "src" | "get" => (Self::Src, Exact(3)),
            "rnd" | "random" => (Self::Rnd, Range(1, 2)),
            _ => return None,
        };
        Some(function)
    }

    fn evaluate(self, arguments: &[Expr], context: &EvalContext<'_>) -> f64 {
        let value = |index: usize| arguments[index].evaluate(context);
        match self {
            Self::Abs => value(0).abs(),
            Self::Neg => -value(0),
            Self::Add => value(0) + value(1),
            Self::Sub => value(0) - value(1),
            Self::Dif => (value(0) - value(1)).abs(),
            Self::Mul => value(0) * value(1),
            Self::Div => safe_divide(value(0), value(1)),
            Self::Mod => {
                let divisor = value(1);
                if divisor == 0.0 {
                    0.0
                } else {
                    value(0) % divisor
                }
            }
            Self::Min => value(0).min(value(1)),
            Self::Max => value(0).max(value(1)),
            Self::Sqr => {
                let input = value(0);
                input * input
            }
            Self::Sqrt => {
                let input = value(0);
                if input < 0.0 { 0.0 } else { input.sqrt() }
            }
            Self::Cbrt => value(0).cbrt(),
            Self::Pow => value(0).powf(value(1)),
            Self::Hypot => value(0).hypot(value(1)),
            Self::Exp => value(0).exp(),
            Self::Log => value(0).ln(),
            Self::Log2 => value(0).log2(),
            Self::Log10 => value(0).log10(),
            Self::Floor => value(0).floor(),
            Self::Ceil => value(0).ceil(),
            Self::Round => value(0).round(),
            Self::Trunc => value(0).trunc(),
            Self::Fract => value(0).fract(),
            Self::Sign => {
                let input = value(0);
                if input > 0.0 {
                    1.0
                } else if input < 0.0 {
                    -1.0
                } else {
                    0.0
                }
            }
            Self::Sin => value(0).to_radians().sin(),
            Self::Cos => value(0).to_radians().cos(),
            Self::Tan => value(0).to_radians().tan(),
            Self::Asin => value(0).asin().to_degrees(),
            Self::Acos => value(0).acos().to_degrees(),
            Self::Atan => value(0).atan().to_degrees(),
            Self::Atan2 => value(0).atan2(value(1)).to_degrees(),
            Self::Sinh => value(0).sinh(),
            Self::Cosh => value(0).cosh(),
            Self::Tanh => value(0).tanh(),
            Self::Degrees => value(0).to_degrees(),
            Self::Radians => value(0).to_radians(),
            Self::Clamp => {
                let input = value(0);
                let first = value(1);
                let second = value(2);
                if first.is_nan() || second.is_nan() {
                    f64::NAN
                } else if first <= second {
                    input.clamp(first, second)
                } else {
                    input.clamp(second, first)
                }
            }
            Self::Mix => {
                let t = value(2);
                value(0) * (1.0 - t) + value(1) * t
            }
            Self::Step => bool_number(value(1) >= value(0)),
            Self::SmoothStep => {
                let edge0 = value(0);
                let edge1 = value(1);
                let input = value(2);
                if edge0 >= edge1 {
                    return bool_number(input >= edge1);
                }
                let t = ((input - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            }
            Self::Ctl => context.control(value(0)),
            Self::Val => {
                let normalized = context.control(value(0)) / 255.0;
                value(1) + normalized * (value(2) - value(1))
            }
            Self::Src => context.src(value(0), value(1), value(2)),
            Self::Rnd => {
                let first = value(0);
                let (minimum, maximum) = if arguments.len() == 1 {
                    (0.0, first)
                } else {
                    (first, value(1))
                };
                minimum + context.random() * (maximum - minimum)
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Arity {
    Exact(usize),
    Range(usize, usize),
}

impl Arity {
    fn accepts(self, count: usize) -> bool {
        match self {
            Self::Exact(expected) => count == expected,
            Self::Range(minimum, maximum) => (minimum..=maximum).contains(&count),
        }
    }
}

impl fmt::Display for Arity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exact(expected) => write!(formatter, "{expected}"),
            Self::Range(minimum, maximum) => write!(formatter, "{minimum}..={maximum}"),
        }
    }
}

struct EvalContext<'a> {
    input: &'a [u8],
    width: usize,
    height: usize,
    x: usize,
    y: usize,
    channel: Channel,
    source: [u8; 4],
    controls: &'a [i32; 8],
    seed: u64,
}

impl EvalContext<'_> {
    fn center_offset(&self) -> (f64, f64) {
        let center_x = (self.width.saturating_sub(1)) as f64 / 2.0;
        let center_y = (self.height.saturating_sub(1)) as f64 / 2.0;
        (self.x as f64 - center_x, self.y as f64 - center_y)
    }

    fn max_distance(&self) -> f64 {
        let center_x = (self.width.saturating_sub(1)) as f64 / 2.0;
        let center_y = (self.height.saturating_sub(1)) as f64 / 2.0;
        center_x.hypot(center_y)
    }

    fn control(&self, index: f64) -> f64 {
        if !index.is_finite() || index < 0.0 {
            return 0.0;
        }
        self.controls.get(index as usize).copied().unwrap_or(0) as f64
    }

    fn src(&self, x: f64, y: f64, channel: f64) -> f64 {
        if self.width == 0 || self.height == 0 || !x.is_finite() || !y.is_finite() {
            return 0.0;
        }
        let x = (x.round() as i64).clamp(0, self.width as i64 - 1) as usize;
        let y = (y.round() as i64).clamp(0, self.height as i64 - 1) as usize;
        let channel = if channel.is_finite() {
            (channel.round() as i32).clamp(0, 3) as usize
        } else {
            0
        };
        self.input[(y * self.width + x) * 4 + channel] as f64
    }

    fn random(&self) -> f64 {
        let mut state = self.seed
            ^ (self.x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ (self.y as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9)
            ^ (self.channel.index() as u64).wrapping_mul(0x94d0_49bb_1331_11eb);
        state = (state ^ (state >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        state = (state ^ (state >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        state ^= state >> 31;
        (state >> 11) as f64 * (1.0 / ((1_u64 << 53) as f64))
    }
}

#[derive(Debug, Clone, PartialEq)]
enum TokenKind {
    Number(f64),
    Identifier(String),
    LeftParen,
    RightParen,
    Comma,
    Question,
    Colon,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    Tilde,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    EqualEqual,
    NotEqual,
    AndAnd,
    OrOr,
    Ampersand,
    Pipe,
    Caret,
    ShiftLeft,
    ShiftRight,
    End,
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
    position: usize,
}

struct Lexer<'a> {
    source: &'a str,
    offset: usize,
    channel: Channel,
}

impl<'a> Lexer<'a> {
    const fn new(source: &'a str, channel: Channel) -> Self {
        Self {
            source,
            offset: 0,
            channel,
        }
    }

    fn lex(mut self) -> VmResult<Vec<Token>> {
        let mut tokens = Vec::new();
        while self.offset < self.source.len() {
            let start = self.offset;
            let character = self
                .advance()
                .ok_or_else(|| parse_error(self.channel, start, "invalid character boundary"))?;
            if character.is_whitespace() {
                continue;
            }
            let kind = match character {
                '0'..='9' => self.number(start, character)?,
                '.' if self.peek().is_some_and(|next| next.is_ascii_digit()) => {
                    self.number(start, character)?
                }
                'a'..='z' | 'A'..='Z' | '_' => self.identifier(start),
                '(' => TokenKind::LeftParen,
                ')' => TokenKind::RightParen,
                ',' => TokenKind::Comma,
                '?' => TokenKind::Question,
                ':' => TokenKind::Colon,
                '+' => TokenKind::Plus,
                '-' => TokenKind::Minus,
                '*' => TokenKind::Star,
                '/' => TokenKind::Slash,
                '%' => TokenKind::Percent,
                '~' => TokenKind::Tilde,
                '!' => {
                    if self.consume('=') {
                        TokenKind::NotEqual
                    } else {
                        TokenKind::Bang
                    }
                }
                '<' => {
                    if self.consume('=') {
                        TokenKind::LessEqual
                    } else if self.consume('<') {
                        TokenKind::ShiftLeft
                    } else {
                        TokenKind::Less
                    }
                }
                '>' => {
                    if self.consume('=') {
                        TokenKind::GreaterEqual
                    } else if self.consume('>') {
                        TokenKind::ShiftRight
                    } else {
                        TokenKind::Greater
                    }
                }
                '=' => {
                    self.consume('=');
                    TokenKind::EqualEqual
                }
                '&' => {
                    if self.consume('&') {
                        TokenKind::AndAnd
                    } else {
                        TokenKind::Ampersand
                    }
                }
                '|' => {
                    if self.consume('|') {
                        TokenKind::OrOr
                    } else {
                        TokenKind::Pipe
                    }
                }
                '^' => TokenKind::Caret,
                _ => {
                    return Err(parse_error(
                        self.channel,
                        start,
                        format!("unexpected character '{character}'"),
                    ));
                }
            };
            tokens.push(Token {
                kind,
                position: start,
            });
        }
        tokens.push(Token {
            kind: TokenKind::End,
            position: self.source.len(),
        });
        Ok(tokens)
    }

    fn number(&mut self, start: usize, first: char) -> VmResult<TokenKind> {
        let mut end = start + first.len_utf8();
        let mut has_exponent = false;
        while let Some(character) = self.peek() {
            if character.is_ascii_digit() || character == '.' {
                end += character.len_utf8();
                self.offset = end;
            } else if matches!(character, 'e' | 'E') && !has_exponent {
                has_exponent = true;
                end += character.len_utf8();
                self.offset = end;
                if matches!(self.peek(), Some('+' | '-')) {
                    let sign = self.advance().unwrap_or('+');
                    end += sign.len_utf8();
                    self.offset = end;
                }
            } else {
                break;
            }
        }
        let text = &self.source[start..end];
        let value = text
            .parse::<f64>()
            .map_err(|_| parse_error(self.channel, start, format!("invalid number '{text}'")))?;
        if !value.is_finite() {
            return Err(parse_error(self.channel, start, "number is not finite"));
        }
        Ok(TokenKind::Number(value))
    }

    fn identifier(&mut self, start: usize) -> TokenKind {
        let mut end = self.offset;
        while let Some(character) = self.peek() {
            if character.is_ascii_alphanumeric() || character == '_' {
                end += character.len_utf8();
                self.offset = end;
            } else {
                break;
            }
        }
        TokenKind::Identifier(self.source[start..end].to_owned())
    }

    fn peek(&self) -> Option<char> {
        self.source[self.offset..].chars().next()
    }

    fn advance(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.offset += character.len_utf8();
        Some(character)
    }

    fn consume(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.advance();
            true
        } else {
            false
        }
    }
}

struct Parser {
    tokens: Vec<Token>,
    current: usize,
    channel: Channel,
}

impl Parser {
    const fn new(tokens: Vec<Token>, channel: Channel) -> Self {
        Self {
            tokens,
            current: 0,
            channel,
        }
    }

    fn parse(&mut self) -> VmResult<Expr> {
        let expression = self.conditional()?;
        if !self.at(&TokenKind::End) {
            return Err(self.error("unexpected token after expression"));
        }
        Ok(expression)
    }

    fn conditional(&mut self) -> VmResult<Expr> {
        let condition = self.binary(1)?;
        if self.take(&TokenKind::Question) {
            let if_true = self.conditional()?;
            self.expect(&TokenKind::Colon, "expected ':' in conditional expression")?;
            let if_false = self.conditional()?;
            Ok(Expr::Conditional(
                Box::new(condition),
                Box::new(if_true),
                Box::new(if_false),
            ))
        } else {
            Ok(condition)
        }
    }

    fn binary(&mut self, minimum_precedence: u8) -> VmResult<Expr> {
        let mut left = self.unary()?;
        while let Some((operator, precedence)) = self.binary_operator() {
            if precedence < minimum_precedence {
                break;
            }
            self.current += 1;
            let right = self.binary(precedence + 1)?;
            left = Expr::Binary(operator, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn binary_operator(&self) -> Option<(BinaryOp, u8)> {
        let operator = match self.peek() {
            TokenKind::OrOr => (BinaryOp::Or, 1),
            TokenKind::AndAnd => (BinaryOp::And, 2),
            TokenKind::Pipe => (BinaryOp::BitOr, 3),
            TokenKind::Caret => (BinaryOp::BitXor, 4),
            TokenKind::Ampersand => (BinaryOp::BitAnd, 5),
            TokenKind::EqualEqual => (BinaryOp::Equal, 6),
            TokenKind::NotEqual => (BinaryOp::NotEqual, 6),
            TokenKind::Less => (BinaryOp::Less, 7),
            TokenKind::LessEqual => (BinaryOp::LessEqual, 7),
            TokenKind::Greater => (BinaryOp::Greater, 7),
            TokenKind::GreaterEqual => (BinaryOp::GreaterEqual, 7),
            TokenKind::ShiftLeft => (BinaryOp::ShiftLeft, 8),
            TokenKind::ShiftRight => (BinaryOp::ShiftRight, 8),
            TokenKind::Plus => (BinaryOp::Add, 9),
            TokenKind::Minus => (BinaryOp::Subtract, 9),
            TokenKind::Star => (BinaryOp::Multiply, 10),
            TokenKind::Slash => (BinaryOp::Divide, 10),
            TokenKind::Percent => (BinaryOp::Remainder, 10),
            _ => return None,
        };
        Some(operator)
    }

    fn unary(&mut self) -> VmResult<Expr> {
        let operator = if self.take(&TokenKind::Plus) {
            Some(UnaryOp::Plus)
        } else if self.take(&TokenKind::Minus) {
            Some(UnaryOp::Negate)
        } else if self.take(&TokenKind::Bang) {
            Some(UnaryOp::Not)
        } else if self.take(&TokenKind::Tilde) {
            Some(UnaryOp::BitNot)
        } else {
            None
        };
        if let Some(operator) = operator {
            Ok(Expr::Unary(operator, Box::new(self.unary()?)))
        } else {
            self.primary()
        }
    }

    fn primary(&mut self) -> VmResult<Expr> {
        let token = self.tokens[self.current].clone();
        match token.kind {
            TokenKind::Number(value) => {
                self.current += 1;
                Ok(Expr::Constant(value))
            }
            TokenKind::Identifier(name) => {
                self.current += 1;
                if self.take(&TokenKind::LeftParen) {
                    let mut arguments = Vec::new();
                    if !self.at(&TokenKind::RightParen) {
                        loop {
                            arguments.push(self.conditional()?);
                            if !self.take(&TokenKind::Comma) {
                                break;
                            }
                        }
                    }
                    self.expect(&TokenKind::RightParen, "expected ')' after arguments")?;
                    let (function, arity) = Function::from_name(&name).ok_or_else(|| {
                        parse_error(
                            self.channel,
                            token.position,
                            format!("unknown function '{name}'"),
                        )
                    })?;
                    if !arity.accepts(arguments.len()) {
                        return Err(parse_error(
                            self.channel,
                            token.position,
                            format!(
                                "function '{name}' expects {} arguments, got {}",
                                arity,
                                arguments.len()
                            ),
                        ));
                    }
                    Ok(Expr::Call(function, arguments))
                } else if let Some(variable) = Variable::from_name(&name) {
                    Ok(Expr::Variable(variable))
                } else {
                    Err(parse_error(
                        self.channel,
                        token.position,
                        format!("unknown variable '{name}'"),
                    ))
                }
            }
            TokenKind::LeftParen => {
                self.current += 1;
                let expression = self.conditional()?;
                self.expect(&TokenKind::RightParen, "expected ')'")?;
                Ok(expression)
            }
            _ => Err(parse_error(
                self.channel,
                token.position,
                "expected a number, variable, function, or parenthesized expression",
            )),
        }
    }

    fn peek(&self) -> &TokenKind {
        &self.tokens[self.current].kind
    }

    fn at(&self, expected: &TokenKind) -> bool {
        self.peek() == expected
    }

    fn take(&mut self, expected: &TokenKind) -> bool {
        if self.at(expected) {
            self.current += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, expected: &TokenKind, message: &str) -> VmResult<()> {
        if self.take(expected) {
            Ok(())
        } else {
            Err(self.error(message))
        }
    }

    fn error(&self, message: impl Into<String>) -> FilterFactoryError {
        parse_error(self.channel, self.tokens[self.current].position, message)
    }
}

fn parse_error(
    channel: impl IntoChannelLabel,
    position: usize,
    message: impl Into<String>,
) -> FilterFactoryError {
    FilterFactoryError::Parse {
        channel: channel.label(),
        position,
        message: message.into(),
    }
}

trait IntoChannelLabel {
    fn label(self) -> char;
}

impl IntoChannelLabel for Channel {
    fn label(self) -> char {
        self.label()
    }
}

impl IntoChannelLabel for char {
    fn label(self) -> char {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(script: &str, source: [u8; 4]) -> [u8; 4] {
        let mut vm = FilterFactoryVM::from_script(script).unwrap();
        vm.set_input(&source, 1, 1);
        vm.run().unwrap();
        vm.get_output().try_into().unwrap()
    }

    #[test]
    fn inversion_and_missing_alpha_section() {
        assert_eq!(
            run("R: 255-r\nG: 255-g\nB: 255-b", [10, 20, 30, 77]),
            [245, 235, 225, 77]
        );
    }

    #[test]
    fn precedence_conditionals_and_bitwise_operators() {
        let script = "R: 2 + 3 * 4; G: (2 + 3) * 4; B: 1 && 0 ? 255 : 17; A: ~0 & 255";
        assert_eq!(run(script, [0; 4]), [14, 20, 17, 255]);
        assert_eq!(
            run("R: 1 << 3 + 1; G: 32 >> 2; B: 5 % 0; A: 9 / 0", [0; 4]),
            [16, 8, 0, 0]
        );
    }

    #[test]
    fn math_functions_and_degree_trigonometry() {
        let script = "R: clamp(pow(2, 3) * 10 + min(8, 4), 0, 255); G: sin(90) * 100 + cos(0) * 10; B: atan2(1, 1) * 2; A: max(dif(20, 5), sqrt(81))";
        assert_eq!(run(script, [0; 4]), [84, 110, 90, 15]);
    }

    #[test]
    fn controls_and_val_mapping() {
        let mut vm =
            FilterFactoryVM::from_script("R: ctl(0); G: val(1, 10, 20); B: ctl(8); A: 255")
                .unwrap();
        vm.set_controls([42, 255, 0, 0, 0, 0, 0, 0]);
        vm.set_input(&[0; 4], 1, 1);
        vm.run().unwrap();
        assert_eq!(vm.get_output(), &[42, 20, 0, 255]);
    }

    #[test]
    fn src_clamps_coordinates_and_reads_original_pixels() {
        let mut vm = FilterFactoryVM::from_script(
            "R: src(x-1, y, 0); G: src(x+1, y, 1); B: src(99, 99, 2); A: src(x, y, 3)",
        )
        .unwrap();
        let source = [10, 20, 30, 40, 50, 60, 70, 80];
        vm.set_input(&source, 2, 1);
        vm.run().unwrap();
        assert_eq!(vm.get_output(), &[10, 60, 70, 40, 10, 60, 70, 80]);
    }

    #[test]
    fn random_is_seeded_and_repeatable() {
        let script = "R: rnd(0, 255); G: rnd(255); B: 0; A: 255";
        let source = [0; 16];
        let mut first = FilterFactoryVM::from_script(script).unwrap();
        first.set_seed(1234);
        first.set_input(&source, 2, 2);
        first.run().unwrap();
        let expected = first.get_output().to_vec();

        let mut second = FilterFactoryVM::from_script(script).unwrap();
        second.set_seed(1234);
        second.set_input(&source, 2, 2);
        second.run().unwrap();
        assert_eq!(second.get_output(), expected);
        assert!(expected.chunks_exact(4).any(|pixel| pixel[0] != 0));
    }

    #[test]
    fn coordinate_variables_and_channel_aliases() {
        let mut vm = FilterFactoryVM::from_script("R: x + y * X; G: X * Y; B: c; A: i").unwrap();
        vm.set_input(&[30, 60, 90, 120].repeat(4), 2, 2);
        vm.run().unwrap();
        assert_eq!(
            vm.get_output(),
            &[0, 4, 90, 60, 1, 4, 90, 60, 2, 4, 90, 60, 3, 4, 90, 60]
        );
    }

    #[test]
    fn comparison_logical_and_remaining_bitwise_operators() {
        let script = "R: (3 < 4) + (4 <= 4) + (5 > 4) + (5 >= 5) + (3 == 3) + (3 != 4); G: !0 + !9; B: (0 || 5) + (1 || 0); A: (5 | 2) + (5 ^ 1) + (5 & 3)";
        assert_eq!(run(script, [0; 4]), [6, 1, 2, 12]);
    }

    #[test]
    fn non_finite_results_and_reversed_clamp_never_panic() {
        let script = "R: clamp(30, 20, 0); G: sqrt(-1); B: log(-1); A: pow(10, 1000)";
        assert_eq!(run(script, [0; 4]), [20, 0, 0, 255]);
        assert_eq!(run("R: clamp(1, log(-1), 2)", [0; 4]), [0, 0, 0, 0]);
    }

    #[test]
    fn invalid_scripts_and_inputs_are_errors() {
        assert!(FilterFactoryVM::from_script("R: nope(1)").is_err());
        assert!(FilterFactoryVM::from_script("R: min(1)").is_err());
        assert!(FilterFactoryVM::from_script("R: 1; R: 2").is_err());
        assert!(FilterFactoryVM::from_script("R:").is_err());
        let mut vm = FilterFactoryVM::from_script("R: r").unwrap();
        vm.set_input(&[0; 3], 1, 1);
        assert!(vm.run().is_err());
        vm.set_input(&[], -1, 1);
        assert!(vm.run().is_err());
        assert!(FilterFactoryVM::new().run().is_err());
    }
}
