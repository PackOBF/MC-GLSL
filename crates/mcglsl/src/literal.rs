//! Numeric literals: classification, exact values, and shortest equivalent spelling.
//!
//! Normalization rules (see `docs/ARCHITECTURE.md`):
//! * Integer literals are identified by their type (`int`/`uint`) and their
//!   32-bit value. `0x10`, `020` and `16` are the same literal. Signed literals
//!   whose value exceeds `i32::MAX` additionally remember whether they were
//!   written in decimal, because compilers treat such decimal and hex spellings
//!   differently.
//! * Floating-point literals are identified by their type (`float`/`double`)
//!   and their *exact* decimal value, so `1.0`, `1.`, `1.0f`, `10e-1` are the
//!   same literal, but `0.1` and `0.10000000149` are not, even if they round to
//!   the same `f32`. No rounding is ever performed here.
//! * Literals that cannot be classified are kept verbatim.

/// Base used to spell an integer literal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Radix {
    /// Decimal (base ten).
    Dec,
    /// Octal (base eight).
    Oct,
    /// Hexadecimal (base sixteen).
    Hex,
}

/// An integer literal with its original spelling and decoded value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntLit {
    /// Original spelling.
    pub text: String,
    /// 32-bit pattern, or `None` if out of range.
    pub value: Option<u32>,
    /// Whether the literal has an unsigned suffix.
    pub unsigned: bool,
    /// Base of the original spelling.
    pub radix: Radix,
}

/// An exact decimal number `digits * 10^exp`. `digits` has no leading or
/// trailing zeros; zero is represented by empty `digits` and `exp == 0`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Decimal {
    /// Significant decimal digits.
    pub digits: String,
    /// Power of ten applied to the integer formed by the digits.
    pub exp: i64,
}

/// A floating-point literal with its original spelling and exact decimal form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FloatLit {
    /// Original source spelling, including any suffix.
    pub text: String,
    /// Exact decimal form when representable by this lexer.
    pub value: Option<Decimal>,
    /// `lf`/`LF` suffix.
    pub double: bool,
}

/// A classified numeric token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Number {
    /// Integer literal.
    Int(IntLit),
    /// Floating-point literal.
    Float(FloatLit),
}

/// Classifies a preprocessing-number token. Returns an error message if it is
/// not a valid GLSL numeric literal.
pub fn classify(text: &str) -> Result<Number, &'static str> {
    let b = text.as_bytes();
    let is_hex = b.len() >= 2 && b[0] == b'0' && (b[1] | 0x20) == b'x';
    let has_dot = text.contains('.');
    let has_e = !is_hex && text.bytes().any(|c| c | 0x20 == b'e');
    if has_dot || has_e {
        return parse_float(text).map(Number::Float);
    }
    let (body, unsigned) = match text.strip_suffix(['u', 'U']) {
        Some(s) => (s, true),
        None => (text, false),
    };
    let (radix, digits) = if is_hex {
        (Radix::Hex, &body[2..])
    } else if body.len() > 1 && body.starts_with('0') {
        (Radix::Oct, &body[1..])
    } else {
        (Radix::Dec, body)
    };
    let base = match radix {
        Radix::Dec => 10,
        Radix::Oct => 8,
        Radix::Hex => 16,
    };
    if digits.is_empty() {
        return Err("hexadecimal literal has no digits");
    }
    let mut v: u64 = 0;
    let mut overflow = false;
    for c in digits.chars() {
        let d = c.to_digit(base).ok_or(match radix {
            Radix::Oct if c.is_ascii_digit() => "invalid digit in octal literal",
            _ => "invalid character in numeric literal",
        })? as u64;
        v = v * base as u64 + d;
        if v > u32::MAX as u64 {
            overflow = true;
            v = u32::MAX as u64 + 1;
        }
    }
    Ok(Number::Int(IntLit {
        text: text.to_string(),
        value: if overflow { None } else { Some(v as u32) },
        unsigned,
        radix,
    }))
}

