//! The devtools see a store's fields by name, with their values when they are `Debug`.
#![cfg(feature = "devtools")]

use deltaui::prelude::*;
use deltaui::reactive::inspect;

#[derive(Store, Clone)]
struct Profile {
    name: String,
    age: u32,
    /// Not `Debug`: named, but without a value.
    avatar: NoDebug,
}

#[derive(Clone)]
struct NoDebug;

#[test]
fn store_fields_are_named_with_their_values() {
    let ((), owner) = deltaui::reactive::create_root(|| {
        let profile = store(Profile {
            name: "Ada".into(),
            age: 36,
            avatar: NoDebug,
        });
        profile.age.set(37);
        let graph = inspect::snapshot();
        let field = |name: &str| {
            graph
                .iter()
                .find(|n| n.name.as_deref() == Some(name))
                .unwrap_or_else(|| panic!("{name} missing"))
        };
        assert_eq!(field("Profile.name").value.as_deref(), Some("\"Ada\""));
        assert_eq!(field("Profile.age").value.as_deref(), Some("37"));
        assert_eq!(field("Profile.avatar").value, None);
    });
    owner.dispose();
}
