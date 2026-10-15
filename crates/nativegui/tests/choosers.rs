//! Images, dropdowns, comboboxes, search fields.

use std::time::Duration;

use nativegui::prelude::*;
use nativegui::testing::Harness;
use nativegui::{ImageSource, raw::InteractWidget};

fn snapshot(h: &mut Harness, name: &str) {
    let dir = std::env::var("SNAPSHOT_DIR")
        .unwrap_or_else(|_| format!("{}/snapshots", env!("CARGO_TARGET_TMPDIR")));
    std::fs::create_dir_all(&dir).unwrap();
    h.render().save(format!("{dir}/{name}.png")).unwrap();
}

fn focused_text(h: &Harness) -> String {
    h.focused()
        .map(|id| h.texts(id).join(" "))
        .unwrap_or_default()
}

/// A 4×2 PNG: left half red, right half blue.
fn png() -> Vec<u8> {
    let mut img = image::RgbaImage::new(4, 2);
    for (x, _, p) in img.enumerate_pixels_mut() {
        *p = if x < 2 {
            image::Rgba([255, 0, 0, 255])
        } else {
            image::Rgba([0, 0, 255, 255])
        };
    }
    let mut bytes = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut bytes),
        image::ImageFormat::Png,
    )
    .unwrap();
    bytes
}

