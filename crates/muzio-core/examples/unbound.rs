//! Lists waveform variables without a Binding, grouped by pattern: `unbound <db> <wave>`.
use std::collections::BTreeMap;
use muzio_core::{Binding, DesignDb, Waveform};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let db = DesignDb::open(&a[1]).unwrap();
    let wave = Waveform::open(&a[2]).unwrap();
    let b = Binding::build(&db, wave.var_paths(), &[]);
    let mut groups: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for p in wave.var_paths().filter(|p| b.design_signal(p).is_none()) {
        let mut key = String::new();
        let mut digits = false;
        for c in p.chars() {
            if c.is_ascii_digit() { if !digits { key.push('N'); } digits = true; } else { key.push(c); digits = false; }
        }
        let e = groups.entry(key).or_insert((0, p.to_string()));
        e.0 += 1;
    }
    let mut v: Vec<_> = groups.into_iter().collect();
    v.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
    for (k, (n, ex)) in v.iter().take(40) {
        println!("{n:5}  {k}\n       e.g. {ex}");
    }
}
