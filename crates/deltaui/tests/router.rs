//! The router: locations, history and links, on the in-memory history used off the web.

use deltaui::prelude::*;
use deltaui::router::{self, Location};
use deltaui::testing::Harness;

#[derive(Clone, PartialEq, Debug)]
enum Page {
    Overview,
    Users,
    User(u32),
    NotFound,
}

impl Route for Page {
    fn from_location(location: &Location) -> Self {
        match location.segments().as_slice() {
            [] => Page::Overview,
            ["users"] => Page::Users,
            ["users", id] => id.parse().map_or(Page::NotFound, Page::User),
            _ => Page::NotFound,
        }
    }

    fn to_url(&self) -> String {
        match self {
            Page::Overview | Page::NotFound => "/".into(),
            Page::Users => "/users".into(),
            Page::User(id) => format!("/users/{id}"),
        }
    }
}

#[test]
fn a_location_splits_path_and_query() {
    let l = Location::parse("/users/7?tab=keys&q=a%20b+c#top");
    assert_eq!(l.path(), "/users/7");
    assert_eq!(l.segments(), ["users", "7"]);
    assert_eq!(l.query("tab"), Some("keys"));
    assert_eq!(l.query("q"), Some("a b c"));
    assert_eq!(l.query("missing"), None);
}

#[test]
fn a_location_prints_what_it_parsed() {
    let l = Location::parse("/a b/c?x=1&y=2%263");
    assert_eq!(l.to_string(), "/a%20b/c?x=1&y=2%263");
    assert_eq!(Location::parse(&l.to_string()), l);
    assert_eq!(Location::parse("users").path(), "/users");
    assert_eq!(Location::parse("").path(), "/");
}

#[test]
fn patterns_capture_parameters() {
    let l = Location::parse("/users/7/keys/abc");
    let p = l.matches("/users/:id/keys/:key").unwrap();
    assert_eq!((p["id"].as_str(), p["key"].as_str()), ("7", "abc"));
    assert!(
        l.matches("/users/:id").is_none(),
        "extra segments don't match"
    );
    assert!(l.matches("/groups/:id/keys/:key").is_none());
    assert_eq!(l.matches("/users/*").unwrap()["*"], "7/keys/abc");
    assert!(Location::parse("/").matches("/").is_some());
}

#[test]
fn push_back_and_forward_walk_the_history() {
    let at = router::location();
    assert_eq!(at.get().path(), "/");
    router::push("/users");
    router::push("/users/7?tab=keys");
    assert_eq!(at.get().to_string(), "/users/7?tab=keys");
    assert!(router::can_go_back());
    router::back();
    assert_eq!(at.get().path(), "/users");
    router::back();
    assert_eq!(at.get().path(), "/");
    assert!(!router::can_go_back());
    router::back();
    assert_eq!(at.get().path(), "/", "back at the start stays");
    router::forward();
    assert_eq!(at.get().path(), "/users");
    // Pushing from the middle drops the forward entries.
    router::push("/other");
    router::forward();
    assert_eq!(at.get().path(), "/other");
}

#[test]
fn replace_does_not_add_an_entry() {
    let at = router::location();
    router::push("/users");
    router::replace("/login");
    assert_eq!(at.get().path(), "/login");
    router::back();
    assert_eq!(at.get().path(), "/");
}

#[test]
fn the_typed_router_follows_the_location() {
    let r = router::<Page>();
    assert_eq!(r.get(), Page::Overview);
    r.push(&Page::User(7));
    assert_eq!(r.get(), Page::User(7));
    assert!(r.is_active(&Page::User(7)));
    router::push("/nonsense");
    assert_eq!(r.get(), Page::NotFound);
    router::back();
    assert_eq!(r.get(), Page::User(7));
}

#[test]
fn a_link_navigates_inside_the_app() {
    let mut h = Harness::with_size(400, 300, || {
        let r = router::<Page>();
        column((
            r.link(Page::Users, "Users"),
            r.link(Page::User(3), "Ada"),
            text(move || format!("page: {:?}", r.get())),
        ))
    });
    assert!(h.find_text("page: Overview").is_some());
    h.click_text("Users");
    h.pump();
    assert!(h.find_text("page: Users").is_some());
    h.click_text("Ada");
    h.pump();
    assert!(h.find_text("page: User(3)").is_some());
    router::back();
    h.pump();
    assert!(h.find_text("page: Users").is_some());
}

#[test]
fn a_routed_sidebar_follows_and_drives_the_router() {
    let mut h = Harness::with_size(500, 300, || {
        let r = router::<Page>();
        row((
            sidebar_routed(r)
                .text_item(Page::Overview, "Home")
                .text_item(Page::Users, "People"),
            text(move || format!("page: {:?}", r.get())),
        ))
    });
    assert!(h.find_text("page: Overview").is_some());
    h.click_text("People");
    h.pump();
    assert!(h.find_text("page: Users").is_some());
    router::back();
    h.pump();
    assert!(h.find_text("page: Overview").is_some());
    router::push("/users");
    h.pump();
    assert!(h.find_text("page: Users").is_some());
    // Going back must not be undone by the sidebar.
    router::back();
    h.pump();
    assert!(h.find_text("page: Overview").is_some());
}

/// CON-03: a detail page's back arrow goes back when the app has an earlier entry, else to the
/// list (a page opened from a bookmark).
#[test]
fn back_or_falls_back_when_there_is_nothing_to_go_back_to() {
    let pages = router::<Page>();
    // Opened right on a user's page.
    router::replace("/users/7");
    assert!(!router::can_go_back());
    pages.back_or(&Page::Users);
    assert_eq!(pages.get(), Page::Users, "replaced: nothing behind it");
    assert!(!router::can_go_back(), "and still nothing behind it");
    // From the list into a user and back.
    pages.push(&Page::User(3));
    assert!(router::can_go_back());
    pages.back_or(&Page::Overview);
    assert_eq!(pages.get(), Page::Users, "went back, not to the fallback");
}

/// CON-03: a query parameter, as in BuddyBox's `/loans/new?item=id`, survives the round trip.
#[test]
fn query_parameters_round_trip() {
    let at = Location::parse("/loans/new").with_query("item", "a b&c");
    assert_eq!(at.to_string(), "/loans/new?item=a%20b%26c");
    assert_eq!(
        Location::parse(&at.to_string()).query("item"),
        Some("a b&c")
    );
}
