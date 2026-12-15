//! Opt-in per-frame timings for the WebGPU benchmarks.

use std::cell::RefCell;
use std::collections::VecDeque;

use wasm_bindgen::{JsValue, closure::Closure};

const COLUMNS: [&str; 9] = [
    "frame",
    "scene",
    "cache_check",
    "present",
    "quad_plan",
    "vello_replay",
    "vello_encode",
    "submit",
    "vello_passes",
];
const MAX_SAMPLES: usize = 512;
type Sample = [f64; COLUMNS.len()];

#[derive(Clone, Copy)]
pub(crate) enum Phase {
    Frame,
    Scene,
    CacheCheck,
    Present,
    QuadPlan,
    VelloReplay,
    VelloEncode,
    Submit,
    VelloPasses,
}

struct Profile {
    clock: web_sys::Performance,
    current: Option<Sample>,
    samples: VecDeque<Sample>,
    presented: bool,
}

thread_local! {
    static PROFILE: RefCell<Option<Profile>> = const { RefCell::new(None) };
}

pub(crate) fn install() {
    let Some(window) = web_sys::window() else {
        return;
    };
    if !window.location().search().is_ok_and(|search| {
        search
            .trim_start_matches('?')
            .split('&')
            .any(|pair| pair == "profile=on")
    }) {
        return;
    }
    let Some(clock) = window.performance() else {
        return;
    };
    let read = Closure::<dyn Fn(bool) -> JsValue>::new(|discard| {
        PROFILE.with_borrow_mut(|state| {
            let profile = state.as_mut().unwrap();
            if discard {
                profile.samples.clear();
                return JsValue::UNDEFINED;
            }
            let rows: js_sys::Array = profile
                .samples
                .drain(..)
                .map(|row| {
                    row.into_iter()
                        .map(JsValue::from_f64)
                        .collect::<js_sys::Array>()
                })
                .collect();
            let columns: js_sys::Array = COLUMNS.into_iter().map(JsValue::from_str).collect();
            js_sys::Array::of2(&columns, &rows).into()
        })
    });
    if js_sys::Reflect::set(&window, &"__deltauiFrameProfile".into(), read.as_ref()) == Ok(true) {
        PROFILE.with_borrow_mut(|state| {
            *state = Some(Profile {
                clock,
                current: None,
                samples: VecDeque::with_capacity(MAX_SAMPLES),
                presented: false,
            });
        });
        read.forget();
    }
}

pub(crate) struct Span {
    start: f64,
    phase: Phase,
}

impl Span {
    pub(crate) fn frame() -> Option<Self> {
        PROFILE.with_borrow_mut(|state| {
            let profile = state.as_mut()?;
            profile.current = Some([0.0; COLUMNS.len()]);
            profile.presented = false;
            Some(Self {
                start: profile.clock.now(),
                phase: Phase::Frame,
            })
        })
    }

    pub(crate) fn start(phase: Phase) -> Option<Self> {
        PROFILE.with_borrow(|state| {
            let profile = state.as_ref()?;
            profile.current.as_ref()?;
            Some(Self {
                start: profile.clock.now(),
                phase,
            })
        })
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        PROFILE.with_borrow_mut(|state| {
            let profile = state.as_mut().unwrap();
            let Some(sample) = &mut profile.current else {
                return;
            };
            sample[self.phase as usize] += profile.clock.now() - self.start;
            if matches!(self.phase, Phase::Frame) {
                let sample = profile.current.take().unwrap();
                if profile.presented {
                    if profile.samples.len() == MAX_SAMPLES {
                        profile.samples.pop_front();
                    }
                    profile.samples.push_back(sample);
                }
            }
        });
    }
}

pub(crate) fn presented() {
    PROFILE.with_borrow_mut(|state| {
        if let Some(profile) = state {
            profile.presented = true;
        }
    });
}

pub(crate) fn vello_pass() {
    PROFILE.with_borrow_mut(|state| {
        if let Some(sample) = state.as_mut().and_then(|profile| profile.current.as_mut()) {
            sample[Phase::VelloPasses as usize] += 1.0;
        }
    });
}
