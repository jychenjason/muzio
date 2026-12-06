//! Active Driver: which of a Signal's drivers produced its value at a time.
//!
//! muzio reads waveforms and does not simulate, so it cannot know which statement ran. It finds the
//! Signal's last change at or before the time, and for each final driver (see [`crate::trace`])
//! reads the assignment's right-hand side from the source and evaluates it with the values in the
//! Waveform File: a driver whose right-hand side gives the new value is a candidate. The
//! evaluation handles what most drivers are: literals, enum names, Signals (with struct fields,
//! array elements and bit selects), `~` `!`, and one kind of `+ -` or `& | ^` at the top. Anything
//! else is [`Verdict::Unknown`].
use crate::design::{DesignDb, TypeId};
use crate::trace::TraceHit;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    /// The right-hand side gives the value the Signal changed to.
    Matches,
    /// It cannot be evaluated here.
    Unknown,
    /// It gives another value: this driver did not make the change.
    Differs,
}

#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    #[serde(flatten)]
    pub hit: TraceHit,
    /// The assignment's right-hand side, as written.
    pub rhs: Option<String>,
    /// Its value (bits, MSB first, at the Signal's width), when it could be evaluated.
    pub rhs_bits: Option<String>,
    /// The time its operands were read at: just before the change for a procedural assignment
    /// (the values it saw), at the change for `assign` and `always_comb`.
    pub at: Option<u64>,
    pub verdict: Verdict,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActiveDriver {
    /// The last change at or before the time asked for; `None` when the Signal has no data.
    pub time: Option<u64>,
    /// The value it changed to.
    pub bits: Option<String>,
    /// Matches first, then Unknown, then Differs.
    pub candidates: Vec<Candidate>,
}

/// Whether a driver of this kind reads its operands at the change (continuous) rather than just
/// before it (procedural, e.g. `always_ff`, `always #5 clk = ~clk`).
pub fn reads_at_change(kind: &str) -> bool {
    matches!(kind, "assign" | "always_comb" | "always_latch")
}