fn parse_float(text: &str) -> Result<FloatLit, &'static str> {
    // glslang accepts any case for `lf` (`lf`, `LF`, `Lf`, `lF`).
    let lower = text.len() >= 2 && text[text.len() - 2..].eq_ignore_ascii_case("lf");
    let (body, double) = if lower {
        (&text[..text.len() - 2], true)
    } else if let Some(s) = text.strip_suffix(['f', 'F']) {
        (s, false)
    } else {
        (text, false)
    };
    let b = body.as_bytes();
    let mut i = 0;
    let mut int_part = String::new();
    while i < b.len() && b[i].is_ascii_digit() {
        int_part.push(b[i] as char);
        i += 1;
    }
    let mut frac = String::new();
    let mut dot = false;
    if i < b.len() && b[i] == b'.' {
        dot = true;
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            frac.push(b[i] as char);
            i += 1;
        }
    }
    if int_part.is_empty() && frac.is_empty() {
        return Err("malformed floating-point literal");
    }
    let mut exp: i64 = 0;
    let mut too_large = false;
    let mut has_exp = false;
    if i < b.len() && (b[i] | 0x20) == b'e' {
        has_exp = true;
        i += 1;
        let mut neg = false;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            neg = b[i] == b'-';
            i += 1;
        }
        let s = i;
        while i < b.len() && b[i].is_ascii_digit() {
            if exp <= 1_000_000_000 {
                exp = exp * 10 + (b[i] - b'0') as i64;
            }
            too_large |= exp > 1_000_000_000;
            i += 1;
        }
        if i == s {
            return Err("missing exponent digits in floating-point literal");
        }
        if neg {
            exp = -exp;
        }
    }
    if i != b.len() {
        return Err("invalid suffix on floating-point literal");
    }
    if !dot && !has_exp {
        return Err("malformed floating-point literal");
    }
    if too_large {
        return Ok(FloatLit { text: text.to_string(), value: None, double });
    }
    let mut digits = int_part.clone();
    digits.push_str(&frac);
    exp -= frac.len() as i64;
    let lead = digits.bytes().take_while(|&c| c == b'0').count();
    let digits = &digits[lead..];
    let trail = digits.bytes().rev().take_while(|&c| c == b'0').count();
    let value = if digits.is_empty() {
        Decimal { digits: String::new(), exp: 0 }
    } else {
        Decimal { digits: digits[..digits.len() - trail].to_string(), exp: exp + trail as i64 }
    };
    Ok(FloatLit { text: text.to_string(), value: Some(value), double })
}

impl IntLit {
    /// Normalization key (see module docs).
    pub fn key(&self) -> String {
        match self.value {
            Some(v) => {
                let big_signed = !self.unsigned && v > i32::MAX as u32;
                let dec = if big_signed && self.radix == Radix::Dec { "d" } else { "" };
                format!("{}{}{}", v, if self.unsigned { "u" } else { "" }, dec)
            }
            None => format!("raw:{}", self.text),
        }
    }

    /// Shortest spelling with the same key.
    pub fn shortest(&self) -> String {
        let Some(v) = self.value else { return self.text.clone() };
        let u = if self.unsigned { "u" } else { "" };
        if !self.unsigned && v > i32::MAX as u32 && self.radix != Radix::Dec {
            format!("0x{v:x}")
        } else {
            format!("{v}{u}")
        }
    }
}

impl FloatLit {
    /// Return the normalized value and precision key used for structural comparison.
    pub fn key(&self) -> String {
        match &self.value {
            Some(d) => format!("{}e{}{}", if d.digits.is_empty() { "0" } else { &d.digits }, d.exp, if self.double { "lf" } else { "" }),
            None => format!("raw:{}", self.text),
        }
    }

    /// Shortest spelling of the same exact value and type.
    pub fn shortest(&self) -> String {
        let Some(d) = &self.value else { return self.text.clone() };
        let suffix = if self.double { "lf" } else { "" };
        let mut s = shortest_decimal(d);
        s.push_str(suffix);
        s
    }
}

