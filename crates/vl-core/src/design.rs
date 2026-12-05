//! Read-only view of a Design Database written by `vl-index`.
use crate::Result;
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

pub type ScopeId = i64;
pub type SignalId = i64;
pub type TypeId = i64;

#[derive(Debug, Clone, Serialize)]
pub struct Loc {
    pub file: String,
    pub line: u32,
    pub col: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct Scope {
    pub id: ScopeId,
    pub parent: Option<ScopeId>,
    pub name: String,
    pub path: String,
    /// virtual_top | module | interface | program | generate | interface_port
    pub kind: String,
    pub def_name: Option<String>,
    pub def_loc: Option<Loc>,
    pub loc: Option<Loc>,
    /// For an interface_port: the interface Instance it connects to.
    pub target_path: Option<String>,
    pub children: Vec<ScopeId>,
    pub signals: Vec<SignalId>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Signal {
    pub id: SignalId,
    pub scope: ScopeId,
    /// Set for an element of an unpacked array.
    pub parent: Option<SignalId>,
    pub name: String,
    pub path: String,
    /// net | variable | parameter
    pub kind: String,
    pub direction: Option<String>,
    pub ty: String,
    pub width: u32,
    pub type_id: Option<TypeId>,
    pub loc: Option<Loc>,
    pub elements: Vec<SignalId>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TypeMember {
    pub name: String,
    /// Enum: the value of this name.
    pub value: Option<u64>,
    /// Struct: bit range of the field.
    pub lsb: u32,
    pub width: u32,
    pub type_id: Option<TypeId>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TypeInfo {
    pub id: TypeId,
    /// enum | struct
    pub kind: String,
    pub name: String,
    pub members: Vec<TypeMember>,
}

/// A place where a Signal is driven or read.
#[derive(Debug, Clone, Serialize)]
pub struct Site {
    pub signal: SignalId,
    /// drive | load
    pub role: String,
    /// assign | always_ff | always_comb | always | initial | initializer | ...
    pub kind: String,
    pub loc: Option<Loc>,
}

/// A port connection between the outer Signal and the port's internal Signal of a child Instance.
#[derive(Debug, Clone, Serialize)]
pub struct PortEdge {
    pub outer: SignalId,
    pub inner: SignalId,
    /// in | out | inout | ref
    pub dir: String,
    pub loc: Option<Loc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Diagnostic {
    pub severity: String,
    pub message: String,
    pub loc: Option<Loc>,
}

#[derive(Debug)]
pub struct DesignDb {
    scopes: HashMap<ScopeId, Scope>,
    signals: HashMap<SignalId, Signal>,
    types: HashMap<TypeId, TypeInfo>,
    scope_by_path: HashMap<String, ScopeId>,
    signal_by_path: HashMap<String, SignalId>,
    files: Vec<(String, String)>,
    diagnostics: Vec<Diagnostic>,
    virtual_top: ScopeId,
    sites: HashMap<SignalId, Vec<Site>>,
    edges: Vec<PortEdge>,
    edges_by_outer: HashMap<SignalId, Vec<usize>>,
    edges_by_inner: HashMap<SignalId, Vec<usize>>,
}

fn loc(files: &HashMap<i64, String>, file: Option<i64>, line: Option<i64>, col: Option<i64>) -> Option<Loc> {
    Some(Loc {
        file: files.get(&file?)?.clone(),
        line: line? as u32,
        col: col.unwrap_or(1) as u32,
    })
}

impl DesignDb {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;

        let mut files_by_id = HashMap::new();
        let mut files = Vec::new();
        for r in c
            .prepare("SELECT id, path, hash FROM files")?
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        {
            let (id, p, h) = r?;
            files_by_id.insert(id, p.clone());
            files.push((p, h));
        }

        let mut scopes = HashMap::new();
        let mut virtual_top = 0;
        let mut stmt = c.prepare(
            "SELECT id,parent_id,name,path,kind,def_name,def_file,def_line,file,line,col,target_path FROM scopes ORDER BY id",
        )?;
        for r in stmt.query_map([], |r| {
            Ok(Scope {
                id: r.get(0)?,
                parent: r.get(1)?,
                name: r.get(2)?,
                path: r.get(3)?,
                kind: r.get(4)?,
                def_name: r.get(5)?,
                def_loc: loc(&files_by_id, r.get(6)?, r.get(7)?, None),
                loc: loc(&files_by_id, r.get(8)?, r.get(9)?, r.get(10)?),
                target_path: r.get(11)?,
                children: vec![],
                signals: vec![],
            })
        })? {
            let s = r?;
            if s.kind == "virtual_top" {
                virtual_top = s.id;
            }
            scopes.insert(s.id, s);
        }
        let mut order: Vec<ScopeId> = scopes.keys().copied().collect();
        order.sort();
        for id in &order {
            if let Some(p) = scopes[id].parent {
                scopes.get_mut(&p).unwrap().children.push(*id);
            }
        }

        let mut signals = HashMap::new();
        let mut stmt = c.prepare(
            "SELECT id,scope_id,parent_signal_id,name,path,kind,direction,type,width,type_id,file,line,col FROM signals ORDER BY id",
        )?;
        let mut sig_order = Vec::new();
        for r in stmt.query_map([], |r| {
            Ok(Signal {
                id: r.get(0)?,
                scope: r.get(1)?,
                parent: r.get(2)?,
                name: r.get(3)?,
                path: r.get(4)?,
                kind: r.get(5)?,
                direction: r.get(6)?,
                ty: r.get(7)?,
                width: r.get::<_, i64>(8)? as u32,
                type_id: r.get(9)?,
                loc: loc(&files_by_id, r.get(10)?, r.get(11)?, r.get(12)?),
                elements: vec![],
            })
        })? {
            let s = r?;
            sig_order.push(s.id);
            signals.insert(s.id, s);
        }
        for id in sig_order {
            let (scope, parent) = (signals[&id].scope, signals[&id].parent);
            match parent {
                Some(p) => signals.get_mut(&p).unwrap().elements.push(id),
                None => scopes.get_mut(&scope).unwrap().signals.push(id),
            }
        }

        let mut types: HashMap<TypeId, TypeInfo> = HashMap::new();
        for r in c.prepare("SELECT id,kind,name FROM types")?.query_map([], |r| {
            Ok(TypeInfo { id: r.get(0)?, kind: r.get(1)?, name: r.get(2)?, members: vec![] })
        })? {
            let t = r?;
            types.insert(t.id, t);
        }
        for r in c
            .prepare("SELECT type_id,name,value,lsb,width,member_type_id FROM type_members ORDER BY type_id, ord")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    TypeMember {
                        name: r.get(1)?,
                        value: r.get::<_, Option<String>>(2)?.and_then(|v| v.parse().ok()),
                        lsb: r.get::<_, Option<i64>>(3)?.unwrap_or(0) as u32,
                        width: r.get::<_, Option<i64>>(4)?.unwrap_or(0) as u32,
                        type_id: r.get(5)?,
                    },
                ))
            })?
        {
            let (tid, m) = r?;
            types.get_mut(&tid).unwrap().members.push(m);
        }

        let mut diagnostics = Vec::new();
        for r in c.prepare("SELECT severity,message,file,line,col FROM diagnostics")?.query_map([], |r| {
            Ok(Diagnostic {
                severity: r.get(0)?,
                message: r.get(1)?,
                loc: loc(&files_by_id, r.get(2)?, r.get(3)?, r.get(4)?),
            })
        })? {
            diagnostics.push(r?);
        }

        let mut sites: HashMap<SignalId, Vec<Site>> = HashMap::new();
        for r in c.prepare("SELECT signal_id,role,kind,file,line,col FROM sites ORDER BY rowid")?.query_map([], |r| {
            Ok(Site {
                signal: r.get(0)?,
                role: r.get(1)?,
                kind: r.get(2)?,
                loc: loc(&files_by_id, r.get(3)?, r.get(4)?, r.get(5)?),
            })
        })? {
            let site = r?;
            sites.entry(site.signal).or_default().push(site);
        }
        let mut edges = Vec::new();
        let (mut edges_by_outer, mut edges_by_inner): (HashMap<SignalId, Vec<usize>>, HashMap<SignalId, Vec<usize>>) =
            Default::default();
        for r in c.prepare("SELECT outer_id,inner_id,dir,file,line,col FROM port_edges ORDER BY rowid")?.query_map([], |r| {
            Ok(PortEdge {
                outer: r.get(0)?,
                inner: r.get(1)?,
                dir: r.get(2)?,
                loc: loc(&files_by_id, r.get(3)?, r.get(4)?, r.get(5)?),
            })
        })? {
            let e = r?;
            edges_by_outer.entry(e.outer).or_default().push(edges.len());
            edges_by_inner.entry(e.inner).or_default().push(edges.len());
            edges.push(e);
        }

        let scope_by_path = scopes.values().map(|s| (s.path.clone(), s.id)).collect();
        let signal_by_path = signals.values().map(|s| (s.path.clone(), s.id)).collect();
        Ok(Self {
            scopes,
            signals,
            types,
            scope_by_path,
            signal_by_path,
            files,
            diagnostics,
            virtual_top,
            sites,
            edges,
            edges_by_outer,
            edges_by_inner,
        })
    }

