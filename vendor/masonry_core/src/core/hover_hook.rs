// SPDX-License-Identifier: Apache-2.0

//! PATCH (deltaui): a hook that reports when a widget starts or stops containing the pointer.

use std::cell::Cell;

use crate::core::WidgetId;

thread_local! {
    static HOOK: Cell<Option<fn(WidgetId, bool)>> = const { Cell::new(None) };
}

/// Sets the function called (on this thread, during the update pass) when a widget gets or
/// loses the "pointer is over it or one of its descendants" status.
pub fn set_hover_within_hook(hook: Option<fn(WidgetId, bool)>) {
    HOOK.with(|h| h.set(hook));
}

pub(crate) fn notify_hover_within_hook(id: WidgetId, hovered: bool) {
    if let Some(hook) = HOOK.with(Cell::get) {
        hook(id, hovered);
    }
}
