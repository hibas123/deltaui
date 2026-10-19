//! PATCH (deltaui): per-second timing of the GPU redraw path, for finding out where frames go.
//! On with `DELTAUI_FRAME_STATS=1` in the environment (Android: also when it was set while the
//! library was built, or through the system property `debug.deltaui.frame_stats` where apps may
//! read it); the lines show up on stderr / in logcat.

use std::cell::RefCell;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Totals {
    frames: u32,
    /// `render_root.redraw()`: animation, layout, paint (scene building).
    scene: Duration,
    /// `get_current_texture`: waits for the display.
    acquire: Duration,
    /// `render_to_texture`: encoding the GPU work.
    encode: Duration,
    /// Blit, submit and present.
    present: Duration,
    /// Waiting for the GPU to finish.
    gpu_wait: Duration,
    /// Time between the starts of two redraws.
    max_gap: Duration,
    gap_total: Duration,
}

struct State {
    started: Instant,
    last_frame: Option<Instant>,
    totals: Totals,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static ENABLED: std::cell::OnceCell<bool> = const { std::cell::OnceCell::new() };
}

fn enabled() -> bool {
    ENABLED.with(|e| {
        *e.get_or_init(|| {
            let on = enabled_uncached();
            eprintln!("deltaui frame stats: {}", if on { "on" } else { "off" });
            on
        })
    })
}

fn enabled_uncached() -> bool {
    {
        {
            // Also at build time, for Android builds (apps can't set environment variables):
            // `DELTAUI_FRAME_STATS=1 android/build.sh --release --install`.
            if std::env::var_os("DELTAUI_FRAME_STATS").is_some()
                || option_env!("DELTAUI_FRAME_STATS").is_some()
            {
                return true;
            }
            #[cfg(target_os = "android")]
            {
                unsafe extern "C" {
                    fn __system_property_get(
                        name: *const std::ffi::c_char,
                        value: *mut std::ffi::c_char,
                    ) -> std::ffi::c_int;
                }
                // PROP_VALUE_MAX is 92.
                let mut value = [0 as std::ffi::c_char; 92];
                let len = unsafe {
                    __system_property_get(c"debug.deltaui.frame_stats".as_ptr(), value.as_mut_ptr())
                };
                return len > 0 && value[0] == b'1' as std::ffi::c_char;
            }
            #[cfg(not(target_os = "android"))]
            false
        }
    }
}

/// Says which GPU and graphics API draw (when the statistics are on).
pub(crate) fn log_adapter(info: &wgpu::AdapterInfo) {
    if enabled() {
        eprintln!(
            "deltaui gpu: adapter {:?} ({:?}, {:?}) driver {:?} {:?}",
            info.name, info.backend, info.device_type, info.driver, info.driver_info
        );
    }
}

/// The phases of one redraw, in order.
#[derive(Clone, Copy)]
pub(crate) enum Phase {
    Scene,
    Acquire,
    Encode,
    Present,
    GpuWait,
}

/// Measures until dropped.
pub(crate) struct Timer(Option<(Phase, Instant)>);

pub(crate) fn time(phase: Phase) -> Timer {
    Timer(enabled().then(|| (phase, Instant::now())))
}

/// Call at the start of every redraw.
pub(crate) fn frame_start() {
    if !enabled() {
        return;
    }
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let state = s.get_or_insert_with(|| State {
            started: Instant::now(),
            last_frame: None,
            totals: Totals::default(),
        });
        let now = Instant::now();
        if let Some(last) = state.last_frame {
            let gap = now.duration_since(last);
            state.totals.gap_total += gap;
            state.totals.max_gap = state.totals.max_gap.max(gap);
        }
        state.last_frame = Some(now);
        state.totals.frames += 1;
    });
}

impl Drop for Timer {
    fn drop(&mut self) {
        let Some((phase, start)) = self.0.take() else {
            return;
        };
        let elapsed = start.elapsed();
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let Some(state) = s.as_mut() else { return };
            let t = &mut state.totals;
            match phase {
                Phase::Scene => t.scene += elapsed,
                Phase::Acquire => t.acquire += elapsed,
                Phase::Encode => t.encode += elapsed,
                Phase::Present => t.present += elapsed,
                Phase::GpuWait => {
                    t.gpu_wait += elapsed;
                    // The last phase of a frame: report once a second.
                    if state.started.elapsed() >= Duration::from_secs(1) {
                        let n = f64::from(t.frames.max(1));
                        let ms = |d: Duration| d.as_secs_f64() * 1000.0 / n;
                        eprintln!(
                            "deltaui gpu: {} frames/s | per frame: scene {:.1} ms, acquire {:.1}, encode {:.1}, present {:.1}, gpu wait {:.1} | frame gap avg {:.1} max {:.1}",
                            t.frames,
                            ms(t.scene),
                            ms(t.acquire),
                            ms(t.encode),
                            ms(t.present),
                            ms(t.gpu_wait),
                            t.gap_total.as_secs_f64() * 1000.0 / n,
                            t.max_gap.as_secs_f64() * 1000.0,
                        );
                        state.totals = Totals::default();
                        state.started = Instant::now();
                    }
                }
            }
        });
    }
}