/// Shortest float-literal spelling (without suffix) of an exact decimal value.
/// Always contains a `.` or an exponent so that it lexes as a float.
pub fn shortest_decimal(d: &Decimal) -> String {
    if d.digits.is_empty() {
        return "0.".to_string();
    }
    let n = d.digits.len() as i64;
    let digits = &d.digits;
    let mut positional = None;
    // Positional notation.
    if d.exp >= 0 {
        if d.exp <= 64 {
            let mut s = digits.clone();
            s.extend(std::iter::repeat('0').take(d.exp as usize));
            s.push('.');
            positional = Some(s);
        }
    } else {
        let k = n + d.exp; // digits before the point
        if k > 0 {
            positional = Some(format!("{}.{}", &digits[..k as usize], &digits[k as usize..]));
        } else if -k <= 64 {
            let mut s = String::from(".");
            s.extend(std::iter::repeat('0').take((-k) as usize));
            s.push_str(digits);
            positional = Some(s);
        }
    }
    // Scientific notation with the point after `p` digits (p == n: no point).
    // Compare lengths before allocating the mantissa. Constructing every
    // possible decimal point placement takes quadratic space for long literals.
    let mut best_len = positional.as_ref().map_or(usize::MAX, String::len);
    let mut best = None;
    for p in 0..=n {
        let e = d.exp + (n - p);
        if e == 0 { continue; }
        let exponent_len = e.unsigned_abs().ilog10() as usize + 1 + usize::from(e < 0);
        let len = digits.len() + usize::from(p != n) + 1 + exponent_len;
        if len < best_len {
            best_len = len;
            best = Some((p as usize, e));
        }
    }
    if let Some((p, e)) = best {
        if p == digits.len() { format!("{digits}e{e}") }
        else { format!("{}.{}e{e}", &digits[..p], &digits[p..]) }
    } else {
        positional.expect("nonzero decimal has a positional or scientific spelling")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(s: &str) -> FloatLit {
        match classify(s).unwrap() {
            Number::Float(f) => f,
            _ => panic!("{s} not float"),
        }
    }
    fn i(s: &str) -> IntLit {
        match classify(s).unwrap() {
            Number::Int(i) => i,
            _ => panic!("{s} not int"),
        }
    }

    #[test]
    fn float_values_exact() {
        assert_eq!(f("1.0").key(), f("1.").key());
        assert_eq!(f("1.0f").key(), f("1.0").key());
        assert_eq!(f("10e-1").key(), f("1.0").key());
        assert_eq!(f("0.5").key(), f(".5").key());
        assert_ne!(f("0.1").key(), f("0.10000000149").key());
        assert_ne!(f("1.0lf").key(), f("1.0").key());
        assert_eq!(f("0.0").key(), f("0e5").key());
        assert_eq!(f("000.000").key(), f(".0").key());
    }

    #[test]
    fn float_shortest() {
        let cases = [
            ("1.0", "1."),
            ("0.5", ".5"),
            ("100.0", "1e2"),
            ("10.0", "10."),
            ("1000.0", "1e3"),
            ("0.001", ".001"),
            ("0.0001", "1e-4"),
            ("0.0", "0."),
            ("1.5", "1.5"),
            ("1500.0", "15e2"),
            ("15000.0", "15e3"),
            ("0.00015", "15e-5"),
            ("2.0lf", "2.lf"),
            ("3.14159265", "3.14159265"),
            ("1e10", "1e10"),
            ("0.999", ".999"),
            ("1.0F", "1."),
            ("123456789.0", "123456789."),
        ];
        for (a, b) in cases {
            let lit = f(a);
            assert_eq!(lit.shortest(), b, "{a}");
            assert_eq!(f(&lit.shortest()).key(), lit.key(), "{a}");
        }
    }

    #[test]
    fn ints() {
        assert_eq!(i("0x10").key(), i("16").key());
        assert_eq!(i("020").key(), i("16").key());
        assert_eq!(i("0x10").shortest(), "16");
        assert_eq!(i("0").shortest(), "0");
        assert_eq!(i("0xFFFFFFFF").shortest(), "0xffffffff");
        assert_eq!(i("0xFFFFFFFFu").shortest(), "4294967295u");
        assert_eq!(i("16U").shortest(), "16u");
        assert_ne!(i("16u").key(), i("16").key());
        assert_ne!(i("4294967295").key(), i("0xFFFFFFFF").key());
        assert_eq!(i("4294967296").value, None);
        assert!(classify("08").is_err());
        assert!(classify("0x").is_err());
        assert!(classify("1abc").is_err());
        assert!(classify("1.0e").is_err());
        assert!(classify("1.0ff").is_err());
        assert!(classify("1lf").is_err());
        assert!(classify("1e5").is_ok());
        assert_eq!(f("3.5Lf").key(), f("3.5lf").key());
        assert_eq!(f("3.5Lf").shortest(), "3.5lf");
    }
}
