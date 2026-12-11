//! Variables declared in procedural code: the static locals of functions and of begin-end blocks
//! are Signals in scopes of their own, named as Verilator names them in Waveform Files.
mod common;
use muzio_core::value::Radix;
use muzio_core::{Binding, DesignDb, Session, Waveform};

fn db() -> DesignDb {
    DesignDb::open(common::golden_db("locals")).unwrap()
}

#[test]
fn block_and_function_locals_are_signals() {
    let db = db();
    for p in [
        "tb_top.add_one.seen",
        "tb_top.unnamedblk1.a",
        "tb_top.unnamedblk1.unnamedblk2.inner",
        "tb_top.named_blk.count",
        "tb_top.unnamedblk3.b",
    ] {
        assert!(db.signal_by_path(p).is_some(), "{p} missing");
    }
    assert_eq!(db.scope_by_path("tb_top.add_one").unwrap().kind, "function");
    assert_eq!(db.scope_by_path("tb_top.unnamedblk1").unwrap().kind, "block");
    // Automatic variables live only while the function runs: not dumped, not Signals.
    assert!(db.scope_by_path("tb_top.twice").is_none());
    // A function's arguments and return value are not its locals.
    assert!(db.signal_by_path("tb_top.add_one.x").is_none());
    assert!(db.signal_by_path("tb_top.add_one.add_one").is_none());
}

#[test]
fn every_dumped_local_binds() {
    let db = db();
    for ext in ["fst", "vcd"] {
        let w = Waveform::open(common::golden_wave("locals", ext)).unwrap();
        let b = Binding::build(&db, w.var_paths(), &[]);
        let unbound: Vec<_> = w.var_paths().filter(|p| b.design_signal(p).is_none()).collect();
        assert!(unbound.is_empty(), "{ext}: {unbound:?}");
    }
}

#[test]
fn locals_have_values() {
    let mut s = Session::open(common::golden_db("locals"), Some(&common::golden_wave("locals", "fst")), vec![]).unwrap();
    let id = |s: &Session, p: &str| s.db.signal_by_path(p).unwrap().id;
    let (a, b, seen) = (id(&s, "tb_top.unnamedblk1.a"), id(&s, "tb_top.unnamedblk3.b"), id(&s, "tb_top.add_one.seen"));
    assert_eq!(s.values_at(&[a, b, seen], 5, Radix::Hex), vec![Some("'h3".into()), Some("'h5".into()), Some("'h0".into())]);
    assert_eq!(s.values_at(&[a, b, seen], 25, Radix::Hex), vec![Some("'h4".into()), Some("'ha".into()), Some("'h3".into())]);
}

#[test]
fn a_block_or_function_shows_its_own_line() {
    let s = Session::open(common::golden_db("locals"), None, vec![]).unwrap();
    let line = |p: &str| s.scope_source(s.db.scope_by_path(p).unwrap().id).unwrap().line;
    assert_eq!(line("tb_top.unnamedblk1"), Some(27));
    assert_eq!(line("tb_top.unnamedblk1.unnamedblk2"), Some(31));
    assert_eq!(line("tb_top.named_blk"), Some(37));
    assert_eq!(line("tb_top.unnamedblk3"), Some(42));
    assert_eq!(line("tb_top.add_one"), Some(11));
    assert_eq!(line("tb_top.u_pad"), Some(59));
}
