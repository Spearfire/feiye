mod common;
use common::*;
use feiye_doc::WorkingDoc;
use feiye_forms::*;

/// Files with flipped and replaced bytes may be refused but never crash or hang.
#[test]
fn damaged_files_never_panic() {
    let mut base = fixture("form.pdf");
    // Uncompressed, so damage reaches the form structures.
    put(&mut base, "name", "x").unwrap();
    let good = base.bytes().to_vec();
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut readable = 0;
    for _ in 0..300 {
        let mut b = good.clone();
        for _ in 0..1 + next(12) {
            let i = next(b.len());
            b[i] = b"0123456789/[]<>()R -."[next(21)];
        }
        let Ok(mut w) = WorkingDoc::open(b, None) else { continue };
        let Ok(names) = w.doc().and_then(|d| list(d)).map(|f| f.into_iter().map(|f| (f.name, f.id)).collect::<Vec<_>>()) else { continue };
        readable += 1;
        for (n, id) in names {
            let _ = put(&mut w, &n, "Yes");
            let _ = change(&mut w, &id, serde_json::json!({"rect": [1, 1, 60, 30], "font_size": 0}));
        }
        let _ = w.edit("reset", |tx| reset(tx, None));
        let _ = w.edit("flatten", |tx| flatten(tx, None));
    }
    assert!(readable > 100, "{readable}");
}