    pub fn virtual_top(&self) -> &Scope {
        &self.scopes[&self.virtual_top]
    }
    pub fn scope(&self, id: ScopeId) -> Option<&Scope> {
        self.scopes.get(&id)
    }
    pub fn signal(&self, id: SignalId) -> Option<&Signal> {
        self.signals.get(&id)
    }
    pub fn type_info(&self, id: TypeId) -> Option<&TypeInfo> {
        self.types.get(&id)
    }
    /// Paths of all Instances, generate blocks and packages, sorted.
    pub fn scope_paths(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.scopes.values().map(|s| s.path.as_str()).filter(|p| !p.is_empty()).collect();
        v.sort_unstable();
        v
    }

    pub fn scope_by_path(&self, path: &str) -> Option<&Scope> {
        self.scope_by_path.get(path).and_then(|id| self.scopes.get(id))
    }
    pub fn signals(&self) -> impl Iterator<Item = &Signal> {
        self.signals.values()
    }
    pub fn sites(&self, signal: SignalId) -> &[Site] {
        self.sites.get(&signal).map_or(&[], Vec::as_slice)
    }
    /// Port edges where `signal` is the outer (parent-side) Signal.
    pub fn edges_as_outer(&self, signal: SignalId) -> impl Iterator<Item = &PortEdge> {
        self.edges_by_outer.get(&signal).into_iter().flatten().map(|&i| &self.edges[i])
    }
    /// Port edges where `signal` is the port's internal Signal.
    pub fn edges_as_inner(&self, signal: SignalId) -> impl Iterator<Item = &PortEdge> {
        self.edges_by_inner.get(&signal).into_iter().flatten().map(|&i| &self.edges[i])
    }
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Looks up a Signal by Hierarchical Path. A path through an interface port
    /// (e.g. `tb.u_dut.in_bus.pkt`) resolves to the signal of the interface Instance it connects to.
    pub fn signal_by_path(&self, path: &str) -> Option<&Signal> {
        if let Some(id) = self.signal_by_path.get(path) {
            return self.signals.get(id);
        }
        let canonical = self.resolve_alias(path)?;
        self.signal_by_path.get(&canonical).and_then(|id| self.signals.get(id))
    }

