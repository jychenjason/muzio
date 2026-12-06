//! Looking up names across the design, and where a Module is instantiated (golden/basic).
mod common;
use muzio_core::design::NameQuery;
use muzio_core::DesignDb;

fn db() -> DesignDb {
    DesignDb::open(common::golden_db("basic")).unwrap()
}

fn paths<'a>(v: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    v.into_iter().collect()
}

#[test]
fn plain_text_matches_anywhere_in_the_name_case_ignored() {
    let db = db();
    // The Instances u_stage and the generate blocks g_stage[0], g_stage[1].
    let f = db.find("STAGE", 100);
    assert_eq!(
        paths(f.scopes.iter().map(|s| s.path.as_str())),
        ["tb_top.u_dut.g_stage[0]", "tb_top.u_dut.g_stage[0].u_stage", "tb_top.u_dut.g_stage[1]", "tb_top.u_dut.g_stage[1].u_stage"]
    );
    let f = db.find("g_stage", 100);
    assert_eq!(paths(f.scopes.iter().map(|s| s.path.as_str())), ["tb_top.u_dut.g_stage[0]", "tb_top.u_dut.g_stage[1]"]);
    let f = db.find("rst", 100);
    assert!(f.signals.iter().any(|g| g.path == "tb_top.rst_n"));
    assert!(f.signals.iter().any(|g| g.path == "tb_top.u_dut.rst_n"));
    assert!(f.signals.iter().all(|g| g.name.to_lowercase().contains("rst")));
    assert_eq!(f.signal_count, f.signals.len());
}

#[test]
fn wildcards_match_the_whole_name() {
    let db = db();
    let names = |q: &str| {
        let mut v: Vec<String> = db.find(q, 100).signals.iter().map(|g| g.name.clone()).collect();
        v.dedup();
        v
    };
    assert!(names("r*").iter().all(|n| n.starts_with('r')));
    assert!(names("r*").contains(&"result".to_string()));
    assert_eq!(names("?lk").iter().filter(|n| *n != "clk").count(), 0);
    assert!(names("*pkt").iter().all(|n| n.ends_with("pkt")));
    assert!(names("st").contains(&"rst_n".to_string()), "plain text: anywhere");
    assert!(!names("st*").contains(&"rst_n".to_string()), "a wildcard: the whole name");
}

#[test]
fn a_dot_matches_on_the_path() {
    let db = db();
    let f = db.find("u_dut.r*", 100);
    let p: Vec<&str> = f.signals.iter().map(|g| g.path.as_str()).collect();
    assert!(p.contains(&"tb_top.u_dut.rst_n") && p.contains(&"tb_top.u_dut.result"), "{p:?}");
    assert!(!p.contains(&"tb_top.rst_n"), "{p:?}");
    let f = db.find("u_stage.clk", 100);
    assert_eq!(f.signals.len(), 2);
}

#[test]
fn the_limit_keeps_the_counts() {
    let db = db();
    let all = db.find("*", 10_000);
    let few = db.find("*", 3);
    assert_eq!(few.signals.len(), 3);
    assert_eq!(few.signal_count, all.signals.len());
    assert_eq!(few.signals[0].path, all.signals[0].path);
    assert!(db.find("", 10).signals.is_empty() && db.find("  ", 10).scopes.is_empty());
}

#[test]
fn instances_of_a_module() {
    let db = db();
    let v = db.instances_of("stage");
    assert_eq!(paths(v.iter().map(|s| s.path.as_str())), ["tb_top.u_dut.g_stage[0].u_stage", "tb_top.u_dut.g_stage[1].u_stage"]);
    // Where each is instantiated: in dut's source, the line of `stage #(.W(8)) u_stage (`.
    let dut = std::fs::read_to_string(common::repo().join("golden/basic/rtl/dut.sv")).unwrap();
    for s in &v {
        let l = s.loc.as_ref().unwrap();
        assert!(l.file.ends_with("rtl/dut.sv"));
        assert!(dut.lines().nth(l.line as usize - 1).unwrap().contains("u_stage"), "line {}", l.line);
    }
    assert_eq!(paths(db.instances_of("dut").iter().map(|s| s.path.as_str())), ["tb_top.u_dut"]);
    assert_eq!(paths(db.instances_of("bus_if").iter().map(|s| s.path.as_str())), ["tb_top.u_bus"]);
    assert!(db.instances_of("tb_pkg").is_empty(), "a package is not instantiated");
    assert!(db.instances_of("nothing").is_empty());
}

#[test]
fn definitions_name_the_modules_used() {
    let db = db();
    let d = db.definitions();
    let names: Vec<&str> = d.keys().copied().collect();
    assert_eq!(names, ["bus_if", "dut", "stage", "tb_top"]);
    assert!(d["stage"].unwrap().file.ends_with("rtl/stage.sv"));
}

#[test]
fn name_query_rules() {
    let q = NameQuery::new("a*c");
    assert!(q.matches("abc", "x.abc") && q.matches("ac", "") && !q.matches("abcd", ""));
    let q = NameQuery::new("x.*");
    assert!(q.matches("", "top.x.y") && q.matches("", "x.y") && !q.matches("", "top.xx.y"));
}
