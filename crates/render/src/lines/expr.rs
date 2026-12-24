//! The contour expression language (principia_lines.md §4.1): `+ − × / ^`, `abs sqrt log exp min max atan2 acos`,
//! comparisons that give 0 or 1, and variables the caller names. It is total: a value that is not finite is `None`,
//! and no contour passes through it.
//!
//! A variable is an index into the caller's list of names, resolved once at parse time, so evaluating a field of a
//! hundred thousand points looks nothing up by name. A name that is no word is written in brackets, `[m₁/m₀]`, and
//! reaches the caller with them: `[h]` and `h` are two names.

/// A parsed expression.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Num(f64),
    Var(usize),
    Neg(Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
    Call(Func, Vec<Expr>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Lt,
    Gt,
    Le,
    Ge,
    Eq,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Func {
    Abs,
    Sqrt,
    Log,
    Exp,
    Acos,
    Min,
    Max,
    Atan2,
}

impl Func {
    fn named(name: &str) -> Option<(Self, usize)> {
        Some(match name {
            "abs" => (Func::Abs, 1),
            "sqrt" => (Func::Sqrt, 1),
            "log" => (Func::Log, 1),
            "exp" => (Func::Exp, 1),
            "acos" => (Func::Acos, 1),
            "min" => (Func::Min, 2),
            "max" => (Func::Max, 2),
            "atan2" => (Func::Atan2, 2),
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Name(String),
    Sym(&'static str),
}

fn lex(src: &str) -> Result<Vec<Tok>, String> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || c == '.' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let mut j = i + 1;
                if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
                    j += 1;
                }
                if j < chars.len() && chars[j].is_ascii_digit() {
                    while j < chars.len() && chars[j].is_ascii_digit() {
                        j += 1;
                    }
                    i = j;
                }
            }
            let text: String = chars[start..i].iter().collect();
            out.push(Tok::Num(
                text.parse().map_err(|_| format!("bad number {text}"))?,
            ));
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(Tok::Name(chars[start..i].iter().collect()));
        } else if c == '[' {
            let end = chars[i..].iter().position(|c| *c == ']');
            let end = i + end.ok_or("missing ]")? + 1;
            out.push(Tok::Name(chars[i..end].iter().collect()));
            i = end;
        } else {
            let two = chars.get(i + 1).copied();
            let (sym, n) = match (c, two) {
                ('<', Some('=')) => ("<=", 2),
                ('>', Some('=')) => (">=", 2),
                ('=', Some('=')) => ("==", 2),
                ('+', _) => ("+", 1),
                ('-' | '\u{2212}', _) => ("-", 1),
                ('*' | '\u{00D7}', _) => ("*", 1),
                ('/', _) => ("/", 1),
                ('^', _) => ("^", 1),
                ('(', _) => ("(", 1),
                (')', _) => (")", 1),
                (',', _) => (",", 1),
                ('<', _) => ("<", 1),
                ('>', _) => (">", 1),
                _ => return Err(format!("unexpected {c}")),
            };
            out.push(Tok::Sym(sym));
            i += n;
        }
    }
    Ok(out)
}

struct Parser<'a> {
    toks: Vec<Tok>,
    at: usize,
    index: &'a dyn Fn(&str) -> Option<usize>,
    /// How deep the parse is in nested groups and signs: a user's string must not overflow the stack.
    depth: usize,
}