    /// Rewrites the longest interface-port prefix of `path` to the interface Instance it connects to.
    pub fn resolve_alias(&self, path: &str) -> Option<String> {
        let mut end = path.len();
        while let Some(dot) = path[..end].rfind('.') {
            let prefix = &path[..dot];
            if let Some(scope) = self.scope_by_path(prefix) {
                if let Some(target) = &scope.target_path {
                    return Some(format!("{target}{}", &path[dot..]));
                }
            }
            end = dot;
        }
        None
    }

    /// Source files whose content changed since the database was built (the database is Stale if non-empty).
    /// Whether `path` is one of the design's source files.
    pub fn has_file(&self, path: &str) -> bool {
        self.files.iter().any(|(p, _)| p == path)
    }

    pub fn stale_files(&self) -> Vec<String> {
        self.files
            .iter()
            .filter(|(p, h)| std::fs::read(p).map(|d| fnv1a(&d) != *h).unwrap_or(true))
            .map(|(p, _)| p.clone())
            .collect()
    }
}

/// Same 64-bit FNV-1a hash `vl-index` stores per file.
fn fnv1a(data: &[u8]) -> String {
    let mut h: u64 = 1469598103934665603;
    for &c in data {
        h ^= c as u64;
        h = h.wrapping_mul(1099511628211);
    }
    format!("{h:016x}")
}