/// The right-hand side of the assignment whose target is written at `line`:`col` (1-based) of
/// `text`: what follows `=` or `<=` up to `;`, over several lines if need be. `None` for other
/// forms (`+=`, `++`, a concatenation target...).
pub fn rhs_at(text: &str, line: u32, col: u32) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let first = lines.get(line.checked_sub(1)? as usize)?;
    let start = first.char_indices().nth(col.checked_sub(1)? as usize).map(|(i, _)| i)?;
    let mut s = first[start..].to_string();
    for l in lines.iter().skip(line as usize).take(20) {
        if s.contains(';') {
            break;
        }
        s.push('\n');
        s.push_str(l);
    }
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
    while i < c.len() && ident(c[i]) {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    // The target's selects and members: x[i][j].f
    loop {
        while i < c.len() && c[i].is_whitespace() {
            i += 1;
        }
        match c.get(i) {
            Some('[') => {
                let mut depth = 0;
                while i < c.len() {
                    depth += match c[i] {
                        '[' => 1,
                        ']' => -1,
                        _ => 0,
                    };
                    i += 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
            Some('.') => {
                i += 1;
                while i < c.len() && ident(c[i]) {
                    i += 1;
                }
            }
            _ => break,
        }
    }
    let rest: String = c[i..].iter().collect();
    let rhs = if let Some(r) = rest.strip_prefix("<=") {
        r
    } else if let Some(r) = rest.strip_prefix('=').filter(|r| !r.starts_with('=')) {
        r
    } else {
        return None;
    };
    let rhs = rhs.split(';').next()?;
    let rhs = rhs.split_whitespace().collect::<Vec<_>>().join(" ");
    (!rhs.is_empty()).then_some(rhs)
}

/// Bits of a literal at `width`: `'0` `'1` `'x` `'z`, `8'hff`, `4'b10x1`, `'d3`, `12`.
pub fn literal(s: &str, width: u32) -> Option<String> {
    let s: String = s.trim().chars().filter(|&c| c != '_').collect();
    let w = width.max(1) as usize;
    if let Some(fill) = s.strip_prefix('\'').filter(|f| f.len() == 1) {
        let ch = fill.chars().next()?.to_ascii_lowercase();
        return matches!(ch, '0' | '1' | 'x' | 'z').then(|| ch.to_string().repeat(w));
    }
    let (size, base, digits) = match s.split_once('\'') {
        Some((size, rest)) => {
            let rest = rest.strip_prefix(['s', 'S']).unwrap_or(rest);
            let mut it = rest.chars();
            let base = it.next()?.to_ascii_lowercase();
            (if size.is_empty() { None } else { Some(size.parse::<usize>().ok()?) }, base, it.as_str().to_lowercase())
        }
        None => (None, 'd', s.to_lowercase()),
    };
    if digits.is_empty() {
        return None;
    }
    let bits = match base {
        'b' | 'o' | 'h' => {
            let per = match base {
                'b' => 1,
                'o' => 3,
                _ => 4,
            };
            let mut out = String::new();
            for d in digits.chars() {
                if matches!(d, 'x' | 'z' | '?') {
                    out.push_str(&(if d == '?' { 'z' } else { d }).to_string().repeat(per));
                } else {
                    let v = d.to_digit(1 << per)?;
                    out.push_str(&format!("{v:0per$b}"));
                }
            }
            out
        }
        'd' => format!("{:b}", digits.parse::<u128>().ok()?),
        _ => return None,
    };
    // At its own size first (an unsized one: as wide as its digits), then at the target's width.
    let sized = resize(&bits, size.unwrap_or(bits.len().max(1)) as u32);
    Some(resize(&sized, w as u32))
}

/// `bits` (MSB first) cut or zero-extended to `width`.
pub fn resize(bits: &str, width: u32) -> String {
    let w = width.max(1) as usize;
    if bits.len() >= w {
        bits[bits.len() - w..].to_string()
    } else {
        "0".repeat(w - bits.len()) + bits
    }
}

/// Whether two values are the same at `width` (an unknown bit only equals the same unknown bit).
pub fn same(a: &str, b: &str, width: u32) -> bool {
    resize(&a.to_lowercase(), width) == resize(&b.to_lowercase(), width)
}

fn to_u128(bits: &str) -> Option<u128> {
    if bits.len() > 128 || bits.chars().any(|c| !matches!(c, '0' | '1')) {
        return None;
    }
    u128::from_str_radix(if bits.is_empty() { "0" } else { bits }, 2).ok()
}

/// Splits `e` at its top-level binary operators (outside brackets): operands and operators.
fn split_top(e: &str) -> (Vec<String>, Vec<char>) {
    let (mut parts, mut ops, mut cur, mut depth) = (vec![], vec![], String::new(), 0i32);
    let c: Vec<char> = e.chars().collect();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        // A binary operator: not doubled (&&, ||, ^~), and with an operand before it.
        let binary = depth == 0
            && matches!(ch, '+' | '-' | '&' | '|' | '^')
            && !cur.trim().is_empty()
            && c.get(i + 1).is_none_or(|n| !matches!(n, '&' | '|' | '~' | '=' | '+' | '-'))
            && (i == 0 || !matches!(c[i - 1], '&' | '|' | '\''));
        if binary {
            parts.push(std::mem::take(&mut cur));
            ops.push(ch);
        } else {
            cur.push(ch);
        }
        i += 1;
    }
    parts.push(cur);
    (parts, ops)
}

/// Evaluates `e` at `width`. `lookup` gives the bits and type of a Signal named in `e` (as written:
/// `x`, `a.b.f`, `x[3]`), `None` when there is none.
pub fn eval(
    e: &str,
    width: u32,
    enum_type: Option<TypeId>,
    db: &DesignDb,
    lookup: &mut dyn FnMut(&str) -> Option<String>,
) -> Option<String> {
    let mut e = e.trim();
    // Outer parentheses around the whole expression.
    while e.starts_with('(') && e.ends_with(')') && balanced(&e[1..e.len() - 1]) {
        e = e[1..e.len() - 1].trim();
    }
    let (parts, ops) = split_top(e);
    if !ops.is_empty() {
        let arith = ops.iter().all(|o| matches!(o, '+' | '-'));
        let bitwise = ops.iter().all(|&o| o == ops[0]) && matches!(ops[0], '&' | '|' | '^');
        if !arith && !bitwise {
            return None;
        }
        let vals: Vec<String> =
            parts.iter().map(|p| eval(p, width, enum_type, db, lookup)).collect::<Option<Vec<_>>>()?;
        let mask = if width >= 128 { u128::MAX } else { (1u128 << width) - 1 };
        if arith {
            let mut acc = to_u128(&vals[0])?;
            for (o, v) in ops.iter().zip(&vals[1..]) {
                let v = to_u128(v)?;
                acc = if *o == '+' { acc.wrapping_add(v) } else { acc.wrapping_sub(v) } & mask;
            }
            return Some(resize(&format!("{acc:b}"), width));
        }
        let mut acc: Vec<char> = vals[0].chars().collect();
        for v in &vals[1..] {
            for (a, b) in acc.iter_mut().zip(v.chars()) {
                *a = match (ops[0], *a, b) {
                    ('&', '0', _) | ('&', _, '0') => '0',
                    ('|', '1', _) | ('|', _, '1') => '1',
                    ('&', '1', '1') => '1',
                    ('|', '0', '0') => '0',
                    ('^', '0' | '1', '0' | '1') => if *a == b { '0' } else { '1' },
                    _ => 'x',
                };
            }
        }
        return Some(acc.into_iter().collect());
    }
    if let Some(rest) = e.strip_prefix('~').filter(|r| !r.starts_with(['&', '|', '^'])) {
        let v = eval(rest, width, enum_type, db, lookup)?;
        return Some(v.chars().map(|c| match c { '0' => '1', '1' => '0', _ => 'x' }).collect());
    }
    if let Some(rest) = e.strip_prefix('!').filter(|r| !r.starts_with('=')) {
        let v = eval(rest, 0, enum_type, db, lookup).or_else(|| eval(rest, 64, enum_type, db, lookup))?;
        let b = if v.contains('1') { '0' } else if v.chars().all(|c| c == '0') { '1' } else { 'x' };
        return Some(resize(&b.to_string(), width));
    }
    if e.starts_with('\'') || e.starts_with(|c: char| c.is_ascii_digit()) {
        return literal(e, width);
    }
    // An enum name (maybe package-qualified).
    let name = e.rsplit("::").next().unwrap_or(e);
    if let Some(t) = enum_type.and_then(|t| db.type_info(t)).filter(|t| t.kind == "enum") {
        if let Some(v) = t.members.iter().find(|m| m.name == name).and_then(|m| m.value) {
            return Some(resize(&format!("{v:b}"), width));
        }
    }
    if !e.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '$' | '.' | '[' | ']' | ':')) {
        return None;
    }
    // A Signal, possibly with an index that is itself a name (chain[N], chain[g]).
    let named = resolve_indices(e, db, lookup)?;
    lookup(&named).map(|b| if width == 0 { b } else { resize(&b, width) })
}

