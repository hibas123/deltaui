//! Touch behavior of scroll areas: pull to refresh (kinetic scrolling is in `gesture`).

use std::rc::Rc;

use taffy::NodeId;

pub(crate) fn attach_pull_to_refresh(_scroll: NodeId, _on_refresh: Rc<dyn Fn()>, _refreshing: Box<dyn Fn() -> bool>) {}