/// The deepest nesting a parse accepts.
const MAX_DEPTH: usize = 64;

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }

    fn eat(&mut self, sym: &str) -> bool {
        if self.peek() == Some(&Tok::Sym(sym_static(sym))) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn compare(&mut self) -> Result<Expr, String> {
        self.nest(Self::compare_inner)
    }

    fn nest(&mut self, f: fn(&mut Self) -> Result<Expr, String>) -> Result<Expr, String> {
        if self.depth >= MAX_DEPTH {
            return Err("nested too deeply".to_owned());
        }
        self.depth += 1;
        let out = f(self);
        self.depth -= 1;
        out
    }

    fn compare_inner(&mut self) -> Result<Expr, String> {
        let mut left = self.sum()?;
        loop {
            let op = [
                ("<=", Op::Le),
                (">=", Op::Ge),
                ("==", Op::Eq),
                ("<", Op::Lt),
                (">", Op::Gt),
            ]
            .into_iter()
            .find(|(s, _)| self.eat(s))
            .map(|(_, op)| op);
            let Some(op) = op else { return Ok(left) };
            left = Expr::Bin(op, Box::new(left), Box::new(self.sum()?));
        }
    }

    fn sum(&mut self) -> Result<Expr, String> {
        let mut left = self.product()?;
        loop {
            let op = if self.eat("+") {
                Op::Add
            } else if self.eat("-") {
                Op::Sub
            } else {
                return Ok(left);
            };
            left = Expr::Bin(op, Box::new(left), Box::new(self.product()?));
        }
    }

    fn product(&mut self) -> Result<Expr, String> {
        let mut left = self.unary()?;
        loop {
            let op = if self.eat("*") {
                Op::Mul
            } else if self.eat("/") {
                Op::Div
            } else {
                return Ok(left);
            };
            left = Expr::Bin(op, Box::new(left), Box::new(self.unary()?));
        }
    }

    /// A minus binds looser than `^`: `-x^2` is `-(x^2)`.
    fn unary(&mut self) -> Result<Expr, String> {
        self.nest(Self::unary_inner)
    }

    fn unary_inner(&mut self) -> Result<Expr, String> {
        if self.eat("-") {
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        if self.eat("+") {
            return self.unary();
        }
        self.power()
    }

    fn power(&mut self) -> Result<Expr, String> {
        let base = self.atom()?;
        if self.eat("^") {
            // Right-associative, and the exponent may carry its own sign.
            return Ok(Expr::Bin(Op::Pow, Box::new(base), Box::new(self.unary()?)));
        }
        Ok(base)
    }

    fn atom(&mut self) -> Result<Expr, String> {
        match self.toks.get(self.at).cloned() {
            Some(Tok::Num(v)) => {
                self.at += 1;
                Ok(Expr::Num(v))
            }
            Some(Tok::Sym("(")) => {
                self.at += 1;
                let e = self.compare()?;
                if !self.eat(")") {
                    return Err("missing )".to_owned());
                }
                Ok(e)
            }
            Some(Tok::Name(name)) => {
                self.at += 1;
                if let Some((f, arity)) = Func::named(&name) {
                    if !self.eat("(") {
                        return Err(format!("{name} needs ("));
                    }
                    let mut args = vec![self.compare()?];
                    while self.eat(",") {
                        args.push(self.compare()?);
                    }
                    if !self.eat(")") {
                        return Err("missing )".to_owned());
                    }
                    // min and max take any number of arguments; the rest take their arity.
                    let ok = if matches!(f, Func::Min | Func::Max) {
                        args.len() >= 2
                    } else {
                        args.len() == arity
                    };
                    if !ok {
                        return Err(format!("{name} takes {arity} argument(s)"));
                    }
                    return Ok(Expr::Call(f, args));
                }
                (self.index)(&name)
                    .map(Expr::Var)
                    .ok_or_else(|| format!("unknown name {name}"))
            }
            _ => Err("expected a value".to_owned()),
        }
    }
}

fn sym_static(s: &str) -> &'static str {
    [
        "+", "-", "*", "/", "^", "(", ")", ",", "<", ">", "<=", ">=", "==",
    ]
    .into_iter()
    .find(|k| *k == s)
    .unwrap_or("")
}

impl Expr {
    /// Parses `src`; a name in `names` is [`Expr::Var`] of its index.
    pub fn parse(src: &str, names: &[&str]) -> Result<Self, String> {
        Self::parse_with(src, &|name| names.iter().position(|n| *n == name))
    }

    /// Parses `src`; a name is [`Expr::Var`] of what `index` gives for it.
    pub fn parse_with(src: &str, index: &dyn Fn(&str) -> Option<usize>) -> Result<Self, String> {
        let mut p = Parser {
            toks: lex(src)?,
            at: 0,
            index,
            depth: 0,
        };
        let e = p.compare()?;
        if p.at != p.toks.len() {
            return Err("unexpected trailing text".to_owned());
        }
        Ok(e)
    }

