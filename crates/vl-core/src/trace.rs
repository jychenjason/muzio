//! Trace Driver / Trace Load: follow port edges across Instances to the final drive or load sites.
use crate::design::{DesignDb, Loc, SignalId};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Driver,
    Load,
}

/// One port crossed on the way: the Signal reached, and where the connection is written.
#[derive(Debug, Clone, Serialize)]
pub struct TraceStep {
    pub signal: SignalId,
    pub path: String,
    pub loc: Option<Loc>,
}

/// A final driver or load: an assignment or a read, not a port.
#[derive(Debug, Clone, Serialize)]
pub struct TraceHit {
    /// The Signal as named at the site (may be in another Instance than the traced one).
    pub signal: SignalId,
    pub path: String,
    pub kind: String,
    pub loc: Loc,
    /// Ports crossed from the traced Signal to `signal`, in order.
    pub via: Vec<TraceStep>,
}

/// Final drivers (or loads) of `signal`, following port connections in the signal-flow direction.
/// An unpacked-array element also gets the sites of its whole array (dynamic indexes), and the
/// whole array gets the sites of every element.
pub fn trace(db: &DesignDb, signal: SignalId, role: Role) -> Vec<TraceHit> {
    let site_role = match role {
        Role::Driver => "drive",
        Role::Load => "load",
    };
    let mut hits = Vec::new();
    let mut visited = HashSet::new();
    let mut stack = vec![(signal, Vec::<TraceStep>::new())];
    while let Some((sig, via)) = stack.pop() {
        if !visited.insert(sig) {
            continue;
        }
        let Some(g) = db.signal(sig) else { continue };
        let mut related = vec![sig];
        related.extend(g.parent);
        related.extend(g.elements.iter().copied());
        for &r in &related {
            let path = db.signal(r).map_or_else(String::new, |s| s.path.clone());
            for site in db.sites(r).iter().filter(|s| s.role == site_role) {
                if let Some(loc) = &site.loc {
                    hits.push(TraceHit { signal: r, path: path.clone(), kind: site.kind.clone(), loc: loc.clone(), via: via.clone() });
                }
            }
            // Signal flow: an input port is driven from outside, an output port from inside.
            let (to_outer, to_inner): (&[&str], &[&str]) = match role {
                Role::Driver => (&["in", "inout", "ref"], &["out", "inout"]),
                Role::Load => (&["out", "inout"], &["in", "inout", "ref"]),
            };
            for e in db.edges_as_inner(r).filter(|e| to_outer.contains(&e.dir.as_str())) {
                stack.push((e.outer, step(db, &via, e.outer, &e.loc)));
            }
            for e in db.edges_as_outer(r).filter(|e| to_inner.contains(&e.dir.as_str())) {
                stack.push((e.inner, step(db, &via, e.inner, &e.loc)));
            }
        }
    }
    hits.sort_by(|a, b| (&a.path, &a.loc.file, a.loc.line).cmp(&(&b.path, &b.loc.file, b.loc.line)));
    hits.dedup_by(|a, b| a.signal == b.signal && a.loc.file == b.loc.file && a.loc.line == b.loc.line);
    hits
}

fn step(db: &DesignDb, via: &[TraceStep], to: SignalId, loc: &Option<Loc>) -> Vec<TraceStep> {
    let mut v = via.to_vec();
    v.push(TraceStep { signal: to, path: db.signal(to).map_or_else(String::new, |s| s.path.clone()), loc: loc.clone() });
    v
}
