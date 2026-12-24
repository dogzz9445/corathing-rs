//! 값을 잇는 식: `(a + b) / 2`, `온도 > 28 and 창문`, `if(전원, "켜짐", "꺼짐")`. 계산 데이터소스가 쓴다.
//!
//! - 이름은 값 하나를 가리킨다. 한글도 되고, 글자로 시작해서 글자·숫자·`_` 만 쓴다.
//! - 셈 `+ - * / %`, 비교 `= != < <= > >=`, 논리 `and or not` (`&& || !` 도 된다), 묶기 `( )`.
//! - 글은 `"…"` 나 `'…'`, 참거짓은 `true false 참 거짓`. 글에 `+` 를 하면 이어 붙인다.
//! - 함수: [`FUNCTIONS`]. 참거짓은 셈에서 1 과 0 이고, 숫자는 논리에서 0 만 거짓이다.

use std::ops::Range;

use crate::live::{Value, ValueKind, format_at};

/// (이름, 가장 적은 인자 수, 가장 많은 인자 수).
pub const FUNCTIONS: [(&str, usize, usize); 8] =
    [("if", 3, 3), ("min", 1, MANY), ("max", 1, MANY), ("avg", 1, MANY), ("abs", 1, 1), ("round", 1, 2), ("floor", 1, 1), ("ceil", 1, 1)];
const MANY: usize = usize::MAX;

/// 이보다 긴 식이나 깊이 묶은 식은 읽지 않는다. 손으로 고친 파일 때문에 앱이 꺼지지 않게 한다.
const MAX_LENGTH: usize = 2000;
const MAX_TOKENS: usize = 400;
const MAX_DEPTH: usize = 30;

const WORDS: [&str; 7] = ["and", "or", "not", "true", "false", "참", "거짓"];