/// `x[N]` with `N` a name: the name's value as a number (`x[2]`).
fn resolve_indices(e: &str, db: &DesignDb, lookup: &mut dyn FnMut(&str) -> Option<String>) -> Option<String> {
    let mut out = String::new();
    let mut rest = e;
    while let Some(open) = rest.find('[') {
        let close = open + rest[open..].find(']')?;
        out.push_str(&rest[..=open]);
        let idx = &rest[open + 1..close];
        let mut sides = vec![];
        for side in idx.split(':') {
            let s = side.trim();
            if s.chars().all(|c| c.is_ascii_digit()) {
                sides.push(s.to_string());
            } else {
                let v = eval(s, 64, None, db, lookup)?;
                sides.push(to_u128(&v)?.to_string());
            }
        }
        out.push_str(&sides.join(":"));
        out.push(']');
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    Some(out)
}

fn balanced(s: &str) -> bool {
    let mut d = 0i32;
    for c in s.chars() {
        d += match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        if d < 0 {
            return false;
        }
    }
    d == 0
}

/// Candidates ordered: Matches, Unknown, Differs (each in trace order).
pub fn rank(mut v: Vec<Candidate>) -> Vec<Candidate> {
    v.sort_by_key(|c| c.verdict as u8);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_hand_sides() {
        let t = "  always_ff @(posedge clk)\n    if (!rst_n) dout <= '0;\n    else        dout <= din + 1'b1;\n  assign chain[0] = in_bus.pkt.data;\n  x <= a +\n       b;\n  y += 1;\n  z == 1;\n";
        assert_eq!(rhs_at(t, 2, 17).as_deref(), Some("'0"));
        assert_eq!(rhs_at(t, 3, 17).as_deref(), Some("din + 1'b1"));
        assert_eq!(rhs_at(t, 4, 10).as_deref(), Some("in_bus.pkt.data"));
        assert_eq!(rhs_at(t, 5, 3).as_deref(), Some("a + b"), "over two lines");
        assert_eq!(rhs_at(t, 6, 3), None, "+=");
        assert_eq!(rhs_at(t, 7, 3), None, "not an assignment");
    }

    #[test]
    fn literals() {
        assert_eq!(literal("'0", 4).as_deref(), Some("0000"));
        assert_eq!(literal("'1", 3).as_deref(), Some("111"));
        assert_eq!(literal("8'hA5", 8).as_deref(), Some("10100101"));
        assert_eq!(literal("8'h0_5", 8).as_deref(), Some("00000101"));
        assert_eq!(literal("4'b1x0z", 4).as_deref(), Some("1x0z"));
        assert_eq!(literal("1'b1", 8).as_deref(), Some("00000001"), "zero-extended");
        assert_eq!(literal("12", 8).as_deref(), Some("00001100"));
        assert_eq!(literal("'d3", 2).as_deref(), Some("11"));
        assert_eq!(literal("8'hff", 4).as_deref(), Some("1111"), "cut to the width");
        assert_eq!(literal("8'sh7f", 8).as_deref(), Some("01111111"));
        assert_eq!(literal("x", 8), None);
    }

    #[test]
    fn expressions() {
        // A database is only needed for enum names: an empty one here.
        let mut values = std::collections::HashMap::from([
            ("a", "0011"), ("b", "0101"), ("c", "1"), ("arr[2]", "1111"), ("N", "00000000000000000000000000000010"),
        ]);
        let mut lookup = |n: &str| values.get_mut(n).map(|v| v.to_string());
        let db = crate::design::tests_support::empty_db();
        let ev = |e: &str, w: u32, l: &mut dyn FnMut(&str) -> Option<String>| eval(e, w, None, &db, l);
        assert_eq!(ev("a + b", 4, &mut lookup).as_deref(), Some("1000"));
        assert_eq!(ev("b - a", 4, &mut lookup).as_deref(), Some("0010"));
        assert_eq!(ev("a + 1'b1", 4, &mut lookup).as_deref(), Some("0100"));
        assert_eq!(ev("(a & b)", 4, &mut lookup).as_deref(), Some("0001"));
        assert_eq!(ev("a | b | 4'b1000", 4, &mut lookup).as_deref(), Some("1111"));
        assert_eq!(ev("a ^ b", 4, &mut lookup).as_deref(), Some("0110"));
        assert_eq!(ev("~c", 1, &mut lookup).as_deref(), Some("0"));
        assert_eq!(ev("!a", 1, &mut lookup).as_deref(), Some("0"));
        assert_eq!(ev("arr[N]", 4, &mut lookup).as_deref(), Some("1111"), "an index that is a name");
        assert_eq!(ev("a + b & c", 4, &mut lookup), None, "mixed operators: not evaluated");
        assert_eq!(ev("a && b", 4, &mut lookup), None);
        assert_eq!(ev("f(a)", 4, &mut lookup), None);
        assert_eq!(ev("nothing", 4, &mut lookup), None);
        assert!(same("0101", "101", 4) && !same("0x01", "0101", 4));
    }
}
