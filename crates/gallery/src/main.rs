fn main() {
    nativegui::App::new("nativegui gallery")
        .size(980.0, 680.0)
        .run(gallery::app)
        .unwrap();
}