/// 식에서 쓸 수 있는 이름인가.
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(char::is_alphabetic) && chars.all(is_name_char) && !WORDS.contains(&name)
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// 식에 나오는 이름 `from` 을 `to` 로 바꾼 식. 따옴표 안의 글과 같은 이름의 함수는 그대로 둔다. 적다 만 식도 된다.
/// 바꿀 것이 없거나, `to` 라는 이름이 이미 나와서 둘을 가릴 수 없게 되면 None.
pub fn rename(text: &str, from: &str, to: &str) -> Option<String> {
    let tokens = placed_tokens(text).ok()?;
    let is_called = |i: usize| tokens.get(i + 1).is_some_and(|(next, _)| *next == Token::Open);
    let places = |wanted: &str| -> Vec<Range<usize>> {
        let named = tokens.iter().enumerate().filter(|(i, (token, _))| matches!(token, Token::Name(name) if name == wanted) && !is_called(*i));
        named.map(|(_, (_, place))| place.clone()).collect()
    };
    let found = places(from);
    if found.is_empty() || !places(to).is_empty() {
        return None;
    }
    let mut out = text.to_string();
    for place in found.into_iter().rev() {
        out.replace_range(place, to);
    }
    Some(out)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Formula(Expr);

#[derive(Debug, Clone, PartialEq)]
enum Expr {
    Is(Value),
    Name(String),
    Minus(Box<Expr>),
    Not(Box<Expr>),
    Two(Op, Box<Expr>, Box<Expr>),
    Call(&'static str, Vec<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Or,
    And,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    More,
    MoreEqual,
    Add,
    Subtract,
    Multiply,
    Divide,
    Rest,
}

impl Formula {
    pub fn parse(text: &str) -> Result<Formula, String> {
        if text.chars().count() > MAX_LENGTH {
            return Err("식이 너무 길어요".into());
        }
        let mut parser = Parser { tokens: tokens(text)?, at: 0, depth: 0 };
        if parser.tokens.len() > MAX_TOKENS {
            return Err("식이 너무 길어요".into());
        }
        if parser.tokens.is_empty() {
            return Err("식을 적어 주세요".into());
        }
        let expr = parser.any()?;
        match parser.next() {
            None => Ok(Formula(expr)),
            Some(extra) => Err(format!("{} 앞에 무엇을 할지 빠졌어요", extra.shown())),
        }
    }

    /// 식에 나오는 이름들. 겹치는 것은 한 번만.
    pub fn names(&self) -> Vec<&str> {
        let mut found = Vec::new();
        self.0.names(&mut found);
        found
    }

    /// 이름마다 값을 받아 계산한다. 이름 하나라도 [`Value::Empty`](해당 없음)이면 결과도 그렇다.
    pub fn eval(&self, value_of: &dyn Fn(&str) -> Result<Value, String>) -> Result<Value, String> {
        for name in self.names() {
            if value_of(name)? == Value::Empty {
                return Ok(Value::Empty);
            }
        }
        self.0.eval(value_of)
    }

    /// 결과의 종류. 이름의 종류를 아직 몰라서 정할 수 없으면 None.
    pub fn kind(&self, kind_of: &dyn Fn(&str) -> Option<ValueKind>) -> Option<ValueKind> {
        self.0.kind(kind_of)
    }
}

impl Expr {
    fn names<'a>(&'a self, found: &mut Vec<&'a str>) {
        match self {
            Expr::Is(_) => {}
            Expr::Name(name) => {
                if !found.contains(&name.as_str()) {
                    found.push(name);
                }
            }
            Expr::Minus(a) | Expr::Not(a) => a.names(found),
            Expr::Two(_, a, b) => {
                a.names(found);
                b.names(found);
            }
            Expr::Call(_, args) => args.iter().for_each(|a| a.names(found)),
        }
    }

    fn eval(&self, value_of: &dyn Fn(&str) -> Result<Value, String>) -> Result<Value, String> {
        let truth = |e: &Expr| truth(&e.eval(value_of)?);
        match self {
            Expr::Is(value) => Ok(value.clone()),
            Expr::Name(name) => value_of(name),
            Expr::Minus(a) => finite(-number(&a.eval(value_of)?)?),
            Expr::Not(a) => Ok(Value::Boolean(!truth(a)?)),
            Expr::Two(Op::Or, a, b) => Ok(Value::Boolean(truth(a)? || truth(b)?)),
            Expr::Two(Op::And, a, b) => Ok(Value::Boolean(truth(a)? && truth(b)?)),
            Expr::Two(op, a, b) => two(*op, &a.eval(value_of)?, &b.eval(value_of)?),
            Expr::Call("if", args) => if truth(&args[0])? { &args[1] } else { &args[2] }.eval(value_of),
            Expr::Call(name, args) => {
                let args = args.iter().map(|a| number(&a.eval(value_of)?)).collect::<Result<Vec<f64>, String>>()?;
                finite(call(name, &args))
            }
        }
    }

    fn kind(&self, kind_of: &dyn Fn(&str) -> Option<ValueKind>) -> Option<ValueKind> {
        match self {
            Expr::Is(value) => value.kind(),
            Expr::Name(name) => kind_of(name),
            Expr::Minus(_) => Some(ValueKind::Number),
            Expr::Not(_) => Some(ValueKind::Boolean),
            Expr::Two(Op::Add, a, b) => match (a.kind(kind_of), b.kind(kind_of)) {
                (Some(ValueKind::Text), _) | (_, Some(ValueKind::Text)) => Some(ValueKind::Text),
                (Some(_), Some(_)) => Some(ValueKind::Number),
                _ => None,
            },
            Expr::Two(Op::Subtract | Op::Multiply | Op::Divide | Op::Rest, ..) => Some(ValueKind::Number),
            Expr::Two(..) => Some(ValueKind::Boolean),
            Expr::Call("if", args) => args[1].kind(kind_of).or_else(|| args[2].kind(kind_of)),
            Expr::Call(..) => Some(ValueKind::Number),
        }
    }
}

/// 셈에 쓸 숫자.
fn number(value: &Value) -> Result<f64, String> {
    match value {
        Value::Number(_) | Value::Boolean(_) => Ok(value.as_f64()),
        other => Err(format!("{} 값으로는 셈할 수 없어요", label(other))),
    }
}

fn truth(value: &Value) -> Result<bool, String> {
    value.as_bool().ok_or_else(|| format!("{} 값은 참거짓으로 볼 수 없어요", label(value)))
}

fn label(value: &Value) -> &'static str {
    value.kind().map_or("없는", ValueKind::label)
}

fn finite(n: f64) -> Result<Value, String> {
    if n.is_finite() { Ok(Value::Number(n)) } else { Err("계산할 수 없는 수예요".into()) }
}

/// 이어 붙일 글.
fn written(value: &Value) -> Result<String, String> {
    match value {
        Value::Time(_) => Err("시각은 글에 붙일 수 없어요".into()),
        other => Ok(format_at(Some(other), None, None, 0, 0)),
    }
}

