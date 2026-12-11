//! Binding between Design Database Hierarchical Paths and Waveform File variable paths.
use crate::design::{DesignDb, SignalId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Attaches a scope of a Waveform File to an Instance of the Design Database.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScopeBindingRule {
    pub wave_scope: String,
    pub design_scope: String,
}

impl ScopeBindingRule {
    fn apply(&self, wave_path: &str) -> Option<String> {
        let rest = wave_path.strip_prefix(&self.wave_scope)?;
        (rest.is_empty() || rest.starts_with('.')).then(|| format!("{}{rest}", self.design_scope))
    }
}

#[derive(Debug, Default)]
pub struct Binding {
    design_to_wave: HashMap<SignalId, String>,
    wave_to_design: HashMap<String, SignalId>,
    auto_rules: Vec<ScopeBindingRule>,
}

impl Binding {
    /// Binds every waveform variable path to a design Signal. User rules are tried first (longest
    /// wave scope wins); otherwise an automatically detected root offset (e.g. `TOP.`) is applied.
    pub fn build<'a>(
        db: &DesignDb,
        wave_paths: impl IntoIterator<Item = &'a str>,
        rules: &[ScopeBindingRule],
    ) -> Self {
        let wave_paths: Vec<&str> = wave_paths.into_iter().collect();
        let auto_rules = detect_root_offset(db, &wave_paths);
        let mut user: Vec<&ScopeBindingRule> = rules.iter().collect();
        user.sort_by_key(|r| std::cmp::Reverse(r.wave_scope.len()));

        let mut b = Binding { auto_rules, ..Default::default() };
        // Direct matches claim a Signal before alias matches (interface port views) do.
        let mut direct: HashMap<SignalId, bool> = HashMap::new();
        let mut arrays = Vec::new();
        for w in wave_paths {
            let design_path = user
                .iter()
                .find_map(|r| r.apply(w))
                .or_else(|| b.auto_rules.iter().find_map(|r| r.apply(w)))
                .unwrap_or_else(|| w.to_string());
            let design_path = normalize(&design_path);
            let Some(sig) = db.signal_by_path(&design_path) else { continue };
            // An unpacked array holds no single value: a variable of its name is a vector of its
            // 1-bit elements (a VCD's `x[0]`, `x[1]`... merged by the reader).
            if is_unpacked_array(db, sig) {
                arrays.push((sig.id, w));
                continue;
            }
            let is_direct = sig.path == design_path;
            b.wave_to_design.insert(w.to_string(), sig.id);
            let had_direct = direct.get(&sig.id).copied();
            if had_direct.is_none() || (is_direct && had_direct == Some(false)) {
                b.design_to_wave.insert(sig.id, w.to_string());
                direct.insert(sig.id, is_direct);
            }
        }
        // Elements no variable of their own was found for are bits of their array's variable.
        for (array, w) in arrays {
            let array = db.signal(array).unwrap();
            for &e in &array.elements {
                let el = db.signal(e).unwrap();
                if b.design_to_wave.contains_key(&e) || el.width != 1 {
                    continue;
                }
                let wp = format!("{w}{}", &el.path[array.path.len()..]);
                b.wave_to_design.insert(wp.clone(), e);
                b.design_to_wave.insert(e, wp);
            }
        }
        b
    }

    /// The waveform variable a design Signal is bound to; `None` means Unbound.
    pub fn wave_path(&self, sig: SignalId) -> Option<&str> {
        self.design_to_wave.get(&sig).map(String::as_str)
    }

    pub fn design_signal(&self, wave_path: &str) -> Option<SignalId> {
        self.wave_to_design.get(wave_path).copied()
    }

    /// Root offsets detected automatically (shown to the user, who may override them).
    pub fn auto_rules(&self) -> &[ScopeBindingRule] {
        &self.auto_rules
    }
}

/// Whether a Signal is an unpacked array (its elements are `x[i]`; a struct's are `x.f`). A packed
/// array of several dimensions has elements too, but may be dumped as one vector.
fn is_unpacked_array(db: &DesignDb, sig: &crate::design::Signal) -> bool {
    if sig.dims.starts_with('|') {
        return false;
    }
    sig.elements.first().and_then(|e| db.signal(*e)).is_some_and(|e| e.path[sig.path.len()..].starts_with('['))
}

/// Finds, for each Top, the wave scope that holds it when the simulator added extra root
/// scopes (e.g. Verilator's `TOP.tb_top`).
fn detect_root_offset(db: &DesignDb, wave_paths: &[&str]) -> Vec<ScopeBindingRule> {
    let mut rules = Vec::new();
    for &top_id in &db.virtual_top().children {
        let top = db.scope(top_id).unwrap();
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for w in wave_paths {
            let mut start = 0;
            for seg_end in w.match_indices('.').map(|(i, _)| i) {
                if &w[start..seg_end] == top.name {
                    *counts.entry(&w[..seg_end]).or_default() += 1;
                    break;
                }
                start = seg_end + 1;
            }
        }
        if let Some((scope, _)) = counts.into_iter().max_by_key(|(s, n)| (*n, std::cmp::Reverse(s.len()))) {
            if scope != top.path {
                rules.push(ScopeBindingRule { wave_scope: scope.to_string(), design_scope: top.path.clone() });
            }
        }
    }
    rules
}

/// Normalizes simulator naming differences: `g_blk(3)` → `g_blk[3]`, and FST array
/// elements stored as a scope (`chain.[0]`) → `chain[0]`.
fn normalize(path: &str) -> String {
    let mut path = path.replace(".[", "[");
    // wellen names the first element of a 2-D array `x.[0].x.[0].` (the element's name read as a
    // scope, then an empty name): `x[0][0]`.
    if let Some(p) = path.strip_suffix('.') {
        path = p.to_string();
        if let Some((head, last)) = path.rsplit_once('.') {
            let prev = head.rsplit_once('.').map_or(head, |(_, p)| p);
            let base = |s: &str| s.split('[').next().unwrap_or("").to_string();
            if prev.contains('[') && last.contains('[') && base(prev) == base(last) {
                path = format!("{head}{}", &last[base(last).len()..]);
            }
        }
    }
    let mut out = String::with_capacity(path.len());
    let mut chars = path.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '(' {
            let digits: String = std::iter::from_fn(|| chars.next_if(|d| d.is_ascii_digit() || *d == '-')).collect();
            if !digits.is_empty() && chars.next_if_eq(&')').is_some() {
                out.push_str(&format!("[{digits}]"));
                continue;
            }
            out.push('(');
            out.push_str(&digits);
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::normalize;
    #[test]
    fn normalizes_simulator_naming() {
        assert_eq!(normalize("a.g(0).b(12).x"), "a.g[0].b[12].x");
        assert_eq!(normalize("a.chain.[2]"), "a.chain[2]");
        assert_eq!(normalize("a.f(x)"), "a.f(x)");
        assert_eq!(normalize("a.x.[0].x.[0]."), "a.x[0][0]");
    }
}
