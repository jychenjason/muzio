//! Read-only view of a Design Database written by `muzio-index`.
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

/// An Instance made by a macro: the (outermost) macro used and the instantiation it expands to.
#[derive(Debug, Clone, Serialize)]
pub struct MacroExpansion {
    #[serde(rename = "macro")]
    pub macro_name: String,
    pub text: String,
}

/// Expanded text as printed: without the blank lines around it, the spaces at line ends, and the
/// indentation all its lines share.
fn tidy_expansion(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let first = lines.iter().position(|l| !l.is_empty()).unwrap_or(lines.len());
    let last = lines.iter().rposition(|l| !l.is_empty()).map_or(first, |i| i + 1);
    let body = &lines[first..last];
    let indent = body.iter().filter(|l| !l.is_empty()).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
    body.iter().map(|l| l.get(indent..).unwrap_or("")).collect::<Vec<_>>().join("\n")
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
    /// Its ranges, evaluated: the unpacked ones, `|`, the packed ones (`[0:1]|[7:0]`).
    pub dims: String,
    pub type_id: Option<TypeId>,
    pub loc: Option<Loc>,
    pub elements: Vec<SignalId>,
    /// An unpacked array too large to list its elements: their index range (`lo`, `hi`). An
    /// element is made when asked for ([`DesignDb::signal_by_path`] of `x[i]`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lazy_range: Option<(i64, i64)>,
}

/// Element type of a lazy array (see [`Signal::lazy_range`]).
#[derive(Debug, Clone)]
struct LazyArray {
    lo: i64,
    hi: i64,
    ty: String,
    width: u32,
    type_id: Option<TypeId>,
}

/// Ids of elements made on demand: a flag, the array's id (below 2^24) and the element's offset in
/// its range (below 2^28). They stay below 2^53, so the UI's numbers hold them exactly.
const LAZY_ID: i64 = 1 << 52;
const LAZY_OFFSET_BITS: u32 = 28;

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

/// What the preprocessor did to a source file.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SourceMarks {
    pub includes: Vec<Include>,
    /// Text left out by `ifdef and the like: from (line, column) up to (line, column).
    pub inactive: Vec<[u32; 4]>,
}

/// An `include: where the file's name is written, and the file.
#[derive(Debug, Clone, Serialize)]
pub struct Include {
    pub line: u32,
    pub col: u32,
    pub len: u32,
    pub target: String,
}

