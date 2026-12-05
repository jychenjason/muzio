//! Values of every 7th bound Signal compared between two Waveform Files of the same run:
//! `valdiff <db> <a> <b>`.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let db = muzio_core::DesignDb::open(&a[1]).unwrap();
    let mut wa = muzio_core::Waveform::open(&a[2]).unwrap();
    let mut wb = muzio_core::Waveform::open(&a[3]).unwrap();
    let ba = muzio_core::Binding::build(&db, wa.var_paths(), &[]);
    let bb = muzio_core::Binding::build(&db, wb.var_paths(), &[]);
    let pairs: Vec<(String, String, String)> = db
        .signals()
        .filter_map(|g| Some((g.path.clone(), ba.wave_path(g.id)?.to_string(), bb.wave_path(g.id)?.to_string())))
        .filter(|p| std::env::var("ONLY").map_or(true, |s| p.0.contains(&s)))
        .step_by(if std::env::var("ONLY").is_ok() { 1 } else { 7 })
        .collect();
    let pa: Vec<&str> = pairs.iter().map(|p| p.1.as_str()).collect();
    let pb: Vec<&str> = pairs.iter().map(|p| p.2.as_str()).collect();
    wa.load_many(&pa);
    wb.load_many(&pb);
    let end = wa.end_time();
    let (mut n, mut bad) = (0, 0);
    for t in [0, 17, end / 3 + 1, end / 2, end - 3, end] {
        for (g, x, y) in &pairs {
            n += 1;
            let (va, vb) = (wa.value_at(x, t), wb.value_at(y, t));
            if va != vb {
                bad += 1;
                if bad <= 10 { println!("{g} at {t}: {va:?} vs {vb:?}"); }
            }
        }
        let g = &pairs[pairs.len() / 2];
        assert_eq!(wa.next_change(&g.1, t, true), wb.next_change(&g.2, t, true), "{}", g.0);
    }
    println!("{} signals, {n} values compared, {bad} differ", pairs.len());
}