fn two(op: Op, a: &Value, b: &Value) -> Result<Value, String> {
    match op {
        Op::Add if matches!(a, Value::Text(_)) || matches!(b, Value::Text(_)) => return Ok(Value::Text(written(a)? + &written(b)?)),
        // 두 시각의 차이는 초.
        Op::Subtract => {
            if let (Value::Time(a), Value::Time(b)) = (a, b) {
                return finite(*a as f64 - *b as f64);
            }
        }
        Op::Equal | Op::NotEqual | Op::Less | Op::LessEqual | Op::More | Op::MoreEqual => return compare(op, a, b),
        _ => {}
    }
    let (a, b) = (number(a)?, number(b)?);
    if matches!(op, Op::Divide | Op::Rest) && b == 0.0 {
        return Err("0 으로 나눌 수 없어요".into());
    }
    finite(match op {
        Op::Add => a + b,
        Op::Subtract => a - b,
        Op::Multiply => a * b,
        Op::Divide => a / b,
        _ => a.rem_euclid(b),
    })
}

fn compare(op: Op, a: &Value, b: &Value) -> Result<Value, String> {
    let order = match (a, b) {
        (Value::Text(a), Value::Text(b)) => Some(a.cmp(b)),
        (Value::Time(a), Value::Time(b)) => Some(a.cmp(b)),
        (Value::Number(_) | Value::Boolean(_), Value::Number(_) | Value::Boolean(_)) => a.as_f64().partial_cmp(&b.as_f64()),
        _ => return Err(format!("{} 값과 {} 값은 견줄 수 없어요", label(a), label(b))),
    };
    let order = order.ok_or("숫자가 아닌 값은 견줄 수 없어요")?;
    Ok(Value::Boolean(match op {
        Op::Equal => order.is_eq(),
        Op::NotEqual => order.is_ne(),
        Op::Less => order.is_lt(),
        Op::LessEqual => order.is_le(),
        Op::More => order.is_gt(),
        _ => order.is_ge(),
    }))
}

