//! Aliases: names shown for the values of a signal instead of numbers, as for the states of an
//! FSM kept in parameters. They come from an alias file, from the user, or from the source: the
//! parameters assigned to the signal and those its `case` statements test it against.
use crate::design::{DesignDb, SignalId};
use std::collections::HashMap;

/// Value → name.
pub type Alias = HashMap<u64, String>;

/// Reads an alias file: one `value name` (or `name value`) per line. A value is decimal, `0x…`,
/// `0b…` or a Verilog literal (`2'b01`, `'hff`, `8'd3`); `#` and `//` start comments; `=`, `,`
/// and `:` may stand between the two.
pub fn parse(text: &str) -> Result<Vec<(u64, String)>, String> {
    let mut out: Vec<(u64, String)> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.split("//").next().unwrap_or("").split('#').next().unwrap_or("");
        let words: Vec<&str> = line.split(|c: char| c.is_whitespace() || matches!(c, '=' | ',' | ':')).filter(|w| !w.is_empty()).collect();
        if words.is_empty() {
            continue;
        }
        let pair = match words[..] {
            [a, b] => match (number(a), number(b)) {
                (Some(v), None) if is_name(b) => Some((v, b)),
                (None, Some(v)) if is_name(a) => Some((v, a)),
                _ => None,
            },
            _ => None,
        };
        let Some((v, name)) = pair else { return Err(format!("line {}: expected a value and a name: {}", i + 1, line.trim())) };
        match out.iter_mut().find(|(x, _)| *x == v) {
            Some(e) => e.1 = name.to_string(),
            None => out.push((v, name.to_string())),
        }
    }
    Ok(out)
}

/// A number as written in an alias file or in Verilog (no x or z).
pub fn number(w: &str) -> Option<u64> {
    let w = w.replace('_', "");
    let (base, digits) = if let Some(q) = w.find('\'') {
        if !w[..q].chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let r = w[q + 1..].trim_start_matches(['s', 'S']);
        let mut ch = r.chars();
        let base = match ch.next()?.to_ascii_lowercase() {
            'h' => 16,
            'd' => 10,
            'o' => 8,
            'b' => 2,
            _ => return None,
        };
        (base, ch.as_str().to_string())
    } else if let Some(h) = w.strip_prefix("0x").or_else(|| w.strip_prefix("0X")) {
        (16, h.to_string())
    } else if let Some(b) = w.strip_prefix("0b").or_else(|| w.strip_prefix("0B")) {
        (2, b.to_string())
    } else {
        (10, w.clone())
    };
    if digits.is_empty() {
        return None;
    }
    u64::from_str_radix(&digits, base).ok()
}

fn is_name(w: &str) -> bool {
    w.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') && w.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '.' | '-'))
}

/// An identifier (`NAME` or `pkg::NAME`) and nothing else.
fn ident(s: &str) -> Option<&str> {
    let s = s.trim().trim_start_matches('(').trim_end_matches(')').trim();
    let ok = !s.is_empty()
        && s.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && s.split("::").all(|p| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '_'));
    ok.then_some(s)
}

/// The value of the parameter `name` as written in the source of `scope`: looked up from the
/// scope outwards, then in packages (`pkg::NAME`, or imported).
pub fn param_named(db: &DesignDb, scope: &str, name: &str) -> Option<u64> {
    let param = |path: &str| db.signal_by_path(path).filter(|g| g.kind == "parameter").and_then(|g| db.param_value(g.id));
    if let Some((pkg, n)) = name.split_once("::") {
        return param(&format!("{pkg}.{n}"));
    }
    let mut prefix = scope.to_string();
    loop {
        let full = if prefix.is_empty() { name.to_string() } else { format!("{prefix}.{name}") };
        if let Some(v) = param(&full) {
            return Some(v);
        }
        if prefix.is_empty() {
            break;
        }
        prefix.truncate(prefix.rfind('.').unwrap_or(0));
    }
    db.package_paths().iter().find_map(|p| param(&format!("{p}.{name}")))
}

