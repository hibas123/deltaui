//! Rough scaling checks for the reactive graph: `cargo run --release -p nativegui_reactive --example bench`

use std::time::Instant;

use nativegui_reactive::*;

fn time(label: &str, f: impl FnOnce()) {
    let start = Instant::now();
    f();
    println!(
        "{label:<55} {:>8.2} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
}

fn main() {
    for n in [1_000usize, 10_000, 100_000] {
        println!("--- n = {n}");
        let ((), owner) = create_root(|| {
            let shared = signal(0u64);
            let signals: Vec<_> = (0..n).map(|i| signal(i as u64)).collect();
            let sum_input = signals.clone();
            let sum = memo(move || sum_input.iter().map(|s| s.get()).sum::<u64>());

            time("create n effects reading one shared signal", || {
                for s in &signals {
                    let s = *s;
                    effect(move || {
                        shared.get();
                        s.get();
                    });
                }
            });
            time("update the shared signal (n effects re-run)", || {
                shared.set(1)
            });
            time("update one of n signals (1 effect + memo)", || {
                signals[n / 2].set(42);
                sum.get();
            });
            time("memo reading n signals: recompute", || {
                signals[0].set(7);
                sum.get();
            });
            time("batch: update all n signals", || {
                batch(|| signals.iter().for_each(|s| s.update(|v| *v += 1)));
            });
        });
        time("dispose everything", || owner.dispose());

        let ((), owner) = create_root(|| {
            let items: Vec<Owner> = (0..n).map(|_| Owner::new()).collect();
            time("dispose n sibling owners one by one", || {
                for item in items {
                    item.dispose();
                }
            });
        });
        owner.dispose();
    }
}