#[derive(Debug)]
pub struct DesignDb {
    marks: HashMap<String, SourceMarks>,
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
    lazy: HashMap<SignalId, LazyArray>,
    /// Values of parameters that are known integers.
    param_values: HashMap<SignalId, u64>,
    /// Paths of the packages.
    packages: Vec<String>,
    /// Instances made by a macro: the macro and the instantiation as expanded.
    macro_expansions: HashMap<ScopeId, MacroExpansion>,
    /// Elements of lazy arrays made so far. They are never removed, so references to them live as
    /// long as the database (they are leaked: few are ever made).
    made: std::sync::Mutex<HashMap<SignalId, &'static Signal>>,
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
        const COLS: &str = "SELECT id,scope_id,parent_signal_id,name,path,kind,direction,type,width,type_id,file,line,col";
        // A database written before the ranges were kept has no dims.
        let mut stmt = c
            .prepare(&format!("{COLS},dims FROM signals ORDER BY id"))
            .or_else(|_| c.prepare(&format!("{COLS},'' FROM signals ORDER BY id")))?;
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
                dims: r.get(13)?,
                type_id: r.get(9)?,
                loc: loc(&files_by_id, r.get(10)?, r.get(11)?, r.get(12)?),
                elements: vec![],
                lazy_range: None,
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
        let mut lazy = HashMap::new();
        for r in c.prepare("SELECT signal_id,lo,hi,elem_type,elem_width,elem_type_id FROM lazy_arrays")?.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, LazyArray { lo: r.get(1)?, hi: r.get(2)?, ty: r.get(3)?, width: r.get::<_, i64>(4)? as u32, type_id: r.get(5)? }))
        })? {
            let (id, a) = r?;
            if let Some(g) = signals.get_mut(&id) {
                g.lazy_range = Some((a.lo, a.hi));
            }
            lazy.insert(id, a);
        }

        // A database written before parameter values were kept has no such table.
        let mut param_values = HashMap::new();
        if let Ok(mut q) = c.prepare("SELECT signal_id, value FROM param_values") {
            for r in q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
                let (id, v) = r?;
                if let Ok(v) = v.parse() {
                    param_values.insert(id, v);
                }
            }
        }

        // Nor one written before macro expansions were.
        let mut macro_expansions = HashMap::new();
        if let Ok(mut q) = c.prepare("SELECT scope_id, macro, text FROM macro_expansions") {
            for r in q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))? {
                let (id, macro_name, text) = r?;
                macro_expansions.insert(id, MacroExpansion { macro_name, text: tidy_expansion(&text) });
            }
        }

        let mut marks: HashMap<String, SourceMarks> = HashMap::new();
        if let Ok(mut q) = c.prepare("SELECT file, line, col, len, target FROM includes ORDER BY line, col") {
            for r in q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get::<_, i64>(4)?)))? {
                let (file, line, col, len, target) = r?;
                if let (Some(f), Some(t)) = (files_by_id.get(&file), files_by_id.get(&target)) {
                    marks.entry(f.clone()).or_default().includes.push(Include { line, col, len, target: t.clone() });
                }
            }
        }
        if let Ok(mut q) = c.prepare("SELECT file, line, col, end_line, end_col FROM inactive ORDER BY line, col") {
            for r in q.query_map([], |r| Ok((r.get::<_, i64>(0)?, [r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?])))? {
                let (file, at) = r?;
                if let Some(f) = files_by_id.get(&file) {
                    marks.entry(f.clone()).or_default().inactive.push(at);
                }
            }
        }

        let packages = scopes.values().filter(|s| s.kind == "package").map(|s| s.path.clone()).collect();
        Ok(Self {
            marks,
            macro_expansions,
            lazy,
            param_values,
            packages,
            made: Default::default(),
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
        if let Some(g) = self.signals.get(&id) {
            return Some(g);
        }
        if id & LAZY_ID == 0 {
            return None;
        }
        let array = (id & !LAZY_ID) >> LAZY_OFFSET_BITS;
        let a = self.lazy.get(&array)?;
        self.element(array, a.lo + (id & ((1 << LAZY_OFFSET_BITS) - 1)))
    }

    /// Element `i` of the lazy array `array`, made now if it was not.
    fn element(&self, array: SignalId, i: i64) -> Option<&Signal> {
        let a = self.lazy.get(&array)?;
        if i < a.lo || i > a.hi || array >= 1 << 24 || i - a.lo >= 1 << LAZY_OFFSET_BITS {
            return None;
        }
        let id = LAZY_ID | (array << LAZY_OFFSET_BITS) | (i - a.lo);
        let mut made = self.made.lock().unwrap();
        if let Some(g) = made.get(&id) {
            return Some(*g);
        }
        let parent = self.signals.get(&array)?;
        let g: &'static Signal = Box::leak(Box::new(Signal {
            id,
            scope: parent.scope,
            parent: Some(array),
            name: format!("{}[{i}]", parent.name),
            path: format!("{}[{i}]", parent.path),
            kind: parent.kind.clone(),
            direction: parent.direction.clone(),
            ty: a.ty.clone(),
            width: a.width,
            // One unpacked range less.
            dims: match (parent.dims.starts_with('['), parent.dims.find(']')) {
                (true, Some(i)) => parent.dims[i + 1..].to_string(),
                (_, Some(i)) => format!("|{}", &parent.dims[i + 1..]),
                _ => parent.dims.clone(),
            },
            type_id: a.type_id,
            loc: parent.loc.clone(),
            elements: vec![],
            lazy_range: None,
        }));
        made.insert(id, g);
        Some(g)
    }

    /// `x[i]` of a lazy array `x`.
    fn lazy_element(&self, path: &str) -> Option<&Signal> {
        let (base, index) = path.strip_suffix(']')?.rsplit_once('[')?;
        let i: i64 = index.parse().ok()?;
        let array = *self.signal_by_path.get(base)?;
        self.element(array, i)
    }
    /// Paths of the packages.
    pub fn package_paths(&self) -> &[String] {
        &self.packages
    }
    /// How an Instance made by a macro reads expanded.
    pub fn macro_expansion(&self, id: ScopeId) -> Option<&MacroExpansion> {
        self.macro_expansions.get(&id)
    }
    /// The value of a parameter, when it is a known integer.
    pub fn param_value(&self, id: SignalId) -> Option<u64> {
        self.param_values.get(&id).copied()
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
        if let Some(g) = self.lazy_element(path) {
            return Some(g);
        }
        let canonical = self.resolve_alias(path)?;
        match self.signal_by_path.get(&canonical) {
            Some(id) => self.signals.get(id),
            None => self.lazy_element(&canonical),
        }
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

    /// Instances, generate blocks and packages, and Signals, whose name matches `query` (see
    /// [`NameQuery`]), each sorted by path; at most `limit` of each, with the full counts.
    pub fn find(&self, query: &str, limit: usize) -> Found<'_> {
        let q = NameQuery::new(query);
        let mut scopes: Vec<&Scope> = self
            .scopes
            .values()
            .filter(|s| !s.path.is_empty() && !matches!(s.kind.as_str(), "interface_port" | "block" | "function" | "task"))
            .filter(|s| q.matches(&s.name, &s.path))
            .collect();
        // Signals, not the elements of unpacked arrays (their array is found instead).
        let mut signals: Vec<&Signal> =
            self.signals.values().filter(|g| g.parent.is_none() && q.matches(&g.name, &g.path)).collect();
        let (scope_count, signal_count) = (scopes.len(), signals.len());
        scopes.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        signals.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        scopes.truncate(limit);
        signals.truncate(limit);
        Found { scopes, signals, scope_count, signal_count }
    }

    /// The Instances of the Module (or interface, or program) `name`, sorted by path.
    pub fn instances_of(&self, name: &str) -> Vec<&Scope> {
        let mut v: Vec<&Scope> = self
            .scopes
            .values()
            .filter(|s| s.def_name.as_deref() == Some(name) && matches!(s.kind.as_str(), "module" | "interface" | "program"))
            .collect();
        v.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        v
    }

    /// The Modules, interfaces and programs instantiated in the design, by name, with where each
    /// is defined.
    pub fn definitions(&self) -> std::collections::BTreeMap<&str, Option<&Loc>> {
        self.scopes
            .values()
            .filter(|s| matches!(s.kind.as_str(), "module" | "interface" | "program"))
            .filter_map(|s| Some((s.def_name.as_deref()?, s.def_loc.as_ref())))
            .collect()
    }

    /// Source files whose content changed since the database was built (the database is Stale if non-empty).
    /// Whether `path` is one of the design's source files.
    pub fn has_file(&self, path: &str) -> bool {
        self.files.iter().any(|(p, _)| p == path)
    }

    /// The `include directives and the inactive text of a source file.
    pub fn source_marks(&self, path: &str) -> SourceMarks {
        self.marks.get(path).cloned().unwrap_or_default()
    }

    pub fn stale_files(&self) -> Vec<String> {
        self.files
            .iter()
            .filter(|(p, h)| std::fs::read(p).map(|d| fnv1a(&d) != *h).unwrap_or(true))
            .map(|(p, _)| p.clone())
            .collect()
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    /// A database with nothing in it.
    pub fn empty_db() -> super::DesignDb {
        super::DesignDb {
            marks: Default::default(),
            scopes: Default::default(),
            signals: Default::default(),
            types: Default::default(),
            scope_by_path: Default::default(),
            signal_by_path: Default::default(),
            files: vec![],
            diagnostics: vec![],
            virtual_top: 0,
            sites: Default::default(),
            edges: vec![],
            edges_by_outer: Default::default(),
            edges_by_inner: Default::default(),
            lazy: Default::default(),
            param_values: Default::default(),
            packages: vec![],
            macro_expansions: Default::default(),
            made: Default::default(),
        }
    }
}