/// The signal (not a parameter) `name` as written in the source of `scope`, looked up from the
/// scope outwards.
fn signal_named(db: &DesignDb, scope: &str, name: &str) -> Option<SignalId> {
    let mut prefix = scope.to_string();
    loop {
        let full = if prefix.is_empty() { name.to_string() } else { format!("{prefix}.{name}") };
        if let Some(g) = db.signal_by_path(&full).filter(|g| g.kind != "parameter") {
            return Some(g.id);
        }
        if prefix.is_empty() {
            return None;
        }
        prefix.truncate(prefix.rfind('.').unwrap_or(0));
    }
}

/// Labels of the `case` statements of `text` that test `sig` (`case (sig)`, also `unique case`,
/// `casez`…): the items' expressions that are plain identifiers. Nested statements are skipped.
pub fn case_labels(text: &str, sig: &str) -> Vec<String> {
    case_index(text).remove(sig).unwrap_or_default()
}

/// [`case_labels`] of every signal at once: selector name → labels.
pub fn case_index(text: &str) -> HashMap<String, Vec<String>> {
    let words = tokens(text);
    let mut index: HashMap<String, Vec<String>> = HashMap::new();
    for i in 0..words.len() {
        let is_case = matches!(words[i].1, "case" | "casez" | "casex");
        if !(is_case && words.get(i + 1).map(|w| w.1) == Some("(") && words.get(i + 2).is_some_and(|w| ident(w.1).is_some()) && words.get(i + 3).map(|w| w.1) == Some(")")) {
            continue;
        }
        let out = index.entry(words[i + 2].1.to_string()).or_default();
        // Items start after the header, after each `;` or `end` at depth 0, and after an item's
        // statement; a label is `A:` or `A, B:` right there.
        let mut j = i + 4;
        let mut depth = 0i32;
        let mut at_item = true;
        while j < words.len() {
            let w = words[j].1;
            if depth == 0 && at_item {
                at_item = false;
                // `end : name` closes a named block.
                if w == ":" && words.get(j + 1).is_some_and(|n| ident(n.1).is_some()) {
                    j += 2;
                    at_item = true;
                    continue;
                }
                // A label: `A (, B)* :`, a single colon (not `::`).
                let mut k = j;
                let mut names = vec![];
                let mut label = false;
                while let Some(n) = words.get(k).and_then(|w| ident(w.1)) {
                    if matches!(n, "default" | "begin" | "if" | "end" | "endcase") {
                        break;
                    }
                    names.push(n.to_string());
                    match words.get(k + 1).map(|w| w.1) {
                        Some(",") => k += 2,
                        Some(":") => {
                            label = true;
                            break;
                        }
                        _ => break,
                    }
                }
                if label {
                    out.extend(names);
                    j = k + 2;
                    continue;
                }
            }
            match w {
                "case" | "casez" | "casex" | "begin" | "fork" => depth += 1,
                "end" | "join" | "join_any" | "join_none" => {
                    depth -= 1;
                    at_item |= depth == 0;
                }
                "endcase" if depth == 0 => break,
                "endcase" => {
                    depth -= 1;
                    at_item |= depth == 0;
                }
                ";" if depth == 0 => at_item = true,
                _ => {}
            }
            j += 1;
        }
    }
    index
}

/// Words and single punctuation of Verilog source, comments and strings left out, each with its
/// byte offset. `::` stays inside a word.
fn tokens(text: &str) -> Vec<(usize, &str)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
        } else if c == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i += 1;
        } else if c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c == b'\'' {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'_' | b'$' | b'\'') || (b[i] == b':' && b.get(i + 1) == Some(&b':') && b.get(i + 2).is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_'))) {
                i += if b[i] == b':' { 2 } else { 1 };
            }
            out.push((s, &text[s..i]));
        } else if c.is_ascii_whitespace() {
            i += 1;
        } else {
            out.push((i, &text[i..i + 1]));
            i += 1;
        }
    }
    out
}

