use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnitDef {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default = "default_unit_factor")]
    pub factor: f64,
}

fn default_unit_factor() -> f64 {
    1.0
}

pub type EntityLookup = Rc<dyn Fn(&str, &str) -> Option<Value>>;

thread_local! {
    static ENTITY_CTX: RefCell<Option<EntityLookup>> = const { RefCell::new(None) };
    static UNIT_CTX: RefCell<Option<HashMap<String, UnitDef>>> = const { RefCell::new(None) };
}

pub fn with_entity_context<R>(
    entities: Option<EntityLookup>,
    units: Option<HashMap<String, UnitDef>>,
    f: impl FnOnce() -> R,
) -> R {
    let previous_entities =
        ENTITY_CTX.with(|ctx| std::mem::replace(&mut *ctx.borrow_mut(), entities));
    let previous_units = UNIT_CTX.with(|ctx| std::mem::replace(&mut *ctx.borrow_mut(), units));
    let result = f();
    ENTITY_CTX.with(|ctx| *ctx.borrow_mut() = previous_entities);
    UNIT_CTX.with(|ctx| *ctx.borrow_mut() = previous_units);
    result
}

fn conversion_factor(from: &str, to: &str, units: &HashMap<String, UnitDef>) -> FormulaResult<f64> {
    fn resolve(unit: &str, units: &HashMap<String, UnitDef>) -> FormulaResult<(String, f64)> {
        let mut current = unit.to_string();
        let mut factor = 1.0f64;
        let mut visited: Vec<String> = Vec::new();
        loop {
            if visited.contains(&current) {
                return Err(FormulaError::CircularReference(current));
            }
            visited.push(current.clone());
            match units.get(&current) {
                Some(def) => {
                    factor *= def.factor;
                    match &def.base {
                        Some(base) => current = base.clone(),
                        None => return Ok((current, factor)),
                    }
                }
                None => return Ok((current, factor)),
            }
        }
    }
    let (from_base, from_factor) = resolve(from, units)?;
    let (to_base, to_factor) = resolve(to, units)?;
    if from_base != to_base {
        return Err(FormulaError::TypeMismatch {
            expected: format!("convertible units (base {from_base})"),
            found: to_base,
        });
    }
    Ok(from_factor / to_factor)
}

pub const MAX_FORMULA_CHARS: usize = 500;
pub const MAX_FORMULA_DEPTH: usize = 32;
pub const MAX_FORMULA_NODES: usize = 200;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Num(f64),
    Bool(bool),
    Choice(String),
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Value::Num(v) => serializer.serialize_f64(*v),
            Value::Bool(b) => serializer.serialize_bool(*b),
            Value::Choice(s) => serializer.serialize_str(s),
        }
    }
}

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum ValueRepr {
            Num(f64),
            Bool(bool),
            Choice(String),
        }
        Ok(match ValueRepr::deserialize(deserializer)? {
            ValueRepr::Num(v) => Value::Num(v),
            ValueRepr::Bool(b) => Value::Bool(b),
            ValueRepr::Choice(s) => Value::Choice(s),
        })
    }
}

impl Value {
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Num(_) => "number",
            Value::Bool(_) => "boolean",
            Value::Choice(_) => "choice",
        }
    }

    pub fn as_num(&self) -> Option<f64> {
        match self {
            Value::Num(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(v) => Some(*v),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum FormulaError {
    Parse { position: usize, message: String },
    UnknownName(String),
    TypeMismatch { expected: String, found: String },
    DivideByZero,
    Overflow(String),
    LimitExceeded(String),
    CircularReference(String),
}

impl fmt::Display for FormulaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormulaError::Parse { position, message } => {
                write!(f, "parse error at {position}: {message}")
            }
            FormulaError::UnknownName(name) => write!(f, "unknown name: {name}"),
            FormulaError::TypeMismatch { expected, found } => {
                write!(f, "type mismatch: expected {expected}, found {found}")
            }
            FormulaError::DivideByZero => write!(f, "division by zero"),
            FormulaError::Overflow(message) => write!(f, "overflow: {message}"),
            FormulaError::LimitExceeded(message) => write!(f, "limit exceeded: {message}"),
            FormulaError::CircularReference(name) => {
                write!(f, "circular reference involving: {name}")
            }
        }
    }
}