/// Same 64-bit FNV-1a hash `muzio-index` stores per file.
fn fnv1a(data: &[u8]) -> String {
    let mut h: u64 = 1469598103934665603;
    for &c in data {
        h ^= c as u64;
        h = h.wrapping_mul(1099511628211);
    }
    format!("{h:016x}")
}

/// What [`DesignDb::find`] found.
#[derive(Debug, Serialize)]
pub struct Found<'a> {
    pub scopes: Vec<&'a Scope>,
    pub signals: Vec<&'a Signal>,
    /// How many matched, before the limit.
    pub scope_count: usize,
    pub signal_count: usize,
}

/// A name to look for, case ignored. Plain text matches anywhere in the name; with `*` or `?` the
/// whole name must match. A query with a `.` is matched against the Hierarchical Path instead
/// (`u_dut.*` finds what is directly inside any `u_dut`, `*.u_dut.*` too).
pub struct NameQuery {
    text: String,
    glob: Option<Vec<char>>,
    on_path: bool,
}

impl NameQuery {
    pub fn new(query: &str) -> Self {
        let text = query.trim().to_lowercase();
        let glob = text.contains(['*', '?']).then(|| text.chars().collect());
        let on_path = text.contains('.');
        Self { text, glob, on_path }
    }

    pub fn matches(&self, name: &str, path: &str) -> bool {
        if self.text.is_empty() {
            return false;
        }
        let subject = if self.on_path { path } else { name }.to_lowercase();
        match &self.glob {
            None => subject.contains(&self.text),
            // A glob on a path may start anywhere in it, at a segment boundary.
            Some(g) if self.on_path => {
                let s: Vec<char> = subject.chars().collect();
                (0..s.len()).filter(|&i| i == 0 || s[i - 1] == '.').any(|i| glob(g, &s[i..]))
            }
            Some(g) => glob(g, &subject.chars().collect::<Vec<_>>()),
        }
    }
}

/// `*` (any run) and `?` (one character) against the whole of `s`.
fn glob(p: &[char], s: &[char]) -> bool {
    let (mut pi, mut si, mut star, mut mark) = (0, 0, None, 0);
    while si < s.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == s[si]) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = si;
            pi += 1;
        } else if let Some(st) = star {
            pi = st + 1;
            mark += 1;
            si = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