/// Source files and the `case` statements of their Modules, read once.
#[derive(Default)]
pub struct SourceCache {
    files: HashMap<String, Option<std::sync::Arc<str>>>,
    /// Byte offset of each line's start, by file.
    lines: HashMap<String, std::sync::Arc<Vec<usize>>>,
    cases: HashMap<(String, u32), std::sync::Arc<HashMap<String, Vec<String>>>>,
}

impl SourceCache {
    fn text(&mut self, file: &str) -> Option<std::sync::Arc<str>> {
        self.files.entry(file.to_string()).or_insert_with(|| std::fs::read_to_string(file).ok().map(Into::into)).clone()
    }
    /// The text of `file` from the start of `line` (1-based) on.
    fn from_line(&mut self, file: &str, line: u32) -> Option<(std::sync::Arc<str>, usize)> {
        let text = self.text(file)?;
        let starts = self
            .lines
            .entry(file.to_string())
            .or_insert_with(|| std::sync::Arc::new(std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect()))
            .clone();
        let at = *starts.get(line.checked_sub(1)? as usize)?;
        Some((text, at))
    }
    /// Selector → labels of the Module defined at `line` of `file`.
    fn cases(&mut self, file: &str, line: u32) -> std::sync::Arc<HashMap<String, Vec<String>>> {
        if let Some(c) = self.cases.get(&(file.to_string(), line)) {
            return c.clone();
        }
        let c: std::sync::Arc<HashMap<String, Vec<String>>> = std::sync::Arc::new(self.text(file).map(|t| case_index(module_text(&t, line))).unwrap_or_default());
        self.cases.insert((file.to_string(), line), c.clone());
        c
    }
}

/// The text of the Module around `line` (1-based): from that line to its `endmodule`.
fn module_text(text: &str, line: u32) -> &str {
    let start = text.split_inclusive('\n').take(line.saturating_sub(1) as usize).map(str::len).sum::<usize>().min(text.len());
    let rest = &text[start..];
    let end = rest.find("endmodule").or_else(|| rest.find("endinterface")).unwrap_or(rest.len());
    &rest[..end]
}

/// How sure [`from_source`] must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Evidence {
    /// Looks like an FSM: its `case` statements list parameters of two values, or parameters of
    /// three values are assigned to it. For names given without being asked.
    Fsm,
    /// Any parameter assigned to it or listed by its `case` statements.
    Any,
}