    /// The value at `vars`, or `None` where it is not finite.
    pub fn eval(&self, vars: &[f64]) -> Option<f64> {
        let v = self.raw(vars);
        v.is_finite().then_some(v)
    }

    /// Whether the expression reads the variable of index `i`.
    pub fn reads(&self, i: usize) -> bool {
        match self {
            Expr::Num(_) => false,
            Expr::Var(k) => *k == i,
            Expr::Neg(e) => e.reads(i),
            Expr::Bin(_, a, b) => a.reads(i) || b.reads(i),
            Expr::Call(_, args) => args.iter().any(|a| a.reads(i)),
        }
    }

    /// Whether the expression has a comparison, whose step from 0 to 1 is a line.
    pub fn compares(&self) -> bool {
        match self {
            Expr::Num(_) | Expr::Var(_) => false,
            Expr::Neg(e) => e.compares(),
            Expr::Bin(op, a, b) => {
                matches!(op, Op::Lt | Op::Gt | Op::Le | Op::Ge | Op::Eq)
                    || a.compares()
                    || b.compares()
            }
            Expr::Call(_, args) => args.iter().any(Self::compares),
        }
    }

    /// Pushes onto `out` the value at `vars` of every part that is an angle with a seam, in a fixed order: each variable
    /// `is_angle` names and each `atan2`. Between two neighbouring samples such a part changes by more than half a turn
    /// only across its seam, where the expression jumps and crosses no level.
    pub fn angles(&self, vars: &[f64], is_angle: &dyn Fn(usize) -> bool, out: &mut Vec<f64>) {
        match self {
            Expr::Num(_) => {}
            Expr::Var(i) => {
                if is_angle(*i) {
                    out.push(self.raw(vars));
                }
            }
            Expr::Neg(e) => e.angles(vars, is_angle, out),
            Expr::Bin(_, a, b) => {
                a.angles(vars, is_angle, out);
                b.angles(vars, is_angle, out);
            }
            Expr::Call(f, args) => {
                if *f == Func::Atan2 {
                    out.push(self.raw(vars));
                }
                for a in args {
                    a.angles(vars, is_angle, out);
                }
            }
        }
    }

