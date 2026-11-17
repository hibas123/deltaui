//! The gallery's pages drawn by the GPU renderer offscreen look like the CPU renderer's (both
//! are deltaui's Vello fork, FORK-02/03). Skipped where there is no GPU adapter.
//! `GPU_OUT=<dir>` saves both pictures of every page.

use deltaui::testing::Harness;

const PAGES: [&str; 17] = [
    "counter",
    "inputs",
    "forms",
    "layout",
    "todos",
    "lists",
    "async",
    "overlays",
    "menus",
    "table",
    "more",
    "visuals",
    "canvas",
    "gestures",
    "windows",
    "theme",
    "languages",
];

/// Pixels whose largest channel difference is above `tolerance`, in a fraction of all.
fn differing<P>(a: &P, b: &P, tolerance: u8) -> f64
where
    P: std::ops::Deref<Target = [u8]>,
{
    let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
    let n = a
        .iter()
        .zip(b)
        .filter(|(p, q)| p.iter().zip(*q).any(|(x, y)| x.abs_diff(*y) > tolerance))
        .count();
    n as f64 / a.len() as f64
}

#[test]
fn pages_look_the_same_on_the_gpu() {
    let out = std::env::var("GPU_OUT").ok();
    let mut checked = 0;
    for page in PAGES {
        // SAFETY: the only test in this binary; nothing else reads the environment meanwhile.
        unsafe { std::env::set_var("DELTAUI_PAGE", page) };
        let mut h = Harness::with_size(900, 700, gallery::app);
        let cpu = h.render();
        let Some(gpu) = h.render_gpu() else {
            eprintln!("no GPU adapter: skipped");
            return;
        };
        if let Some(dir) = &out {
            cpu.save(format!("{dir}/{page}-cpu.png")).unwrap();
            gpu.save(format!("{dir}/{page}-gpu.png")).unwrap();
        }
        let (slight, strong) = (differing(&cpu, &gpu, 8), differing(&cpu, &gpu, 64));
        eprintln!(
            "{page:>10}: {:.2}% of pixels differ by more than 8, {:.3}% by more than 64",
            slight * 100.0,
            strong * 100.0
        );
        assert!(
            strong < 0.01,
            "{page}: {:.2}% of the pixels differ strongly",
            strong * 100.0
        );
        checked += 1;
    }
    assert_eq!(checked, PAGES.len());
}
