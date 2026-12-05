//! Design signals bound in one Waveform File and not the other: `bindiff <db> <a> <b>`.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let db = muzio_core::DesignDb::open(&a[1]).unwrap();
    let wa = muzio_core::Waveform::open(&a[2]).unwrap();
    let wb = muzio_core::Waveform::open(&a[3]).unwrap();
    let ba = muzio_core::Binding::build(&db, wa.var_paths(), &[]);
    let bb = muzio_core::Binding::build(&db, wb.var_paths(), &[]);
    let (mut only_a, mut only_b) = (vec![], vec![]);
    for g in db.signals() {
        match (ba.wave_path(g.id), bb.wave_path(g.id)) {
            (Some(p), None) => only_a.push(format!("{}  <- {p}", g.path)),
            (None, Some(p)) => only_b.push(format!("{}  <- {p}", g.path)),
            _ => {}
        }
    }
    println!("only in {}: {}", a[2], only_a.len());
    for s in only_a.iter().take(15) { println!("  {s}"); }
    println!("only in {}: {}", a[3], only_b.len());
    for s in only_b.iter().take(15) { println!("  {s}"); }
}
