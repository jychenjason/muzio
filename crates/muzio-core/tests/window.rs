mod common;
use muzio_core::Waveform;

fn wave() -> Waveform {
    Waveform::open(common::golden_wave("basic", "fst")).unwrap()
}

#[test]
fn window_starts_with_the_value_in_effect() {
    let mut w = wave();
    let all = w.changes("tb_top.u_dut.state", 0, w.end_time()).unwrap();
    let t0 = (all[1].time + all[2].time) / 2; // between two changes
    let win = w.window("tb_top.u_dut.state", t0, w.end_time(), 0).unwrap();
    assert_eq!(win[0].time, t0);
    assert_eq!(win[0].bits, all[1].bits);
    assert_eq!(win[1..].iter().map(|c| c.time).collect::<Vec<_>>(), all[2..].iter().map(|c| c.time).collect::<Vec<_>>());
    assert!(win.iter().all(|c| !c.dense));
}

#[test]
fn window_collapses_changes_closer_than_one_pixel() {
    let mut w = wave();
    let end = w.end_time();
    // clk toggles every 5 time units; at 20 units per pixel every pixel holds several edges.
    let win = w.window("tb_top.clk", 0, end, 20).unwrap();
    // A dense band plus the value it settles to: at most two entries per pixel.
    assert!(win.len() <= 2 * (end / 20 + 2) as usize, "{} entries", win.len());
    assert!(win.iter().any(|c| c.dense));
    // Exact again when zoomed in.
    let fine = w.window("tb_top.clk", 0, 40, 1).unwrap();
    assert!(fine.iter().all(|c| !c.dense));
    assert_eq!(fine.len(), w.changes("tb_top.clk", 0, 40).unwrap().len());
}

#[test]
fn values_at_loads_many_signals_at_once() {
    let mut w = wave();
    let paths = ["tb_top.clk", "tb_top.u_dut.state", "tb_top.u_bus.pkt"];
    let v = w.values_at(&paths, 0);
    assert_eq!(v.len(), 3);
    assert!(v.iter().all(Option::is_some));
}

#[test]
fn dense_run_is_followed_by_the_settled_value() {
    let mut w = wave();
    let end = w.end_time();
    // rst_n: 0 at time 0, 1 at time 12, then stable. At a coarse resolution both changes fall in
    // the first pixel; the rest of the track must be the stable 1, not more of the dense band.
    let win = w.window("tb_top.rst_n", 0, end, 20).unwrap();
    let last = win.last().unwrap();
    assert!(!last.dense, "{win:?}");
    assert_eq!(last.bits, "1");
    assert!(last.time <= 20);
}

/// Values read from one FST section agree with full loads, at every change time (and between).
#[test]
fn streamed_values_match_loaded_values() {
    let mut w = wave();
    let paths: Vec<String> = w.var_paths().map(str::to_string).collect();
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    let mut times: Vec<u64> = w.changes("tb_top.clk", 0, w.end_time()).unwrap().iter().flat_map(|c| [c.time, c.time + 1]).collect();
    times.push(0);
    for &t in &times {
        let mut fresh = wave();
        let streamed = fresh.values_at(&refs, t);
        let loaded: Vec<_> = refs.iter().map(|p| w.value_at(p, t)).collect();
        assert_eq!(streamed, loaded, "at {t}");
    }
}

/// Windows scanned from the FST file agree with windows of loaded signals.
#[test]
fn scanned_windows_match_loaded_windows() {
    let mut loaded = wave();
    let end = loaded.end_time();
    let paths: Vec<String> = loaded.var_paths().map(str::to_string).collect();
    for p in &paths {
        for (t0, t1, dt) in [(0, end, 1), (0, end, 7), (0, end, 20), (13, 47, 1), (13, 47, 3), (end - 5, end + 50, 1)] {
            let mut fresh = wave();
            let scanned = fresh.window(p, t0, t1, dt);
            loaded.load_many(&[p]);
            let want = loaded.window(p, t0, t1, dt);
            assert_eq!(scanned, want, "{p} {t0}..{t1} /{dt}");
        }
    }
}

/// Edge and value search on signals that are not loaded agree with loaded ones, from every time.
#[test]
fn scanned_searches_match_loaded_searches() {
    let mut loaded = wave();
    let end = loaded.end_time();
    let paths: Vec<String> = loaded.var_paths().map(str::to_string).collect();
    for p in &paths {
        loaded.load_many(&[p]);
        let values: Vec<String> = loaded.changes(p, 0, end).unwrap().into_iter().map(|c| c.bits).collect();
        for t in 0..=end + 1 {
            let mut fresh = wave();
            for forward in [true, false] {
                assert_eq!(fresh.next_change(p, t, forward), loaded.next_change(p, t, forward), "{p} from {t} fwd={forward}");
            }
            for v in &values {
                let want = loaded.find(p, t, |b| b == v);
                assert_eq!(fresh.find(p, t, |b| b == v), want, "{p} find {v} from {t}");
            }
        }
    }
}