    fn raw(&self, vars: &[f64]) -> f64 {
        match self {
            Expr::Num(v) => *v,
            Expr::Var(i) => vars.get(*i).copied().unwrap_or(f64::NAN),
            Expr::Neg(e) => -e.raw(vars),
            Expr::Bin(op, a, b) => {
                let (x, y) = (a.raw(vars), b.raw(vars));
                let flag = |c: bool| if c { 1.0 } else { 0.0 };
                match op {
                    Op::Add => x + y,
                    Op::Sub => x - y,
                    Op::Mul => x * y,
                    Op::Div => x / y,
                    Op::Pow => libm::pow(x, y),
                    Op::Lt => flag(x < y),
                    Op::Gt => flag(x > y),
                    Op::Le => flag(x <= y),
                    Op::Ge => flag(x >= y),
                    Op::Eq => flag(x == y),
                }
            }
            Expr::Call(f, args) => {
                let v: Vec<f64> = args.iter().map(|a| a.raw(vars)).collect();
                match f {
                    Func::Abs => libm::fabs(v[0]),
                    Func::Sqrt => libm::sqrt(v[0]),
                    Func::Log => libm::log(v[0]),
                    Func::Exp => libm::exp(v[0]),
                    Func::Acos => libm::acos(v[0]),
                    Func::Min => v.iter().copied().fold(f64::INFINITY, |a, b| {
                        if a.is_nan() || b.is_nan() {
                            f64::NAN
                        } else {
                            a.min(b)
                        }
                    }),
                    Func::Max => v.iter().copied().fold(f64::NEG_INFINITY, |a, b| {
                        if a.is_nan() || b.is_nan() {
                            f64::NAN
                        } else {
                            a.max(b)
                        }
                    }),
                    Func::Atan2 => libm::atan2(v[0], v[1]),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use validation::negative_control;

    fn ev(src: &str, vars: &[f64]) -> Option<f64> {
        Expr::parse(src, &["a", "b"]).unwrap().eval(vars)
    }

    fn language(wrong_precedence: bool) {
        // 2^3^2 is right-associative, -2^2 is -(2^2), and a comparison gives 0 or 1.
        let src = if wrong_precedence { "(2^3)^2" } else { "2^3^2" };
        assert_eq!(ev(src, &[]), Some(512.0), "right associativity");
        assert_eq!(ev("-2^2", &[]), Some(-4.0));
        assert_eq!(ev("1 + 2 * 3 - 4 / 2", &[]), Some(5.0));
        assert_eq!(ev("a < b", &[1.0, 2.0]), Some(1.0));
        assert_eq!(ev("a \u{2212} b", &[1.0, 2.0]), Some(-1.0));
        assert_eq!(ev("min(a, b, 0.5) + max(a, b)", &[1.0, 2.0]), Some(2.5));
        assert_eq!(
            ev("atan2(1, 1) * 4", &[]).map(|v| v - core::f64::consts::PI),
            Some(0.0)
        );
    }

    fn total(allow_nan: bool) {
        // Division by zero, the log of a negative and a NaN variable have no value; a value that is finite does.
        for src in ["1/0", "log(-1)", "sqrt(-2)", "acos(2)", "a"] {
            let vars = [f64::NAN, 0.0];
            let v = ev(src, &vars);
            assert!(v.is_none(), "{src} gave {v:?}");
        }
        if allow_nan {
            // The control: an evaluator that lets a non-finite value through.
            assert!(ev("a", &[f64::NAN, 0.0]).is_some(), "a NaN came through");
        }
    }

    #[test]
    fn expression_language() {
        language(false);
        assert!(Expr::parse("1 +", &[]).is_err());
        assert!(Expr::parse("nope", &[]).is_err());
        assert!(Expr::parse("abs(1, 2)", &[]).is_err());
    }

    /// `n` nested groups parse or are refused by the depth limit, never overflow the stack.
    fn nesting(n: usize) {
        let src = format!("{}1{}", "(".repeat(n), ")".repeat(n));
        let signs = format!("{}1", "-".repeat(n));
        for s in [src, signs] {
            assert!(
                Expr::parse(&s, &[]).is_ok(),
                "a nest of {n} was refused: {:?}",
                Expr::parse(&s, &[]).err()
            );
        }
    }

    #[test]
    fn expression_nesting() {
        nesting(20);
        assert!(Expr::parse(&"(".repeat(100_000), &[]).is_err());
        assert!(Expr::parse(&format!("{}1", "-".repeat(100_000)), &[]).is_err());
    }

    negative_control!(
        expression_nesting,
        "a nest deeper than the limit is not accepted",
        expected = "was refused",
        nesting(10_000)
    );

    // Pass criterion, written before the run: `b + atan2(a, 2) − a` reads both variables and has two seamed angles, `b`
    // (named one) and the `atan2`, in the order written.
    fn check_parts(b_is_an_angle: bool) {
        let e = Expr::parse("b + atan2(a, 2) - a", &["a", "b", "c"]).unwrap();
        assert_eq!([0, 1, 2].map(|i| e.reads(i)), [true, true, false]);
        let mut out = Vec::new();
        e.angles(&[0.5, 0.25], &|i| b_is_an_angle && i == 1, &mut out);
        assert_eq!(out, [0.25, libm::atan2(0.5, 2.0)], "the seamed angles");
    }

    #[test]
    fn expression_parts() {
        check_parts(true);
    }

    negative_control!(
        expression_parts,
        "a variable's own seam not reported",
        expected = "the seamed angles",
        check_parts(false)
    );

    #[test]
    fn expression_totality() {
        total(false);
    }

    negative_control!(
        expression_language,
        "the exponent grouped left to right",
        expected = "right associativity",
        language(true)
    );

    negative_control!(
        expression_totality,
        "a NaN let through as a value",
        expected = "a NaN came through",
        total(true)
    );
}
