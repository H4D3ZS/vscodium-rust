//! `$(( ... ))` — shell arithmetic.
//!
//! Integer only, 64-bit, with C precedence, which is what POSIX specifies and
//! what bash and zsh implement. Variables are read without a `$`, so
//! `$((i + 1))` and `$(($i + 1))` both work and an unset name is 0.
//!
//! Two things it refuses to do quietly: divide by zero (an error, not a panic
//! and not zero) and overflow (wrapping, like C and like bash, but tested so
//! the behaviour is a decision rather than an accident).

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArithError(pub String);

impl std::fmt::Display for ArithError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Variables an expression may read, and assignments it makes.
pub trait ArithVars {
    fn get_num(&self, name: &str) -> i64;
    fn set_num(&mut self, name: &str, value: i64);
}

/// A plain map, for callers with no shell around (and for the tests).
impl ArithVars for BTreeMap<String, i64> {
    fn get_num(&self, name: &str) -> i64 {
        self.get(name).copied().unwrap_or(0)
    }
    fn set_num(&mut self, name: &str, value: i64) {
        self.insert(name.to_string(), value);
    }
}

/// Evaluate an expression.
pub fn eval(src: &str, vars: &mut dyn ArithVars) -> Result<i64, ArithError> {
    let toks = tokenize(src)?;
    let mut p = Parser { toks, pos: 0, vars, skip: 0 };
    let v = p.expr(0)?;
    if p.pos < p.toks.len() {
        return Err(ArithError(format!(
            "unexpected `{}` in arithmetic",
            p.toks[p.pos].text()
        )));
    }
    Ok(v)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Tok {
    Num(i64),
    Name(String),
    Op(&'static str),
}

impl Tok {
    fn text(&self) -> String {
        match self {
            Tok::Num(n) => n.to_string(),
            Tok::Name(s) => s.clone(),
            Tok::Op(o) => (*o).to_string(),
        }
    }
}

/// Operators, longest first so `<<` is not read as two `<`.
const OPS: &[&str] = &[
    "<<=", ">>=", "**", "<<", ">>", "<=", ">=", "==", "!=", "&&", "||", "+=", "-=", "*=", "/=",
    "%=", "&=", "|=", "^=", "+", "-", "*", "/", "%", "(", ")", "<", ">", "!", "~", "&", "|", "^",
    "?", ":", "=", ",",
];

fn tokenize(src: &str) -> Result<Vec<Tok>, ArithError> {
    let b: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    let mut out = Vec::new();

    while i < b.len() {
        let c = b[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        // A `$` before a name is allowed: both `$((i))` and `$(($i))` are real.
        if c == '$' {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            // Bases: 0x hex, 0 octal, decimal.
            if c == '0' && i + 1 < b.len() && (b[i + 1] == 'x' || b[i + 1] == 'X') {
                i += 2;
                let hs = i;
                while i < b.len() && b[i].is_ascii_hexdigit() {
                    i += 1;
                }
                let s: String = b[hs..i].iter().collect();
                let n = i64::from_str_radix(&s, 16)
                    .map_err(|_| ArithError(format!("bad hex number `0x{s}`")))?;
                out.push(Tok::Num(n));
                continue;
            }
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            let s: String = b[start..i].iter().collect();
            let n = if s.len() > 1 && s.starts_with('0') {
                i64::from_str_radix(&s[1..], 8)
                    .map_err(|_| ArithError(format!("bad octal number `{s}`")))?
            } else {
                s.parse::<i64>()
                    .map_err(|_| ArithError(format!("number out of range `{s}`")))?
            };
            out.push(Tok::Num(n));
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == '_') {
                i += 1;
            }
            out.push(Tok::Name(b[start..i].iter().collect()));
            continue;
        }
        let rest: String = b[i..].iter().collect();
        match OPS.iter().find(|op| rest.starts_with(**op)) {
            Some(op) => {
                out.push(Tok::Op(op));
                i += op.chars().count();
            }
            None => return Err(ArithError(format!("unexpected character `{c}`"))),
        }
    }
    Ok(out)
}

struct Parser<'a> {
    toks: Vec<Tok>,
    pos: usize,
    vars: &'a mut dyn ArithVars,
    /// Non-zero while parsing a branch that will not be taken.
    ///
    /// `&&` and `||` must not evaluate their right side at all — `0 && 1/0` is
    /// 0, not an error — but the tokens still have to be consumed. So the
    /// branch is parsed with evaluation suppressed: errors become 0 and
    /// assignments do not happen.
    skip: u32,
}

/// Binding power per binary operator — C precedence.
fn binding(op: &str) -> Option<u8> {
    Some(match op {
        "||" => 1,
        "&&" => 2,
        "|" => 3,
        "^" => 4,
        "&" => 5,
        "==" | "!=" => 6,
        "<" | "<=" | ">" | ">=" => 7,
        "<<" | ">>" => 8,
        "+" | "-" => 9,
        "*" | "/" | "%" => 10,
        // Right-associative, handled in `expr`.
        "**" => 11,
        _ => return None,
    })
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn eat_op(&mut self, op: &str) -> bool {
        if matches!(self.peek(), Some(Tok::Op(o)) if *o == op) {
            self.pos += 1;
            return true;
        }
        false
    }

    /// Precedence climbing.
    fn expr(&mut self, min_bp: u8) -> Result<i64, ArithError> {
        let mut lhs = self.unary()?;

        loop {
            // Assignment is right-associative and lowest, and only valid when
            // the left side was a name — checked in `unary`.
            let Some(Tok::Op(op)) = self.peek().cloned() else {
                break;
            };

            // `cond ? a : b`
            if op == "?" && min_bp == 0 {
                self.pos += 1;
                let take_then = lhs != 0;
                let then = self.branch(!take_then)?;
                if !self.eat_op(":") {
                    return Err(ArithError("expected `:` in `?:`".into()));
                }
                let otherwise = self.branch(take_then)?;
                lhs = if take_then { then } else { otherwise };
                continue;
            }

            let Some(bp) = binding(&op) else { break };
            if bp < min_bp {
                break;
            }
            self.pos += 1;

            // `**` is right-associative; everything else left.
            let next_min = if op == "**" { bp } else { bp + 1 };

            // Genuine short-circuit: the losing side is parsed but not
            // evaluated, so `0 && 1/0` is 0 rather than an error.
            if op == "&&" || op == "||" {
                let decided = if op == "&&" { lhs == 0 } else { lhs != 0 };
                let rhs = if decided {
                    self.skip += 1;
                    let r = self.expr(next_min);
                    self.skip -= 1;
                    r?
                } else {
                    self.expr(next_min)?
                };
                lhs = if op == "&&" {
                    i64::from(lhs != 0 && rhs != 0)
                } else {
                    i64::from(lhs != 0 || rhs != 0)
                };
                continue;
            }

            let rhs = self.expr(next_min)?;
            lhs = match apply(&op, lhs, rhs) {
                Ok(v) => v,
                // A failure inside an untaken branch is not a failure.
                Err(_) if self.skip > 0 => 0,
                Err(e) => return Err(e),
            };
        }
        Ok(lhs)
    }

    /// Parse a sub-expression, optionally without evaluating it.
    fn branch(&mut self, suppress: bool) -> Result<i64, ArithError> {
        if suppress {
            self.skip += 1;
            let r = self.expr(0);
            self.skip -= 1;
            r
        } else {
            self.expr(0)
        }
    }

    fn unary(&mut self) -> Result<i64, ArithError> {
        match self.peek().cloned() {
            Some(Tok::Op("(")) => {
                self.pos += 1;
                let v = self.expr(0)?;
                if !self.eat_op(")") {
                    return Err(ArithError("expected `)`".into()));
                }
                Ok(v)
            }
            Some(Tok::Op("-")) => {
                self.pos += 1;
                Ok(self.unary()?.wrapping_neg())
            }
            Some(Tok::Op("+")) => {
                self.pos += 1;
                self.unary()
            }
            Some(Tok::Op("!")) => {
                self.pos += 1;
                Ok(i64::from(self.unary()? == 0))
            }
            Some(Tok::Op("~")) => {
                self.pos += 1;
                Ok(!self.unary()?)
            }
            Some(Tok::Num(n)) => {
                self.pos += 1;
                Ok(n)
            }
            Some(Tok::Name(name)) => {
                self.pos += 1;
                // Assignment forms, which is why this is in `unary`: the left
                // side has to still be a name.
                for (op, f) in [
                    ("=", None),
                    ("+=", Some("+")),
                    ("-=", Some("-")),
                    ("*=", Some("*")),
                    ("/=", Some("/")),
                    ("%=", Some("%")),
                    ("<<=", Some("<<")),
                    (">>=", Some(">>")),
                    ("&=", Some("&")),
                    ("|=", Some("|")),
                    ("^=", Some("^")),
                ] {
                    if matches!(self.peek(), Some(Tok::Op(o)) if *o == op) {
                        self.pos += 1;
                        let rhs = self.expr(0)?;
                        let value = match f {
                            None => rhs,
                            Some(binop) => match apply(binop, self.vars.get_num(&name), rhs) {
                                Ok(v) => v,
                                Err(_) if self.skip > 0 => 0,
                                Err(e) => return Err(e),
                            },
                        };
                        // An assignment in a branch that is not taken must not
                        // happen: `0 && (x = 1)` leaves `x` alone.
                        if self.skip == 0 {
                            self.vars.set_num(&name, value);
                        }
                        return Ok(value);
                    }
                }
                Ok(self.vars.get_num(&name))
            }
            other => Err(ArithError(format!(
                "expected a value, found {}",
                other.map(|t| t.text()).unwrap_or_else(|| "end".into())
            ))),
        }
    }
}

fn apply(op: &str, a: i64, b: i64) -> Result<i64, ArithError> {
    Ok(match op {
        // Wrapping, like C and like bash — but deliberately, and tested.
        "+" => a.wrapping_add(b),
        "-" => a.wrapping_sub(b),
        "*" => a.wrapping_mul(b),
        "/" => {
            if b == 0 {
                // An error, not a panic and not zero.
                return Err(ArithError("division by zero".into()));
            }
            a.wrapping_div(b)
        }
        "%" => {
            if b == 0 {
                return Err(ArithError("division by zero".into()));
            }
            a.wrapping_rem(b)
        }
        "**" => {
            if b < 0 {
                return Err(ArithError("negative exponent".into()));
            }
            let mut acc: i64 = 1;
            for _ in 0..b {
                acc = acc.wrapping_mul(a);
            }
            acc
        }
        // Shifts past the word size are undefined in C; masking matches what
        // bash does on 64-bit and cannot panic.
        "<<" => a.wrapping_shl((b as u32) & 63),
        ">>" => a.wrapping_shr((b as u32) & 63),
        "&" => a & b,
        "|" => a | b,
        "^" => a ^ b,
        "==" => i64::from(a == b),
        "!=" => i64::from(a != b),
        "<" => i64::from(a < b),
        "<=" => i64::from(a <= b),
        ">" => i64::from(a > b),
        ">=" => i64::from(a >= b),
        "," => b,
        other => return Err(ArithError(format!("unsupported operator `{other}`"))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(src: &str) -> i64 {
        let mut v: BTreeMap<String, i64> = BTreeMap::new();
        eval(src, &mut v).unwrap_or_else(|err| panic!("eval {src:?}: {err}"))
    }

    fn with(src: &str, pairs: &[(&str, i64)]) -> i64 {
        let mut v: BTreeMap<String, i64> = pairs
            .iter()
            .map(|(k, n)| (k.to_string(), *n))
            .collect();
        eval(src, &mut v).unwrap_or_else(|err| panic!("eval {src:?}: {err}"))
    }

    #[test]
    fn arithmetic_and_precedence() {
        assert_eq!(e("1+2"), 3);
        assert_eq!(e("2+3*4"), 14, "multiplication binds tighter");
        assert_eq!(e("(2+3)*4"), 20);
        assert_eq!(e("10/3"), 3, "integer division truncates");
        assert_eq!(e("10%3"), 1);
        assert_eq!(e("-5+2"), -3);
        assert_eq!(e("2*3+4*5"), 26);
        assert_eq!(e("100-10-10"), 80, "subtraction is left-associative");
    }

    #[test]
    fn exponentiation_is_right_associative() {
        assert_eq!(e("2**3"), 8);
        // 2**(3**2) = 512, not (2**3)**2 = 64.
        assert_eq!(e("2**3**2"), 512);
    }

    #[test]
    fn comparison_and_logic_yield_one_or_zero() {
        assert_eq!(e("3>2"), 1);
        assert_eq!(e("3<2"), 0);
        assert_eq!(e("2==2"), 1);
        assert_eq!(e("2!=2"), 0);
        assert_eq!(e("1&&1"), 1);
        assert_eq!(e("1&&0"), 0);
        assert_eq!(e("0||3"), 1, "logical or normalises to 1");
        assert_eq!(e("!5"), 0);
        assert_eq!(e("!0"), 1);
    }

    #[test]
    fn logical_operators_short_circuit() {
        // The real reason they cannot be ordinary binary operators: the right
        // side must not be evaluated at all.
        assert_eq!(e("0 && 1/0"), 0);
        assert_eq!(e("1 || 1/0"), 1);
    }

    #[test]
    fn an_untaken_branch_does_not_assign() {
        // `0 && (x = 1)` must leave `x` alone, same as bash.
        let mut v: BTreeMap<String, i64> = BTreeMap::new();
        assert_eq!(eval("0 && (x = 1)", &mut v).unwrap(), 0);
        assert_eq!(v.get("x"), None, "the assignment must not have happened");

        assert_eq!(eval("1 || (y = 1)", &mut v).unwrap(), 1);
        assert_eq!(v.get("y"), None);

        // The ternary's untaken arm likewise.
        assert_eq!(eval("1 ? 5 : (z = 9)", &mut v).unwrap(), 5);
        assert_eq!(v.get("z"), None);
        // And the taken arm does assign.
        assert_eq!(eval("1 ? (w = 3) : 0", &mut v).unwrap(), 3);
        assert_eq!(v.get("w"), Some(&3));
    }

    #[test]
    fn an_untaken_branch_cannot_fail_the_expression() {
        let mut v: BTreeMap<String, i64> = BTreeMap::new();
        assert_eq!(eval("1 ? 7 : 1/0", &mut v).unwrap(), 7);
        assert_eq!(eval("0 ? 1/0 : 7", &mut v).unwrap(), 7);
    }

    #[test]
    fn bitwise_and_shifts() {
        assert_eq!(e("6&3"), 2);
        assert_eq!(e("6|3"), 7);
        assert_eq!(e("6^3"), 5);
        assert_eq!(e("1<<10"), 1024);
        assert_eq!(e("1024>>10"), 1);
        assert_eq!(e("~0"), -1);
    }

    #[test]
    fn a_shift_past_the_word_size_does_not_panic() {
        // Undefined in C; masked here, like bash on 64-bit.
        let mut v: BTreeMap<String, i64> = BTreeMap::new();
        assert!(eval("1 << 64", &mut v).is_ok());
        assert!(eval("1 << 1000", &mut v).is_ok());
    }

    #[test]
    fn the_ternary_operator_works() {
        assert_eq!(e("1 ? 10 : 20"), 10);
        assert_eq!(e("0 ? 10 : 20"), 20);
        assert_eq!(with("x > 5 ? 1 : 2", &[("x", 9)]), 1);
    }

    #[test]
    fn number_bases() {
        assert_eq!(e("0x10"), 16);
        assert_eq!(e("0xff"), 255);
        assert_eq!(e("010"), 8, "a leading zero is octal");
        assert_eq!(e("10"), 10);
        assert_eq!(e("0"), 0);
    }

    #[test]
    fn variables_read_with_or_without_a_dollar() {
        // Both spellings appear in real scripts.
        assert_eq!(with("i + 1", &[("i", 41)]), 42);
        assert_eq!(with("$i + 1", &[("i", 41)]), 42);
        // An unset variable is zero, not an error.
        assert_eq!(e("nosuch + 5"), 5);
    }

    #[test]
    fn assignment_writes_back() {
        let mut v: BTreeMap<String, i64> = BTreeMap::new();
        assert_eq!(eval("x = 7", &mut v).unwrap(), 7);
        assert_eq!(v.get_num("x"), 7);

        assert_eq!(eval("x += 3", &mut v).unwrap(), 10);
        assert_eq!(v.get_num("x"), 10);
        assert_eq!(eval("x *= 2", &mut v).unwrap(), 20);
        assert_eq!(eval("x -= 5", &mut v).unwrap(), 15);
        assert_eq!(eval("x /= 3", &mut v).unwrap(), 5);
        assert_eq!(eval("x <<= 2", &mut v).unwrap(), 20);
        assert_eq!(v.get_num("x"), 20);
    }

    #[test]
    fn division_by_zero_is_an_error_not_a_panic() {
        let mut v: BTreeMap<String, i64> = BTreeMap::new();
        assert_eq!(
            eval("1/0", &mut v).unwrap_err().to_string(),
            "division by zero"
        );
        assert!(eval("1%0", &mut v).is_err());
        assert!(eval("x = 5/0", &mut v).is_err());
    }

    #[test]
    fn overflow_wraps_rather_than_panicking() {
        // Debug builds panic on overflow by default, which would take the whole
        // terminal down on `$((2**64))`.
        let mut v: BTreeMap<String, i64> = BTreeMap::new();
        assert!(eval("9223372036854775807 + 1", &mut v).is_ok());
        assert!(eval("2 ** 70", &mut v).is_ok());
        assert!(eval("-9223372036854775807 - 10", &mut v).is_ok());
    }

    #[test]
    fn malformed_expressions_are_errors() {
        let mut v: BTreeMap<String, i64> = BTreeMap::new();
        for bad in ["1 +", "(1", "1 ? 2", "@", "1 2", ""] {
            assert!(eval(bad, &mut v).is_err(), "{bad:?} should fail");
        }
    }

    #[test]
    fn whitespace_is_irrelevant() {
        assert_eq!(e("  1   +   2  "), 3);
        assert_eq!(e("1+2"), 3);
    }

    #[test]
    fn a_realistic_expression() {
        // The shape that shows up in loops.
        assert_eq!(with("(i + 1) % n", &[("i", 7), ("n", 3)]), 2);
        assert_eq!(with("total * 100 / count", &[("total", 7), ("count", 9)]), 77);
    }
}