/// Names for the values of `signal` from the source: the parameters assigned to it (by its
/// drivers, followed through ports and plain copies) and the parameters its `case` statements
/// list. Empty for an enum (it has names already) and when the `need`ed evidence is missing.
pub fn from_source(db: &DesignDb, signal: SignalId, src: &mut SourceCache, need: Evidence) -> Vec<(u64, String)> {
    let Some(g) = db.signal(signal) else { return vec![] };
    if g.kind == "parameter" || g.width == 0 || g.width > 64 || g.type_id.and_then(|t| db.type_info(t)).is_some_and(|t| t.kind == "enum") {
        return vec![];
    }
    let fits = |v: u64| g.width >= 64 || v >> g.width == 0;
    let mut out: Vec<(u64, String)> = Vec::new();
    // Distinct values assigned, and listed by case statements, by name.
    let (mut assigned, mut listed) = (Vec::<u64>::new(), Vec::<u64>::new());
    let mut add = |v: u64, name: &str, from_case: bool| {
        let short = name.rsplit("::").next().unwrap_or(name).to_string();
        if !fits(v) {
            return;
        }
        let list = if from_case { &mut listed } else { &mut assigned };
        if !list.contains(&v) {
            list.push(v);
        }
        if !out.iter().any(|(x, _)| *x == v) {
            out.push((v, short));
        }
    };
    // The signals that hold this value: itself, those that drive it through ports, and those
    // copied into it (`assign o = st;`), each looked at once.
    let mut seen = vec![signal];
    let mut todo = vec![signal];
    while let Some(sig) = todo.pop() {
        if seen.len() > 32 {
            break;
        }
        for hit in crate::trace::trace(db, sig, crate::trace::Role::Driver) {
            let Some((text, at)) = src.from_line(&hit.loc.file, hit.loc.line) else { continue };
            let scope = db.signal(hit.signal).and_then(|h| db.scope(h.scope)).map(|s| s.path.as_str()).unwrap_or("");
            let mut more = vec![hit.signal];
            // A site that writes a wider signal (the struct around a field) says nothing of this one.
            let same_width = db.signal(hit.signal).is_some_and(|h| h.width == g.width);
            if let Some(name) = crate::active::rhs_at(&text[at..], 1, hit.loc.col).as_deref().and_then(ident).filter(|_| same_width) {
                if let Some(v) = param_named(db, scope, name) {
                    add(v, name, false);
                } else if let Some(c) = signal_named(db, scope, name).filter(|c| db.signal(*c).is_some_and(|c| c.width == g.width)) {
                    more.push(c);
                }
            }
            for m in more {
                if !seen.contains(&m) {
                    seen.push(m);
                    todo.push(m);
                }
            }
        }
        let Some(hg) = db.signal(sig) else { continue };
        let Some(s) = db.scope(hg.scope) else { continue };
        // The Module's source: of the Instance around a generate block.
        let mut inst = s;
        while inst.def_loc.is_none() {
            match inst.parent.and_then(|p| db.scope(p)) {
                Some(p) => inst = p,
                None => break,
            }
        }
        let Some(def) = inst.def_loc.as_ref() else { continue };
        let cases = src.cases(&def.file, def.line);
        for name in cases.get(&hg.name).into_iter().flatten() {
            if let Some(v) = param_named(db, &s.path, name) {
                add(v, name, true);
            }
        }
    }
    let fsm = listed.len() >= 2 || assigned.len() >= 3;
    if out.is_empty() || (need == Evidence::Fsm && !fsm) {
        return vec![];
    }
    out.sort_by_key(|(v, _)| *v);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(number("12"), Some(12));
        assert_eq!(number("0x1f"), Some(31));
        assert_eq!(number("0b101"), Some(5));
        assert_eq!(number("2'b01"), Some(1));
        assert_eq!(number("'hff"), Some(255));
        assert_eq!(number("8'sd3"), Some(3));
        assert_eq!(number("4'b1_0_0_1"), Some(9));
        assert_eq!(number("IDLE"), None);
        assert_eq!(number("2'bx1"), None);
    }

    #[test]
    fn files() {
        let a = parse("# states\n0 IDLE\n2'b01 = WAIT  // comment\nSEND 'h2\n\nDONE, 3\n1 WAIT2\n").unwrap();
        assert_eq!(a, vec![(0, "IDLE".into()), (1, "WAIT2".into()), (2, "SEND".into()), (3, "DONE".into())]);
        assert!(parse("0 IDLE extra").unwrap_err().starts_with("line 1"));
        assert!(parse("IDLE BUSY").is_err());
    }

    #[test]
    fn labels_of_a_case() {
        let src = "always_comb begin\n  case (st)\n    S_IDLE: if (go) n = S_WAIT;\n    S_WAIT, S_HOLD: begin\n      case (x) A: y = 1; B: y = 2; endcase\n      n = S_SEND;\n    end\n    pkg::S_SEND: n = S_DONE; // S_FAKE: no\n    default: n = S_IDLE;\n  endcase\n  case (other) Q: n = 0; endcase\n  unique case (st) S_DONE : n = 0; endcase\nend";
        assert_eq!(case_labels(src, "st"), vec!["S_IDLE", "S_WAIT", "S_HOLD", "pkg::S_SEND", "S_DONE"]);
        assert_eq!(case_labels(src, "x"), vec!["A", "B"]);
    }
}
