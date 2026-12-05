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

/// Reading around a time (values, windows) agrees with full loads on a real simulator's output,
/// which has many FST sections and delta cycles.
#[test]
fn ibex_streamed_reads_match_full_loads() {
    if !ready() {
        return;
    }
    let path = common::golden_wave("ibex", "fst");
    let mut loaded = Waveform::open(&path).unwrap();
    let end = loaded.end_time();
    let paths: Vec<String> = loaded.var_paths().step_by(20).map(str::to_string).collect();
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    loaded.load_many(&refs);
    for t in [0, 1, end / 3, end / 2 + 5, end - 1, end] {
        let streamed = Waveform::open(&path).unwrap().values_at(&refs, t);
        let want: Vec<_> = refs.iter().map(|p| loaded.value_at(p, t)).collect();
        assert_eq!(streamed, want, "values at {t}");
    }
    for (t0, t1, dt) in [(0, end, end / 1600), (end / 2, end / 2 + 400, 1), (end / 3, end / 3 + 4000, 7)] {
        let mut fresh = Waveform::open(&path).unwrap();
        for p in &refs {
            assert_eq!(fresh.window(p, t0, t1, dt), loaded.window(p, t0, t1, dt), "{p} {t0}..{t1} /{dt}");
        }
    }
}

#[test]
fn ibex_scanned_searches_match_loaded_searches() {
    if !ready() {
        return;
    }
    let path = common::golden_wave("ibex", "fst");
    let mut loaded = Waveform::open(&path).unwrap();
    let end = loaded.end_time();
    let paths: Vec<String> = loaded.var_paths().step_by(97).map(str::to_string).collect();
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    loaded.load_many(&refs);
    for p in &refs {
        for t in [0, 3, end / 7, end / 2 + 1, end - 2, end] {
            let mut fresh = Waveform::open(&path).unwrap();
            for forward in [true, false] {
                assert_eq!(fresh.next_change(p, t, forward), loaded.next_change(p, t, forward), "{p} from {t} fwd={forward}");
            }
            let target = loaded.value_at(p, end / 3).unwrap_or_default();
            assert_eq!(fresh.find(p, t, |b| b == target), loaded.find(p, t, |b| b == target), "{p} find from {t}");
        }
    }
}

/// Track jobs read a wide window in parts on several threads; joined, they must give the same
/// Tracks as the signal's loaded history.
#[test]
fn ibex_parallel_track_reads_match_loaded_tracks() {
    if !ready() {
        return;
    }
    use vl_core::search::Control;
    use vl_core::session::{Fetch, View};
    use vl_core::value::Radix;
    let open = || vl_core::Session::open(common::golden_db_top("ibex", "tb_ibex"), Some(&common::golden_wave("ibex", "fst")), vec![]).unwrap();
    let mut loaded = open();
    let end = loaded.end_time();
    let ids: Vec<_> = loaded.db.signals().filter(|g| loaded.binding.wave_path(g.id).is_some()).map(|g| g.id).step_by(113).collect();
    let paths: Vec<String> = ids.iter().map(|id| loaded.binding.wave_path(*id).unwrap().to_string()).collect();
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    loaded.wave.as_mut().unwrap().load_many(&refs);
    for view in [View { t0: 0, t1: end, px: 1600 }, View { t0: 0, t1: end, px: 97 }, View { t0: end / 3, t1: end, px: 1000 }] {
        // One row alone (its time cut in parts), and all rows together.
        let mut fresh = open();
        let rows: Vec<_> = ids.iter().map(|id| (*id, false)).collect();
        let (_, job) = fresh.fetch_tracks(&rows, Radix::Hex, view).unwrap();
        for (slot, d) in job.unwrap().run(&Control::default()).unwrap() {
            let want = loaded.track(ids[slot], Radix::Hex, view).unwrap();
            assert_eq!(serde_json::to_string(&d.track).unwrap(), serde_json::to_string(&want).unwrap(), "{} {view:?}", want.path);
        }
        for id in ids.iter().take(5) {
            let Fetch::Job(job) = fresh.fetch_track(*id, Radix::Hex, view, false).unwrap() else { panic!() };
            let got = job.run(&Control::default()).unwrap().pop().unwrap().1;
            let want = loaded.track(*id, Radix::Hex, view).unwrap();
            assert_eq!(serde_json::to_string(&got.track).unwrap(), serde_json::to_string(&want).unwrap(), "{} {view:?} alone", want.path);
        }
    }
}

/// Search jobs (spread over threads) find what a search of the loaded history finds.
#[test]
fn ibex_parallel_searches_match_loaded_searches() {
    if !ready() {
        return;
    }
    use vl_core::search::{Control, Query, Search};
    use vl_core::value::Radix;
    let open = || vl_core::Session::open(common::golden_db_top("ibex", "tb_ibex"), Some(&common::golden_wave("ibex", "fst")), vec![]).unwrap();
    let mut loaded = open();
    let end = loaded.end_time();
    let ids: Vec<_> = loaded.db.signals().filter(|g| loaded.binding.wave_path(g.id).is_some()).map(|g| g.id).step_by(211).collect();
    let paths: Vec<String> = ids.iter().map(|id| loaded.binding.wave_path(*id).unwrap().to_string()).collect();
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    loaded.wave.as_mut().unwrap().load_many(&refs);
    for id in &ids {
        let target = loaded.values_at(&[*id], end / 3, Radix::Hex)[0].clone().unwrap_or_default();
        for t in [0, 3, end / 7, end / 2 + 1, end - 2, end] {
            for q in [Query::Edge { forward: true }, Query::Value { text: target.clone(), radix: Radix::Hex }, Query::Value { text: "never".into(), radix: Radix::Hex }] {
                let Search::Done(want) = loaded.search(*id, t, q.clone()) else { panic!("loaded") };
                let got = match open().search(*id, t, q.clone()) {
                    Search::Done(x) => x,
                    Search::Job(j) => j.run(&Control::default()).unwrap(),
                };
                assert_eq!(got, want, "{} {q:?} from {t}", loaded.db.signal(*id).unwrap().path);
            }
        }
    }
}