fn call(name: &str, args: &[f64]) -> f64 {
    let first = args[0];
    match name {
        "min" => args.iter().copied().fold(f64::INFINITY, f64::min),
        "max" => args.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        "avg" => args.iter().sum::<f64>() / args.len() as f64,
        "abs" => first.abs(),
        "floor" => first.floor(),
        "ceil" => first.ceil(),
        _ => {
            let scale = 10f64.powi(args.get(1).map_or(0, |digits| digits.clamp(-10.0, 10.0) as i32));
            (first * scale).round() / scale
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Value(Value),
    Name(String),
    Op(Op),
    Not,
    /// `!`. `not` 과 달리 바로 뒤의 것 하나만 뒤집는다.
    Bang,
    Open,
    Close,
    Comma,
}

impl Token {
    fn shown(&self) -> String {
        match self {
            Token::Value(value) => format!("'{}'", value.to_arg()),
            Token::Name(name) => format!("'{name}'"),
            Token::Op(op) => format!("'{}'", OPS.iter().find(|(_, o)| o == op).map_or("", |(text, _)| text)),
            Token::Not => "'not'".into(),
            Token::Bang => "'!'".into(),
            Token::Open => "'('".into(),
            Token::Close => "')'".into(),
            Token::Comma => "','".into(),
        }
    }
}

/// 긴 것이 먼저다. 같은 뜻이 여러 개면 처음 것으로 보인다.
const OPS: [(&str, Op); 17] = [
    ("||", Op::Or),
    ("&&", Op::And),
    ("==", Op::Equal),
    ("!=", Op::NotEqual),
    ("<>", Op::NotEqual),
    ("<=", Op::LessEqual),
    (">=", Op::MoreEqual),
    ("=", Op::Equal),
    ("<", Op::Less),
    (">", Op::More),
    ("+", Op::Add),
    ("-", Op::Subtract),
    ("*", Op::Multiply),
    ("×", Op::Multiply),
    ("/", Op::Divide),
    ("÷", Op::Divide),
    ("%", Op::Rest),
];

fn tokens(text: &str) -> Result<Vec<Token>, String> {
    Ok(placed_tokens(text)?.into_iter().map(|(token, _)| token).collect())
}

/// 조각마다 식의 어느 자리에 있는지도 준다.
fn placed_tokens(text: &str) -> Result<Vec<(Token, Range<usize>)>, String> {
    let mut out = Vec::new();
    let mut rest = text.trim_start();
    while let Some(c) = rest.chars().next() {
        let (token, length) = if c.is_ascii_digit() || c == '.' {
            let length = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
            let n = rest[..length].parse::<f64>().map_err(|_| format!("'{}' 는 숫자가 아니에요", &rest[..length]))?;
            (Token::Value(finite(n)?), length)
        } else if c == '"' || c == '\'' {
            let end = rest[1..].find(c).ok_or("글을 닫는 따옴표가 없어요")?;
            (Token::Value(Value::Text(rest[1..end + 1].into())), end + 2)
        } else if c.is_alphabetic() {
            let length = rest.find(|c| !is_name_char(c)).unwrap_or(rest.len());
            (word(&rest[..length]), length)
        } else if let Some((text, op)) = OPS.iter().find(|(text, _)| rest.starts_with(text)) {
            (Token::Op(*op), text.len())
        } else {
            let token = match c {
                '!' => Token::Bang,
                '(' => Token::Open,
                ')' => Token::Close,
                ',' => Token::Comma,
                _ => return Err(format!("'{c}' 는 식에 쓸 수 없어요")),
            };
            (token, c.len_utf8())
        };
        let start = text.len() - rest.len();
        out.push((token, start..start + length));
        rest = rest[length..].trim_start();
    }
    Ok(out)
}

fn word(text: &str) -> Token {
    match text {
        "and" => Token::Op(Op::And),
        "or" => Token::Op(Op::Or),
        "not" => Token::Not,
        "true" | "참" => Token::Value(Value::Boolean(true)),
        "false" | "거짓" => Token::Value(Value::Boolean(false)),
        name => Token::Name(name.into()),
    }
}

/// 먼저 묶는 것이 뒤에 있다. 같은 줄의 것은 왼쪽부터 한다.
const LEVELS: [&[Op]; 5] = [
    &[Op::Or],
    &[Op::And],
    &[Op::Equal, Op::NotEqual, Op::Less, Op::LessEqual, Op::More, Op::MoreEqual],
    &[Op::Add, Op::Subtract],
    &[Op::Multiply, Op::Divide, Op::Rest],
];
const COMPARE: usize = 2;

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn next(&mut self) -> Option<Token> {
        self.at += 1;
        self.tokens.get(self.at - 1).cloned()
    }

    /// 다음 것이 `token` 이면 지나간다.
    fn skip(&mut self, token: &Token) -> bool {
        let same = self.peek() == Some(token);
        self.at += usize::from(same);
        same
    }

    /// 안쪽을 읽는다. 너무 깊으면 그만둔다.
    fn deeper<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<T, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("식을 너무 깊이 묶었어요".into());
        }
        let out = read(self);
        self.depth -= 1;
        out
    }

    fn any(&mut self) -> Result<Expr, String> {
        self.deeper(|p| p.level(0))
    }

    fn level(&mut self, level: usize) -> Result<Expr, String> {
        if level == LEVELS.len() {
            return self.single();
        }
        if level == COMPARE && self.skip(&Token::Not) {
            return Ok(Expr::Not(Box::new(self.deeper(|p| p.level(COMPARE))?)));
        }
        let mut left = self.level(level + 1)?;
        let mut count = 0;
        while let Some(Token::Op(op)) = self.peek().filter(|t| matches!(t, Token::Op(op) if LEVELS[level].contains(op))) {
            let op = *op;
            count += 1;
            if level == COMPARE && count > 1 {
                return Err("비교는 한 번에 하나만 해요. 'a > 1 and a < 5' 처럼 적어 주세요".into());
            }
            self.at += 1;
            left = Expr::Two(op, Box::new(left), Box::new(self.level(level + 1)?));
        }
        Ok(left)
    }

    /// 값, 이름, 함수, 묶은 것 하나.
    fn single(&mut self) -> Result<Expr, String> {
        match self.next() {
            None => Err("식이 끝나지 않았어요".into()),
            Some(Token::Value(value)) => Ok(Expr::Is(value)),
            Some(Token::Op(Op::Subtract)) => Ok(Expr::Minus(Box::new(self.deeper(Self::single)?))),
            Some(Token::Bang) => Ok(Expr::Not(Box::new(self.deeper(Self::single)?))),
            Some(Token::Open) => {
                let inside = self.any()?;
                self.close()?;
                Ok(inside)
            }
            Some(Token::Name(name)) if self.skip(&Token::Open) => self.call(&name),
            Some(Token::Name(name)) => Ok(Expr::Name(name)),
            Some(other) => Err(format!("{} 앞에 값이 빠졌어요", other.shown())),
        }
    }

    fn close(&mut self) -> Result<(), String> {
        if self.skip(&Token::Close) { Ok(()) } else { Err("닫는 괄호가 없어요".into()) }
    }

    fn call(&mut self, name: &str) -> Result<Expr, String> {
        let known = FUNCTIONS.iter().find(|(known, ..)| *known == name);
        let (name, least, most) = *known.ok_or_else(|| format!("'{name}' 라는 함수가 없어요"))?;
        let mut args = Vec::new();
        if self.peek() != Some(&Token::Close) {
            args.push(self.any()?);
            while self.skip(&Token::Comma) {
                args.push(self.any()?);
            }
        }
        self.close()?;
        if (least..=most).contains(&args.len()) {
            return Ok(Expr::Call(name, args));
        }
        Err(match most {
            MANY => format!("{name} 에는 값이 {least}개보다 적을 수 없어요"),
            _ if least == most => format!("{name} 에는 값이 {least}개 있어야 해요"),
            _ => format!("{name} 에는 값이 {least}~{most}개 있어야 해요"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(name: &str) -> Result<Value, String> {
        Ok(match name {
            "a" => Value::Number(20.0),
            "b" => Value::Number(30.0),
            "켬" => Value::Boolean(true),
            "장면" => Value::Text("게임".into()),
            "시작" => Value::Time(1000),
            "끝" => Value::Time(1090),
            "없음" => Value::Empty,
            other => return Err(format!("{other}?")),
        })
    }

    fn run(text: &str) -> Result<Value, String> {
        Formula::parse(text)?.eval(&value)
    }

    fn n(text: &str) -> f64 {
        run(text).unwrap().as_f64()
    }

    fn yes(text: &str) -> bool {
        run(text).unwrap() == Value::Boolean(true)
    }

    #[test]
    fn calculates_in_the_usual_order() {
        assert_eq!(n("1 + 2 * 3"), 7.0);
        assert_eq!(n("(a + b) / 2"), 25.0);
        assert_eq!(n("10 - 3 - 2"), 5.0);
        assert_eq!(n("-a + 5"), -15.0);
        assert_eq!(n("3 - -2"), 5.0);
        assert_eq!(n("-7 % 5"), 3.0);
        assert_eq!(n(".5 × 4 ÷ 2"), 1.0);
        assert_eq!(n("켬 + 켬"), 2.0, "참은 1");
    }

    #[test]
    fn compares_and_joins_conditions() {
        assert!(yes("a > 10 and b <= 30"));
        assert!(yes("a = 20 && b != 20"));
        assert!(yes("a > 100 or 켬"));
        assert!(yes("not a > 100"));
        assert!(yes("not not 켬"));
        assert!(!yes("!켬"));
        assert!(yes("!켬 = 거짓"));
        assert!(yes("장면 = \"게임\""));
        assert!(yes("끝 > 시작 and 끝 - 시작 = 90"));
        assert_eq!(run("1 < a < 30"), Err("비교는 한 번에 하나만 해요. 'a > 1 and a < 5' 처럼 적어 주세요".into()));
    }

    #[test]
    fn has_a_few_functions() {
        assert_eq!((n("min(a, b)"), n("max(a, b, 99)"), n("avg(a, b)")), (20.0, 99.0, 25.0));
        assert_eq!((n("abs(-2)"), n("round(2.345, 1)"), n("round(2.5)"), n("floor(2.9)"), n("ceil(2.1)")), (2.0, 2.3, 3.0, 2.0, 3.0));
        assert_eq!(run("if(a > 28, '더움', '괜찮음')"), Ok(Value::Text("괜찮음".into())));
        assert_eq!(run("'지금 ' + a + '도'"), Ok(Value::Text("지금 20도".into())));
        // 고르지 않은 쪽은 계산하지 않는다.
        assert_eq!(n("if(a = 0, 0, b / a)"), 1.5);
        assert_eq!(n("if(켬, 1, 1 / 0)"), 1.0);
    }

    #[test]
    fn says_what_is_wrong() {
        for (text, problem) in [
            ("", "식을 적어 주세요"),
            ("a +", "식이 끝나지 않았어요"),
            ("(a + b", "닫는 괄호가 없어요"),
            ("a b", "'b' 앞에 무엇을 할지 빠졌어요"),
            ("a + * b", "'*' 앞에 값이 빠졌어요"),
            ("a # b", "'#' 는 식에 쓸 수 없어요"),
            ("'열림", "글을 닫는 따옴표가 없어요"),
            ("1.2.3", "'1.2.3' 는 숫자가 아니에요"),
            ("sin(a)", "'sin' 라는 함수가 없어요"),
            ("if(a, 1)", "if 에는 값이 3개 있어야 해요"),
            ("round()", "round 에는 값이 1~2개 있어야 해요"),
            ("a / 0", "0 으로 나눌 수 없어요"),
            ("장면 * 2", "글자 값으로는 셈할 수 없어요"),
            ("장면 = 2", "글자 값과 숫자 값은 견줄 수 없어요"),
            ("장면 and 켬", "글자 값은 참거짓으로 볼 수 없어요"),
            ("모름 + 1", "모름?"),
        ] {
            assert_eq!(run(text), Err(problem.into()), "{text}");
        }
    }

    #[test]
    fn too_deep_or_long_is_refused_instead_of_crashing() {
        // 스레드의 스택이 작아도 된다.
        let small = std::thread::Builder::new().stack_size(512 * 1024);
        small.spawn(refuses_too_much).unwrap().join().unwrap();
    }

    fn refuses_too_much() {
        for text in ["(".repeat(1000), "-".repeat(1000), "not ".repeat(400), "!".repeat(1000), "if(".repeat(600), "1+".repeat(5000), "1+".repeat(900) + "1"] {
            assert!(Formula::parse(&text).is_err());
        }
        assert_eq!(n(&("1+".repeat(190) + "1")), 191.0);
        assert_eq!(n(&("(1+".repeat(28) + "1" + &")".repeat(28))), 29.0);
    }

    #[test]
    fn nothing_in_nothing_out() {
        assert_eq!(run("없음 + a"), Ok(Value::Empty));
        assert_eq!(run("if(켬, a, 없음)"), Ok(Value::Empty));
    }

    #[test]
    fn renames_only_the_name_itself() {
        let to_temperature = |text: &str| rename(text, "a", "온도");
        assert_eq!(to_temperature(" (a + b)/2 -a").unwrap(), " (온도 + b)/2 -온도");
        assert_eq!(to_temperature("if(a > 1, 'a', \"a b\") + ab + a1").unwrap(), "if(온도 > 1, 'a', \"a b\") + ab + a1");
        assert_eq!(rename("max(max, 1) + 2max", "max", "가장").unwrap(), "max(가장, 1) + 2가장");
        assert_eq!(to_temperature("a *").unwrap(), "온도 *", "적다 만 식");
        assert_eq!(to_temperature("b + 1"), None);
        assert_eq!(to_temperature("a + 온도"), None, "둘이 섞이면 되돌릴 수 없다");
        assert_eq!(to_temperature("a + 'b"), None);
    }

    #[test]
    fn knows_its_names_and_kind() {
        let kind_of = |name: &str| value(name).ok().and_then(|v| v.kind());
        for (text, kind) in [
            ("a", Some(ValueKind::Number)),
            ("장면", Some(ValueKind::Text)),
            ("a > 모름", Some(ValueKind::Boolean)),
            ("모름 / 2", Some(ValueKind::Number)),
            ("모름 + 1", None),
            ("모름 + '도'", Some(ValueKind::Text)),
            ("if(모름, 모름, 켬)", Some(ValueKind::Boolean)),
            ("없음", None),
        ] {
            assert_eq!(Formula::parse(text).unwrap().kind(&kind_of), kind, "{text}");
        }
        assert_eq!(Formula::parse("a + max(b, a) - 온도_1").unwrap().names(), ["a", "b", "온도_1"]);
        assert!(valid_name("온도_1") && valid_name("a") && valid_name("min"));
        assert!(!valid_name("1a") && !valid_name("") && !valid_name("a b") && !valid_name("and") && !valid_name("참") && !valid_name("a.b"));
    }
}