impl std::error::Error for FormulaError {}

pub type FormulaResult<T> = Result<T, FormulaError>;

#[derive(Debug, Clone, PartialEq)]
pub enum Ast {
    Number(f64),
    Bool(bool),
    Choice(String),
    Variable(String),
    Neg(Box<Ast>),
    Not(Box<Ast>),
    Binary {
        op: BinOp,
        left: Box<Ast>,
        right: Box<Ast>,
    },
    Call {
        name: String,
        args: Vec<Ast>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interpolation {
    Step,
    Linear,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    pub points: Vec<(f64, f64)>,
    pub interpolation: Interpolation,
}

impl Curve {
    pub fn evaluate(&self, x: f64) -> FormulaResult<f64> {
        if !x.is_finite() {
            return Err(FormulaError::Overflow(
                "curve input is not finite".to_string(),
            ));
        }
        if self.points.is_empty() {
            return Err(FormulaError::Overflow("curve has no points".to_string()));
        }
        let mut sorted: Vec<(f64, f64)> = self.points.clone();
        sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        if x <= sorted[0].0 {
            return Ok(sorted[0].1);
        }
        let last = sorted[sorted.len() - 1];
        if x >= last.0 {
            return Ok(last.1);
        }
        if self.interpolation == Interpolation::Step {
            let mut result = sorted[0].1;
            for point in &sorted {
                if x >= point.0 {
                    result = point.1;
                }
            }
            return Ok(result);
        }
        for window in sorted.windows(2) {
            let (x0, y0) = window[0];
            let (x1, y1) = window[1];
            if x >= x0 && x <= x1 {
                return Ok(match self.interpolation {
                    Interpolation::Step => y0,
                    Interpolation::Linear => {
                        if x1 == x0 {
                            y0
                        } else {
                            y0 + (y1 - y0) * (x - x0) / (x1 - x0)
                        }
                    }
                });
            }
        }
        Ok(last.1)
    }
}

#[derive(Debug, Clone)]
enum Token {
    Number(f64),
    Ident(String),
    Str(String),
    Op(&'static str),
    LParen,
    RParen,
    Comma,
}

fn tokenize(input: &str) -> FormulaResult<Vec<Token>> {
    let chars: Vec<char> = input.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        match c {
            '0'..='9' | '.' => {
                let start = i;
                let mut seen_dot = c == '.';
                i += 1;
                while i < chars.len() {
                    match chars[i] {
                        '0'..='9' => i += 1,
                        '.' if !seen_dot => {
                            seen_dot = true;
                            i += 1;
                        }
                        'e' | 'E' => {
                            i += 1;
                            if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
                                i += 1;
                            }
                            while i < chars.len() && chars[i].is_ascii_digit() {
                                i += 1;
                            }
                            break;
                        }
                        _ => break,
                    }
                }
                let text: String = chars[start..i].iter().collect();
                let value: f64 = text.parse().map_err(|_| FormulaError::Parse {
                    position: start,
                    message: format!("invalid number: {text}"),
                })?;
                tokens.push(Token::Number(value));
            }
            'a'..='z' | 'A'..='Z' | '_' => {
                let start = i;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                tokens.push(Token::Ident(chars[start..i].iter().collect()));
            }
            '"' => {
                let start = i;
                i += 1;
                let mut text = String::new();
                let mut closed = false;
                while i < chars.len() {
                    if chars[i] == '"' {
                        closed = true;
                        i += 1;
                        break;
                    }
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        i += 1;
                    }
                    text.push(chars[i]);
                    i += 1;
                }
                if !closed {
                    return Err(FormulaError::Parse {
                        position: start,
                        message: "unterminated string".to_string(),
                    });
                }
                tokens.push(Token::Str(text));
            }
            '(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            ',' => {
                tokens.push(Token::Comma);
                i += 1;
            }
            '!' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Op("!="));
                    i += 2;
                } else {
                    tokens.push(Token::Op("!"));
                    i += 1;
                }
            }
            '<' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Op("<="));
                    i += 2;
                } else {
                    tokens.push(Token::Op("<"));
                    i += 1;
                }
            }
            '>' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Op(">="));
                    i += 2;
                } else {
                    tokens.push(Token::Op(">"));
                    i += 1;
                }
            }
            '=' => {
                tokens.push(Token::Op("="));
                i += 1;
            }
            '+' | '-' | '*' | '/' | '%' => {
                let op: &'static str = match c {
                    '+' => "+",
                    '-' => "-",
                    '*' => "*",
                    '/' => "/",
                    _ => "%",
                };
                tokens.push(Token::Op(op));
                i += 1;
            }
            other => {
                return Err(FormulaError::Parse {
                    position: i,
                    message: format!("unexpected character: {other}"),
                });
            }
        }
    }
    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    nodes: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn bump(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.pos).cloned();
        if token.is_some() {
            self.pos += 1;
        }
        token
    }

    fn count_node(&mut self) -> FormulaResult<()> {
        self.nodes += 1;
        if self.nodes > MAX_FORMULA_NODES {
            return Err(FormulaError::LimitExceeded(format!(
                "formula exceeds {MAX_FORMULA_NODES} nodes"
            )));
        }
        Ok(())
    }

    fn parse_expr(&mut self, depth: usize) -> FormulaResult<Ast> {
        if depth > MAX_FORMULA_DEPTH {
            return Err(FormulaError::LimitExceeded(format!(
                "formula nesting exceeds {MAX_FORMULA_DEPTH}"
            )));
        }
        self.count_node()?;
        self.parse_or(depth)
    }

    fn eat_keyword(&mut self, word: &str) -> bool {
        match self.peek() {
            Some(Token::Ident(id)) if id == word => {
                self.pos += 1;
                true
            }
            _ => false,
        }
    }

    fn parse_or(&mut self, depth: usize) -> FormulaResult<Ast> {
        let mut left = self.parse_and(depth)?;
        while self.eat_keyword("or") {
            let right = self.parse_and(depth)?;
            self.count_node()?;
            left = Ast::Binary {
                op: BinOp::Or,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_and(&mut self, depth: usize) -> FormulaResult<Ast> {
        let mut left = self.parse_comparison(depth)?;
        while self.eat_keyword("and") {
            let right = self.parse_comparison(depth)?;
            self.count_node()?;
            left = Ast::Binary {
                op: BinOp::And,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_comparison(&mut self, depth: usize) -> FormulaResult<Ast> {
        let mut left = self.parse_additive(depth)?;
        loop {
            let op = match self.peek() {
                Some(Token::Op("=")) => BinOp::Eq,
                Some(Token::Op("!=")) => BinOp::Ne,
                Some(Token::Op("<")) => BinOp::Lt,
                Some(Token::Op("<=")) => BinOp::Le,
                Some(Token::Op(">")) => BinOp::Gt,
                Some(Token::Op(">=")) => BinOp::Ge,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_additive(depth)?;
            self.count_node()?;
            left = Ast::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_additive(&mut self, depth: usize) -> FormulaResult<Ast> {
        let mut left = self.parse_multiplicative(depth)?;
        loop {
            let op = match self.peek() {
                Some(Token::Op("+")) => BinOp::Add,
                Some(Token::Op("-")) => BinOp::Sub,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_multiplicative(depth)?;
            self.count_node()?;
            left = Ast::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self, depth: usize) -> FormulaResult<Ast> {
        let mut left = self.parse_unary(depth)?;
        loop {
            let op = match self.peek() {
                Some(Token::Op("*")) => BinOp::Mul,
                Some(Token::Op("/")) => BinOp::Div,
                Some(Token::Op("%")) => BinOp::Mod,
                _ => break,
            };
            self.pos += 1;
            let right = self.parse_unary(depth)?;
            self.count_node()?;
            left = Ast::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self, depth: usize) -> FormulaResult<Ast> {
        match self.peek().cloned() {
            Some(Token::Op("-")) => {
                self.pos += 1;
                self.count_node()?;
                Ok(Ast::Neg(Box::new(self.parse_unary(depth + 1)?)))
            }
            Some(Token::Op("!")) => {
                self.pos += 1;
                self.count_node()?;
                Ok(Ast::Not(Box::new(self.parse_unary(depth + 1)?)))
            }
            Some(Token::Ident(id)) if id == "not" => {
                self.pos += 1;
                self.count_node()?;
                Ok(Ast::Not(Box::new(self.parse_unary(depth + 1)?)))
            }
            _ => self.parse_primary(depth),
        }
    }

    fn parse_primary(&mut self, depth: usize) -> FormulaResult<Ast> {
        match self.bump() {
            Some(Token::Number(value)) => Ok(Ast::Number(value)),
            Some(Token::Str(text)) => Ok(Ast::Choice(text)),
            Some(Token::LParen) => {
                let inner = self.parse_expr(depth + 1)?;
                match self.bump() {
                    Some(Token::RParen) => Ok(inner),
                    _ => Err(FormulaError::Parse {
                        position: self.pos,
                        message: "expected closing parenthesis".to_string(),
                    }),
                }
            }
            Some(Token::Ident(name)) => {
                if name == "true" {
                    return Ok(Ast::Bool(true));
                }
                if name == "false" {
                    return Ok(Ast::Bool(false));
                }
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.pos += 1;
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Token::RParen)) {
                        loop {
                            args.push(self.parse_expr(depth + 1)?);
                            if matches!(self.peek(), Some(Token::Comma)) {
                                self.pos += 1;
                            } else {
                                break;
                            }
                        }
                    }
                    match self.bump() {
                        Some(Token::RParen) => {
                            self.count_node()?;
                            Ok(Ast::Call { name, args })
                        }
                        _ => Err(FormulaError::Parse {
                            position: self.pos,
                            message: "expected closing parenthesis".to_string(),
                        }),
                    }
                } else {
                    Ok(Ast::Variable(name))
                }
            }
            other => Err(FormulaError::Parse {
                position: self.pos,
                message: format!("expected a value, found {other:?}"),
            }),
        }
    }
}

pub fn parse(input: &str) -> FormulaResult<Ast> {
    if input.chars().count() > MAX_FORMULA_CHARS {
        return Err(FormulaError::LimitExceeded(format!(
            "formula exceeds {MAX_FORMULA_CHARS} characters"
        )));
    }
    let tokens = tokenize(input)?;
    if tokens.is_empty() {
        return Err(FormulaError::Parse {
            position: 0,
            message: "empty formula".to_string(),
        });
    }
    let mut parser = Parser {
        tokens,
        pos: 0,
        nodes: 0,
    };
    let ast = parser.parse_expr(0)?;
    if parser.pos != parser.tokens.len() {
        return Err(FormulaError::Parse {
            position: parser.pos,
            message: "unexpected trailing input".to_string(),
        });
    }
    Ok(ast)
}

fn type_mismatch(expected: &str, found: &Value) -> FormulaError {
    FormulaError::TypeMismatch {
        expected: expected.to_string(),
        found: found.type_name().to_string(),
    }
}

fn finite(value: f64) -> FormulaResult<Value> {
    if !value.is_finite() {
        return Err(FormulaError::Overflow(
            "numeric result is not finite".to_string(),
        ));
    }
    Ok(Value::Num(value))
}

fn eval_call(
    name: &str,
    args: &[Ast],
    vars: &dyn Fn(&str) -> FormulaResult<Value>,
    curves: &HashMap<String, Curve>,
) -> FormulaResult<Value> {
    if let Some(curve) = curves.get(name) {
        if args.len() != 1 {
            return Err(FormulaError::TypeMismatch {
                expected: format!("curve {name} with 1 argument"),
                found: format!("{} arguments", args.len()),
            });
        }
        let xv = eval(&args[0], vars, curves)?;
        let x = xv.as_num().ok_or_else(|| type_mismatch("number", &xv))?;
        return finite(curve.evaluate(x)?);
    }
    match name {
        "prop" => {
            if args.len() != 2 {
                return Err(FormulaError::TypeMismatch {
                    expected: "prop with 2 arguments".to_string(),
                    found: format!("{} arguments", args.len()),
                });
            }
            let instance = eval(&args[0], vars, curves)?;
            let property = eval(&args[1], vars, curves)?;
            let instance_id = match &instance {
                Value::Choice(s) => s.clone(),
                other => return Err(type_mismatch("entity reference or string", other)),
            };
            let property_name = match &property {
                Value::Choice(s) => s.clone(),
                other => return Err(type_mismatch("property name string", other)),
            };
            let lookup = ENTITY_CTX.with(|ctx| ctx.borrow().clone());
            let Some(lookup) = lookup else {
                return Err(FormulaError::UnknownName(
                    "prop (no entity context)".to_string(),
                ));
            };
            lookup(&instance_id, &property_name).ok_or_else(|| {
                FormulaError::UnknownName(format!(
                    "{property_name} (no such property on entity {instance_id})"
                ))
            })
        }
        "exists" => {
            if args.len() != 1 {
                return Err(FormulaError::TypeMismatch {
                    expected: "exists with 1 argument".to_string(),
                    found: format!("{} arguments", args.len()),
                });
            }
            let instance = eval(&args[0], vars, curves)?;
            let instance_id = match &instance {
                Value::Choice(s) => s.clone(),
                other => return Err(type_mismatch("entity reference or string", other)),
            };
            let lookup = ENTITY_CTX.with(|ctx| ctx.borrow().clone());
            let Some(lookup) = lookup else {
                return Err(FormulaError::UnknownName(
                    "exists (no entity context)".to_string(),
                ));
            };
            Ok(Value::Bool(lookup(&instance_id, "").is_some()))
        }
        "convert" => {
            if args.len() != 3 {
                return Err(FormulaError::TypeMismatch {
                    expected: "convert with 3 arguments".to_string(),
                    found: format!("{} arguments", args.len()),
                });
            }
            let value = eval(&args[0], vars, curves)?;
            let from = eval(&args[1], vars, curves)?;
            let to = eval(&args[2], vars, curves)?;
            let number = value
                .as_num()
                .ok_or_else(|| type_mismatch("number", &value))?;
            let from_unit = match &from {
                Value::Choice(s) => s.clone(),
                other => return Err(type_mismatch("unit string", other)),
            };
            let to_unit = match &to {
                Value::Choice(s) => s.clone(),
                other => return Err(type_mismatch("unit string", other)),
            };
            let units = UNIT_CTX.with(|ctx| ctx.borrow().clone());
            let Some(units) = units else {
                return Err(FormulaError::UnknownName(
                    "convert (no unit definitions)".to_string(),
                ));
            };
            finite(number * conversion_factor(&from_unit, &to_unit, &units)?)
        }
        "if" => {
            if args.len() != 3 {
                return Err(FormulaError::TypeMismatch {
                    expected: "if with 3 arguments".to_string(),
                    found: format!("{} arguments", args.len()),
                });
            }
            let cond = eval(&args[0], vars, curves)?;
            match cond.as_bool() {
                Some(true) => eval(&args[1], vars, curves),
                Some(false) => eval(&args[2], vars, curves),
                None => Err(type_mismatch("boolean", &cond)),
            }
        }
        "min" | "max" => {
            if args.is_empty() {
                return Err(FormulaError::TypeMismatch {
                    expected: format!("{name} with at least 1 argument"),
                    found: "0 arguments".to_string(),
                });
            }
            let mut values = Vec::new();
            for arg in args {
                let v = eval(arg, vars, curves)?;
                values.push(v.as_num().ok_or_else(|| type_mismatch("number", &v))?);
            }
            finite(if name == "min" {
                values.into_iter().fold(f64::INFINITY, f64::min)
            } else {
                values.into_iter().fold(f64::NEG_INFINITY, f64::max)
            })
        }
        "clamp" => {
            if args.len() != 3 {
                return Err(FormulaError::TypeMismatch {
                    expected: "clamp with 3 arguments".to_string(),
                    found: format!("{} arguments", args.len()),
                });
            }
            let x = eval(&args[0], vars, curves)?;
            let lo = eval(&args[1], vars, curves)?;
            let hi = eval(&args[2], vars, curves)?;
            let (x, lo, hi) = (
                x.as_num().ok_or_else(|| type_mismatch("number", &x))?,
                lo.as_num().ok_or_else(|| type_mismatch("number", &lo))?,
                hi.as_num().ok_or_else(|| type_mismatch("number", &hi))?,
            );
            if !lo.is_finite() || !hi.is_finite() || lo > hi {
                return Err(FormulaError::Overflow(
                    "clamp bounds are not finite or are inverted".to_string(),
                ));
            }
            finite(x.clamp(lo, hi))
        }
        "floor" | "ceil" | "round" | "abs" | "sqrt" | "log" | "exp" | "log10" | "sin" | "cos"
        | "tan" | "asin" | "acos" | "atan" => {
            if args.len() != 1 {
                return Err(FormulaError::TypeMismatch {
                    expected: format!("{name} with 1 argument"),
                    found: format!("{} arguments", args.len()),
                });
            }
            let v = eval(&args[0], vars, curves)?;
            let n = v.as_num().ok_or_else(|| type_mismatch("number", &v))?;
            finite(match name {
                "floor" => n.floor(),
                "ceil" => n.ceil(),
                "round" => n.round(),
                "abs" => n.abs(),
                "sqrt" => n.sqrt(),
                "log" => n.ln(),
                "log10" => n.log10(),
                "sin" => n.sin(),
                "cos" => n.cos(),
                "tan" => n.tan(),
                "asin" => n.asin(),
                "acos" => n.acos(),
                "atan" => n.atan(),
                _ => n.exp(),
            })
        }
        "atan2" => {
            if args.len() != 2 {
                return Err(FormulaError::TypeMismatch {
                    expected: "atan2 with 2 arguments".to_string(),
                    found: format!("{} arguments", args.len()),
                });
            }
            let y = eval(&args[0], vars, curves)?;
            let x = eval(&args[1], vars, curves)?;
            let y = y.as_num().ok_or_else(|| type_mismatch("number", &y))?;
            let x = x.as_num().ok_or_else(|| type_mismatch("number", &x))?;
            finite(y.atan2(x))
        }
        "pow" => {
            if args.len() != 2 {
                return Err(FormulaError::TypeMismatch {
                    expected: "pow with 2 arguments".to_string(),
                    found: format!("{} arguments", args.len()),
                });
            }
            let base = eval(&args[0], vars, curves)?;
            let exp = eval(&args[1], vars, curves)?;
            let base = base
                .as_num()
                .ok_or_else(|| type_mismatch("number", &base))?;
            let exp = exp.as_num().ok_or_else(|| type_mismatch("number", &exp))?;
            finite(base.powf(exp))
        }
        _ => Err(FormulaError::UnknownName(name.to_string())),
    }
}

pub fn eval(
    ast: &Ast,
    vars: &dyn Fn(&str) -> FormulaResult<Value>,
    curves: &HashMap<String, Curve>,
) -> FormulaResult<Value> {
    match ast {
        Ast::Number(v) => finite(*v),
        Ast::Bool(b) => Ok(Value::Bool(*b)),
        Ast::Choice(s) => Ok(Value::Choice(s.clone())),
        Ast::Variable(name) => vars(name),
        Ast::Neg(inner) => {
            let v = eval(inner, vars, curves)?;
            let n = v.as_num().ok_or_else(|| type_mismatch("number", &v))?;
            finite(-n)
        }
        Ast::Not(inner) => {
            let v = eval(inner, vars, curves)?;
            let b = v.as_bool().ok_or_else(|| type_mismatch("boolean", &v))?;
            Ok(Value::Bool(!b))
        }
        Ast::Call { name, args } => eval_call(name, args, vars, curves),
        Ast::Binary { op, left, right } => match op {
            BinOp::And => {
                let l = eval(left, vars, curves)?;
                let lb = l.as_bool().ok_or_else(|| type_mismatch("boolean", &l))?;
                if !lb {
                    return Ok(Value::Bool(false));
                }
                let r = eval(right, vars, curves)?;
                let rb = r.as_bool().ok_or_else(|| type_mismatch("boolean", &r))?;
                Ok(Value::Bool(rb))
            }
            BinOp::Or => {
                let l = eval(left, vars, curves)?;
                let lb = l.as_bool().ok_or_else(|| type_mismatch("boolean", &l))?;
                if lb {
                    return Ok(Value::Bool(true));
                }
                let r = eval(right, vars, curves)?;
                let rb = r.as_bool().ok_or_else(|| type_mismatch("boolean", &r))?;
                Ok(Value::Bool(rb))
            }
            BinOp::Eq | BinOp::Ne => {
                let l = eval(left, vars, curves)?;
                let r = eval(right, vars, curves)?;
                if std::mem::discriminant(&l) != std::mem::discriminant(&r) {
                    return Err(type_mismatch(l.type_name(), &r));
                }
                let equal = l == r;
                Ok(Value::Bool(if *op == BinOp::Eq { equal } else { !equal }))
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let l = eval(left, vars, curves)?;
                let r = eval(right, vars, curves)?;
                let (ln, rn) = (
                    l.as_num().ok_or_else(|| type_mismatch("number", &l))?,
                    r.as_num().ok_or_else(|| type_mismatch("number", &r))?,
                );
                Ok(Value::Bool(match op {
                    BinOp::Lt => ln < rn,
                    BinOp::Le => ln <= rn,
                    BinOp::Gt => ln > rn,
                    _ => ln >= rn,
                }))
            }
            _ => {
                let l = eval(left, vars, curves)?;
                let r = eval(right, vars, curves)?;
                let (ln, rn) = (
                    l.as_num().ok_or_else(|| type_mismatch("number", &l))?,
                    r.as_num().ok_or_else(|| type_mismatch("number", &r))?,
                );
                finite(match op {
                    BinOp::Add => ln + rn,
                    BinOp::Sub => ln - rn,
                    BinOp::Mul => ln * rn,
                    BinOp::Div => {
                        if rn == 0.0 {
                            return Err(FormulaError::DivideByZero);
                        }
                        ln / rn
                    }
                    BinOp::Mod => {
                        if rn == 0.0 {
                            return Err(FormulaError::DivideByZero);
                        }
                        ln % rn
                    }
                    _ => unreachable!(),
                })
            }
        },
    }
}

pub fn collect_variables(ast: &Ast, out: &mut Vec<String>) {
    match ast {
        Ast::Variable(name) => out.push(name.clone()),
        Ast::Neg(inner) | Ast::Not(inner) => collect_variables(inner, out),
        Ast::Binary { left, right, .. } => {
            collect_variables(left, out);
            collect_variables(right, out);
        }
        Ast::Call { args, .. } => {
            for arg in args {
                collect_variables(arg, out);
            }
        }
        Ast::Number(_) | Ast::Bool(_) | Ast::Choice(_) => {}
    }
}

pub fn eval_formula(
    text: &str,
    vars: &dyn Fn(&str) -> FormulaResult<Value>,
    curves: &HashMap<String, Curve>,
) -> FormulaResult<Value> {
    let ast = parse(text)?;
    eval(&ast, vars, curves)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars_from(pairs: &[(&str, Value)]) -> impl Fn(&str) -> FormulaResult<Value> + use<> {
        let map: HashMap<String, Value> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        move |name: &str| {
            map.get(name)
                .cloned()
                .ok_or_else(|| FormulaError::UnknownName(name.to_string()))
        }
    }

    fn num(text: &str) -> f64 {
        let empty: HashMap<String, Curve> = HashMap::new();
        eval_formula(text, &vars_from(&[]), &empty)
            .unwrap()
            .as_num()
            .unwrap()
    }

    #[test]
    fn arithmetic_precedence_and_parens() {
        assert_eq!(num("1 + 2 * 3"), 7.0);
        assert_eq!(num("(1 + 2) * 3"), 9.0);
        assert_eq!(num("10 / 4"), 2.5);
        assert_eq!(num("-3 + 1"), -2.0);
        assert_eq!(num("10 % 3"), 1.0);
    }

    #[test]
    fn variables_and_comparisons() {
        let vars = vars_from(&[
            ("level", Value::Num(3.0)),
            ("season", Value::Choice("winter".to_string())),
        ]);
        let curves: HashMap<String, Curve> = HashMap::new();
        let v = eval_formula("level >= 3 and season = \"winter\"", &vars, &curves).unwrap();
        assert_eq!(v, Value::Bool(true));
        let v = eval_formula("not false", &vars, &curves).unwrap();
        assert_eq!(v, Value::Bool(true));
    }

    #[test]
    fn functions_round_clamp_and_lazy_if() {
        assert_eq!(num("round(2.5)"), 3.0);
        assert_eq!(num("round(-2.5)"), -3.0);
        assert_eq!(num("clamp(15, 0, 10)"), 10.0);
        assert_eq!(num("min(3, 1, 2)"), 1.0);
        assert_eq!(num("max(3, 1, 2)"), 3.0);
        assert_eq!(num("if(true, 1, 1 / 0)"), 1.0);
        assert_eq!(num("floor(-1.5)"), -2.0);
        assert_eq!(num("ceil(-1.5)"), -1.0);
        assert_eq!(num("pow(2, 10)"), 1024.0);
    }

    #[test]
    fn curves_step_and_linear_clamp() {
        let mut curves = HashMap::new();
        curves.insert(
            "xp_curve".to_string(),
            Curve {
                points: vec![(1.0, 0.0), (5.0, 100.0), (10.0, 300.0)],
                interpolation: Interpolation::Linear,
            },
        );
        let vars = vars_from(&[]);
        assert_eq!(
            eval_formula("xp_curve(3) + 0", &vars, &curves)
                .unwrap()
                .as_num()
                .unwrap(),
            50.0
        );
        assert_eq!(
            eval_formula("xp_curve(99)", &vars, &curves)
                .unwrap()
                .as_num()
                .unwrap(),
            300.0
        );
        curves.insert(
            "step_curve".to_string(),
            Curve {
                points: vec![(1.0, 10.0), (5.0, 20.0)],
                interpolation: Interpolation::Step,
            },
        );
        assert_eq!(
            eval_formula("step_curve(4)", &vars, &curves)
                .unwrap()
                .as_num()
                .unwrap(),
            10.0
        );
        assert_eq!(
            eval_formula("step_curve(5)", &vars, &curves)
                .unwrap()
                .as_num()
                .unwrap(),
            20.0
        );
    }

    #[test]
    fn trig_and_log10_evaluate() {
        let empty: HashMap<String, Curve> = HashMap::new();
        let near = |text: &str, expected: f64| {
            let got = eval_formula(text, &vars_from(&[]), &empty)
                .unwrap()
                .as_num()
                .unwrap();
            assert!(
                (got - expected).abs() < 1e-12,
                "{text}: {got} vs {expected}"
            );
        };
        near("sin(0)", 0.0);
        near("cos(0)", 1.0);
        near("tan(0)", 0.0);
        near("asin(1)", std::f64::consts::FRAC_PI_2);
        near("acos(1)", 0.0);
        near("atan(1)", std::f64::consts::FRAC_PI_4);
        near("atan2(1, 1)", std::f64::consts::FRAC_PI_4);
        near("sin(asin(0.5))", 0.5);
        near("log10(1000)", 3.0);
        near("if(true, 1, missing)", 1.0);
        near("if(false, missing, 2)", 2.0);
    }

    #[test]
    fn errors_are_structured() {
        let empty: HashMap<String, Curve> = HashMap::new();
        assert!(matches!(
            eval_formula("missing + 1", &vars_from(&[]), &empty),
            Err(FormulaError::UnknownName(_))
        ));
        assert!(matches!(
            eval_formula("1 / 0", &vars_from(&[]), &empty),
            Err(FormulaError::DivideByZero)
        ));
        assert!(matches!(
            eval_formula("true + 1", &vars_from(&[]), &empty),
            Err(FormulaError::TypeMismatch { .. })
        ));
        assert!(matches!(
            eval_formula("exp(1000)", &vars_from(&[]), &empty),
            Err(FormulaError::Overflow(_))
        ));
        assert!(matches!(
            eval_formula("sqrt(-1)", &vars_from(&[]), &empty),
            Err(FormulaError::Overflow(_))
        ));
        assert!(matches!(
            eval_formula("clamp(1, 10, 0)", &vars_from(&[]), &empty),
            Err(FormulaError::Overflow(_))
        ));
        assert!(parse("1 +").is_err());
        assert!(parse("(1").is_err());
        assert!(parse("").is_err());
        assert!(parse("1 2").is_err());
    }

    #[test]
    fn limits_are_enforced() {
        let long = "1".repeat(501);
        assert!(matches!(parse(&long), Err(FormulaError::LimitExceeded(_))));
        let deep = format!("{}1{}", "(".repeat(40), ")".repeat(40));
        assert!(matches!(parse(&deep), Err(FormulaError::LimitExceeded(_))));
        let many = (0..300).map(|_| "1").collect::<Vec<_>>().join("+");
        assert!(matches!(parse(&many), Err(FormulaError::LimitExceeded(_))));
    }
}
