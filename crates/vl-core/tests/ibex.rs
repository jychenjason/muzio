//! Scale and compatibility on ibex simple_system. Skipped unless golden/ibex/fetch.sh and
//! golden/ibex/sim.sh have been run.
mod common;
use std::time::Instant;
use vl_core::trace::{trace, Role};
use vl_core::{Binding, DesignDb, Waveform};

fn ready() -> bool {
    let ok = common::repo().join("build/corpus/ibex").exists() && common::repo().join("golden/ibex/sim.fst").exists();
    if !ok {
        eprintln!("skipped: run golden/ibex/fetch.sh and golden/ibex/sim.sh");
    }
    ok
}

#[test]
fn ibex_elaborates_without_errors() {
    if !ready() {
        return;
    }
    let db = DesignDb::open(common::golden_db_top("ibex", "tb_ibex")).unwrap();
    let errors: Vec<_> = db.diagnostics().iter().filter(|d| d.severity == "error" || d.severity == "fatal").collect();
    assert!(errors.is_empty(), "{errors:#?}");
    assert!(db.scope_by_path("tb_ibex.u_sys.u_top.u_ibex_top.u_ibex_core").is_some());
}

#[test]
fn every_ibex_waveform_variable_binds() {
    if !ready() {
        return;
    }
    let db = DesignDb::open(common::golden_db_top("ibex", "tb_ibex")).unwrap();
    let t = Instant::now();
    let wave = Waveform::open(common::golden_wave("ibex", "fst")).unwrap();
    let b = Binding::build(&db, wave.var_paths(), &[]);
    eprintln!("open + bind: {:?}", t.elapsed());
    let total = wave.var_paths().count();
    let unbound: Vec<_> = wave.var_paths().filter(|p| b.design_signal(p).is_none()).collect();
    eprintln!("{} of {total} waveform variables bound", total - unbound.len());
    // What may stay Unbound is not hierarchy: locals of unnamed procedural blocks and of
    // functions. Every variable whose scope is a known Instance, generate block or package binds.
    let in_known_scope: Vec<_> = unbound
        .iter()
        .filter(|p| {
            let scope = &p[..p.rfind('.').unwrap_or(0)];
            db.scope_by_path(&scope.replace(".[", "[")).is_some()
        })
        .collect();
    assert!(in_known_scope.is_empty(), "{} unbound in known scopes: {:#?}", in_known_scope.len(), &in_known_scope[..in_known_scope.len().min(25)]);
    assert!(unbound.len() * 100 <= total, "more than 1% unbound: {}", unbound.len());
}

#[test]
fn ibex_trace_reaches_into_the_core() {
    if !ready() {
        return;
    }
    let db = DesignDb::open(common::golden_db_top("ibex", "tb_ibex")).unwrap();
    // The instruction request goes out of the core, through ibex_top and the bus, to the RAM.
    let req = db.signal_by_path("tb_ibex.u_sys.u_top.u_ibex_top.u_ibex_core.instr_req_o").unwrap();
    let drivers = trace(&db, req.id, Role::Driver);
    assert!(!drivers.is_empty());
    assert!(drivers.iter().all(|h| h.path.contains("u_ibex_core")), "{drivers:#?}");
    let loads = trace(&db, req.id, Role::Load);
    assert!(loads.iter().any(|h| !h.path.contains("u_ibex_core")), "loads stay inside the core: {loads:#?}");
}