#[test]
fn images_decode_and_load_async() {
    let source = ImageSource::decode(&png()).unwrap();
    assert_eq!(source.size(), (4, 2));
    assert!(ImageSource::decode(b"not an image").is_err());

    let path = std::env::temp_dir().join(format!("nativegui-test-{}.png", std::process::id()));
    std::fs::write(&path, png()).unwrap();
    let load_path = path.clone();
    let mut h = Harness::with_size(200, 120, move || {
        image_async(move || ImageSource::load(load_path))
            .placeholder(|| text("loading"))
            .fit(Fit::Stretch)
            .style(|s| s.size(80.0, 40.0))
    });
    h.pump_until(Duration::from_secs(3), |h| h.find_text("loading").is_none());
    let img = h.render();
    // Somewhere on the left the image is red, on the right blue.
    let reds = img
        .pixels()
        .filter(|p| p[0] > 200 && p[1] < 50 && p[2] < 50)
        .count();
    let blues = img
        .pixels()
        .filter(|p| p[2] > 200 && p[0] < 50 && p[1] < 50)
        .count();
    assert!(
        reds > 1000 && blues > 1000,
        "image drawn: {reds} red, {blues} blue"
    );
    std::fs::remove_file(path).ok();

    // Errors show the error view.
    let mut h = Harness::with_size(200, 120, || {
        image_async(|| ImageSource::load("/does/not/exist.png")).on_error(|_| text("broken"))
    });
    h.pump_until(Duration::from_secs(3), |h| h.find_text("broken").is_some());
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Country {
    Austria,
    Belgium,
    Germany,
    Greece,
}

#[test]
fn dropdown_opens_selects_and_handles_keys() {
    let mut state = None;
    let mut h = Harness::with_size(400, 360, || {
        let country = signal(Country::Austria);
        state = Some(country);
        column((
            dropdown(
                country,
                [
                    DropdownOption::new(Country::Austria, "Austria"),
                    DropdownOption::new(Country::Belgium, "Belgium").disabled(),
                    DropdownOption::new(Country::Germany, "Germany").icon(Icon::Check),
                    DropdownOption::new(Country::Greece, "Greece"),
                ],
            ),
            text("below"),
        ))
        .style(|s| s.padding(16.0).gap(8.0))
    });
    let country = state.unwrap();
    let button = h.find_text("Austria").unwrap();
    h.click(button);
    assert!(h.find_text("Greece").is_some(), "the list opened");
    assert!(
        focused_text(&h).starts_with("Austria"),
        "focus on the current option"
    );
    snapshot(&mut h, "dropdown_open");
    // Down skips the disabled Belgium; Enter chooses.
    h.press_key(NamedKey::ArrowDown);
    assert!(focused_text(&h).starts_with("Germany"));
    h.press_key(NamedKey::Enter);
    assert_eq!(country.get_untracked(), Country::Germany);
    assert!(h.find_text("Greece").is_none(), "closed");

    // Closed: arrows change the value directly, typing jumps.
    let button = h.find_all::<InteractWidget>()[0];
    h.focus(button);
    h.press_key(NamedKey::ArrowDown);
    assert_eq!(country.get_untracked(), Country::Greece);
    h.press_char("a", Modifiers::empty());
    assert_eq!(country.get_untracked(), Country::Austria);
    // Clicking an option.
    h.click(button);
    h.click_text("Greece");
    assert_eq!(country.get_untracked(), Country::Greece);
    // Escape closes without changing.
    h.click(button);
    h.press_key(NamedKey::ArrowUp);
    h.press_key(NamedKey::Escape);
    assert_eq!(country.get_untracked(), Country::Greece);
    assert!(h.find_text("Austria").is_none());
}

#[test]
fn select_is_a_dropdown_over_indices() {
    let mut state = None;
    let mut h = Harness::with_size(300, 300, || {
        let index = signal(1usize);
        state = Some(index);
        select(index, ["Red", "Green", "Blue"])
    });
    h.click_text("Green");
    h.click_text("Blue");
    assert_eq!(state.unwrap().get_untracked(), 2);
}

const CITIES: [&str; 6] = ["Berlin", "Bern", "Bergen", "Bonn", "Munich", "Madrid"];

#[test]
fn combobox_suggests_and_takes_suggestions() {
    let mut state = None;
    let mut h = Harness::with_size(400, 360, || {
        let city = signal(String::new());
        let chosen = signal(String::new());
        state = Some((city, chosen));
        column((
            combobox(city, |typed| {
                if typed.is_empty() {
                    return Vec::new();
                }
                CITIES
                    .iter()
                    .filter(|c| c.to_lowercase().starts_with(&typed.to_lowercase()))
                    .map(|c| c.to_string())
                    .collect()
            })
            .placeholder("City")
            .on_select(move |c| chosen.set(c)),
            text("below"),
        ))
        .style(|s| s.padding(16.0).gap(8.0).width(300.0))
    });
    let (city, chosen) = state.unwrap();
    let input = h.find_all::<masonry::widgets::TextInput>()[0];
    h.focus(input);
    h.type_text("Ber");
    assert!(h.find_text("Bergen").is_some(), "suggestions shown");
    assert!(h.find_text("Bonn").is_none(), "filtered");
    snapshot(&mut h, "combobox");
    // Arrows move through the suggestions while the field keeps the focus.
    h.press_key(NamedKey::ArrowDown);
    h.press_key(NamedKey::ArrowDown);
    h.press_key(NamedKey::Enter);
    assert_eq!(city.get_untracked(), "Bern");
    assert_eq!(chosen.get_untracked(), "Bern");
    assert!(h.find_text("Bergen").is_none(), "closed after taking one");
    // Typing reopens; Escape closes; a click takes one.
    h.press_key(NamedKey::Backspace);
    assert!(h.find_text("Bergen").is_some());
    h.press_key(NamedKey::Escape);
    assert!(h.find_text("Bergen").is_none());
    h.type_text("g");
    h.click_text("Bergen");
    assert_eq!(city.get_untracked(), "Bergen");
}

#[test]
fn search_field_clears_and_debounces() {
    let mut state = None;
    let mut h = Harness::with_size(400, 160, || {
        let query = signal(String::new());
        let searches = signal(Vec::<String>::new());
        state = Some((query, searches));
        column((search_field(query)
            .on_search(move |q| searches.update(|s| s.push(q)))
            .debounce(Duration::from_millis(50))
            .style(|s| s.width(300.0)),))
        .style(|s| s.padding(16.0))
    });
    let (query, searches) = state.unwrap();
    let input = h.find_all::<masonry::widgets::TextInput>()[0];
    h.focus(input);
    h.type_text("rust");
    assert!(searches.get_untracked().is_empty(), "not while typing");
    h.pump_until(Duration::from_secs(2), |_| {
        !searches.get_untracked().is_empty()
    });
    assert_eq!(searches.get_untracked(), ["rust"], "once after the pause");
    snapshot(&mut h, "search_field");
    // The clear button empties it.
    let clear = h.find_all::<nativegui::raw::IconWidget>()[1];
    h.click(clear);
    assert_eq!(query.get_untracked(), "");
    // Escape clears too and reports right away; Enter reports right away.
    h.focus(input);
    h.type_text("gui");
    h.press_key(NamedKey::Enter);
    assert_eq!(
        searches.get_untracked().last().map(String::as_str),
        Some("gui")
    );
    h.press_key(NamedKey::Escape);
    assert_eq!(query.get_untracked(), "");
    assert_eq!(
        searches.get_untracked().last().map(String::as_str),
        Some("")
    );
}

#[test]
fn form_fields_validate_after_leaving_or_submitting() {
    let mut state = None;
    let mut h = Harness::with_size(420, 360, || {
        let name = signal(String::new());
        let email = signal(String::new());
        let sent = signal(false);
        let form = Form::new();
        state = Some((name, email, sent, form));
        column((
            field("Name", text_input(name))
                .required()
                .validate(&form, move || validate::required(&name.get())),
            field("Email", text_input(email))
                .help("We'll never share it.")
                .validate(&form, move || validate::email(&email.get())),
            button("Sign up").on_click(move || {
                if form.submit() {
                    sent.set(true);
                }
            }),
        ))
        .style(|s| s.padding(16.0).gap(12.0).width(360.0))
    });
    let (name, email, sent, form) = state.unwrap();
    assert!(
        h.find_text("Required").is_none(),
        "no errors before interacting"
    );
    assert!(h.find_text("We'll never share it.").is_some(), "help text");
    assert!(!form.is_valid());

    // Leaving the name field empty shows its error.
    let inputs = h.find_all::<masonry::widgets::TextInput>();
    h.focus(inputs[0]);
    h.focus(inputs[1]);
    assert!(h.find_text("Required").is_some());
    assert!(
        h.find_text("Enter a valid email address").is_none(),
        "email not left yet"
    );

    // Submitting shows all errors and focuses the first invalid field.
    h.click_text("Sign up");
    assert!(!sent.get_untracked());
    assert!(h.find_text("Enter a valid email address").is_some());
    assert!(
        h.find_text("We'll never share it.").is_none(),
        "the error replaces the help"
    );
    snapshot(&mut h, "form_errors");
    h.type_text("Ada");
    assert_eq!(name.get_untracked(), "Ada", "focus went to the name field");
    assert!(
        h.find_text("Required").is_none(),
        "error disappears when fixed"
    );

    email.set("ada@example.com".into());
    h.pump();
    assert!(form.is_valid());
    h.click_text("Sign up");
    assert!(sent.get_untracked());
}

#[test]
fn dropdown_options_can_change_while_open() {
    let mut state = None;
    let mut h = Harness::with_size(400, 360, || {
        let id = signal(2u32);
        let names = signal(vec![(1u32, "One".to_string()), (2, "Two".to_string())]);
        state = Some((id, names));
        column((
            dropdown_dynamic(id, move || {
                names
                    .get()
                    .into_iter()
                    .map(|(i, n)| DropdownOption::new(i, n))
                    .collect()
            })
            .placeholder("Nothing"),
            text("below"),
        ))
        .style(|s| s.padding(16.0))
    });
    let (id, names) = state.unwrap();
    // A closed dropdown follows its options: the label of the chosen value changes.
    names.set(vec![(1, "Uno".into()), (2, "Dos".into())]);
    h.pump();
    assert!(h.find_text("Dos").is_some());
    // The open list follows too.
    h.click_text("Dos");
    assert!(h.find_text("Uno").is_some());
    names.set(vec![
        (1, "Uno".into()),
        (2, "Dos".into()),
        (3, "Tres".into()),
    ]);
    h.pump();
    assert!(
        h.find_text("Tres").is_some(),
        "a new option appears in the open list"
    );
    h.click_text("Tres");
    assert_eq!(id.get_untracked(), 3);
    // A value that no longer has an option shows the placeholder.
    names.set(vec![(1, "Uno".into())]);
    h.pump();
    assert!(h.find_text("Nothing").is_some());
}
