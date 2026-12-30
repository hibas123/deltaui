//! `pdf_view` and `pdf_page`: the pages of a PDF file.
#![cfg(all(feature = "testing", feature = "pdf"))]

use deltaui::prelude::*;
use deltaui::testing::Harness;
use ui_events::keyboard::Modifiers;

/// A PDF of `pages` pages of 300 x 400 pt, each with a red square of 100 pt in its lower left.
fn file(pages: usize) -> Vec<u8> {
    let content = "1 0 0 rg 0 0 100 100 re f";
    let mut objects = vec![String::from("<< /Type /Catalog /Pages 2 0 R >>")];
    let kids: String = (0..pages).map(|i| format!("{} 0 R ", 4 + i)).collect();
    objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {pages} >>"));
    objects.push(format!(
        "<< /Length {} >>\nstream\n{content}\nendstream",
        content.len()
    ));
    for _ in 0..pages {
        objects.push(String::from(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Contents 3 0 R >>",
        ));
    }
    let mut out = String::from("%PDF-1.7\n");
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out += &format!("{} 0 obj\n{object}\nendobj\n", i + 1);
    }
    let xref = out.len();
    out += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        out += &format!("{offset:010} 00000 n \n");
    }
    out += &format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    );
    out.into_bytes()
}

fn red(p: &image::Rgba<u8>) -> bool {
    p[0] > 200 && p[1] < 60 && p[2] < 60
}

#[test]
fn a_document_knows_its_pages() {
    let pdf = PdfDocument::open(file(3)).unwrap();
    assert_eq!(pdf.page_count(), 3);
    assert_eq!(pdf.page_size(2), Some((300.0, 400.0)));
    assert_eq!(pdf.page_size(3), None);
    assert_eq!(pdf.render_page(0, 150).unwrap().size(), (150, 200));
    assert!(pdf.render_page(3, 150).is_none());
    // However much is asked for, the image stays of a usable size.
    let (w, h) = pdf.render_page(0, 100_000).unwrap().size();
    assert!(w <= 4000 && h <= 4000 && u64::from(w) * u64::from(h) <= 4 * 1024 * 1024);
}

#[test]
fn what_is_no_pdf_is_refused() {
    for data in [&b""[..], b"hello", b"%PDF-1.7\n"] {
        assert_eq!(PdfDocument::open(data).err(), Some(PdfError::Invalid));
    }
}

#[test]
fn a_page_is_drawn_as_large_as_on_paper_and_shrinks_with_the_room() {
    let pdf = PdfDocument::open(file(1)).unwrap();
    let mut h = Harness::with_size(800, 700, move || column((pdf_page(&pdf, 0).alt("plan"),)));
    // 300 x 400 pt are 400 x 533 logical px; the square is at the lower left.
    let shot = h.render();
    assert!(red(shot.get_pixel(50, 500)));
    assert!(!red(shot.get_pixel(200, 500)));
    assert!(!red(shot.get_pixel(50, 350)));
    h.resize(200, 700);
    let shot = h.render();
    assert!(red(shot.get_pixel(20, 240)), "half as large");
    assert!(!red(shot.get_pixel(20, 500)));
}

#[test]
fn a_view_fills_the_width_scrolls_and_zooms() {
    let pdf = PdfDocument::open(file(50)).unwrap();
    let zoom = signal(1.0);
    let mut h = Harness::with_size(600, 600, move || {
        pdf_view(&pdf)
            .zoom(zoom)
            .style(|s| s.fill_width().fill_height())
    });
    for _ in 0..5 {
        h.pump();
    }
    // Pages are 600 x 800 here, 5 px apart from the edge: the square is 200 px.
    let shot = h.render();
    assert!(!red(shot.get_pixel(100, 500)), "above the square");
    h.scroll_area_to(h.scrollers()[1], 0.0, 300.0);
    for _ in 0..30 {
        h.pump();
    }
    let shot = h.render();
    assert!(red(shot.get_pixel(100, 400)), "scrolled to the square");
    assert!(!red(shot.get_pixel(300, 400)));
    zoom.set(2.0);
    for _ in 0..30 {
        h.pump();
    }
    let sideways = h.scrollers()[0];
    assert_eq!(h.scroll_max(sideways).0, 600.0);
    h.scroll_area_to(h.scrollers()[1], 0.0, 1000.0);
    for _ in 0..30 {
        h.pump();
    }
    let shot = h.render();
    assert!(red(shot.get_pixel(300, 500)), "the square is 400 px wide");
}

#[test]
fn a_finger_moves_a_zoomed_page_sideways_and_up() {
    let pdf = PdfDocument::open(file(5)).unwrap();
    let mut h = Harness::with_size(600, 600, move || {
        pdf_view(&pdf)
            .zoom(2.0)
            .style(|s| s.fill_width().fill_height())
    });
    for _ in 0..10 {
        h.pump();
    }
    let (sideways, down) = (h.scrollers()[0], h.scrollers()[1]);
    h.touch_down(1, (500.0, 300.0));
    for x in [480.0, 420.0, 300.0] {
        h.touch_move(1, (x, 300.0));
    }
    h.touch_up(1, (300.0, 300.0));
    assert!(h.scroll_offset(sideways).0 >= 180.0);
    assert_eq!(h.scroll_offset(down).1, 0.0);
    h.touch_down(2, (300.0, 500.0));
    for y in [480.0, 420.0, 300.0] {
        h.touch_move(2, (300.0, y));
    }
    h.touch_up(2, (300.0, 300.0));
    assert!(h.scroll_offset(down).1 >= 180.0);
}

/// A PDF of pages of 300 x 400 pt with the given content, in Helvetica as `F1`.
fn written(contents: &[&str]) -> Vec<u8> {
    let pages = contents.len();
    let mut objects = vec![String::from("<< /Type /Catalog /Pages 2 0 R >>")];
    let kids: String = (0..pages).map(|i| format!("{} 0 R ", 4 + 2 * i)).collect();
    objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {pages} >>"));
    objects.push(String::from(
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
    ));
    for (i, content) in contents.iter().enumerate() {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Contents {} 0 R \
             /Resources << /Font << /F1 3 0 R >> >> >>",
            5 + 2 * i
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ));
    }
    let mut out = String::from("%PDF-1.7\n");
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out += &format!("{} 0 obj\n{object}\nendobj\n", i + 1);
    }
    let xref = out.len();
    out += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        out += &format!("{offset:010} 00000 n \n");
    }
    out += &format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    );
    out.into_bytes()
}

/// Two lines at the top of a page, the baselines 40 and 80 pt down.
const TWO_LINES: &str = "BT /F1 20 Tf 20 360 Td (Hello World) Tj 0 -40 Td (second line) Tj ET";

fn read_clipboard(h: &mut Harness) -> String {
    let result = std::rc::Rc::new(std::cell::RefCell::new(None));
    let read = result.clone();
    spawn_local(async move {
        *read.borrow_mut() = deltaui::clipboard::read_text().await;
    });
    h.pump();
    result.take().unwrap_or_default()
}

/// A view 600 px wide, in which a point of a page is 2 px.
fn view(data: Vec<u8>, search: PdfSearch) -> Harness {
    let pdf = PdfDocument::open(data).unwrap();
    let mut h = Harness::with_size(600, 600, move || {
        pdf_view(&pdf)
            .search(search)
            .style(|s| s.fill_width().fill_height())
    });
    for _ in 0..10 {
        h.pump();
    }
    h
}

#[test]
fn the_text_of_a_page_has_its_lines_and_spaces() {
    // Words set apart by moving, not by a space, and a piece of one set on its own.
    let apart = "BT /F1 20 Tf 20 300 Td [(Hel) 0 (lo) -600 (there)] TJ ET";
    let pdf = PdfDocument::open(written(&[TWO_LINES, apart, ""])).unwrap();
    assert_eq!(pdf.page_text(0), "Hello World\nsecond line");
    assert_eq!(pdf.page_text(1), "Hello there");
    assert_eq!(pdf.page_text(2), "");
    assert_eq!(pdf.page_text(3), "");
    // Text that is not painted, as over a scan, counts too; text off the page does not.
    let hidden = "BT /F1 20 Tf 3 Tr 20 300 Td (unseen) Tj 400 0 Td (outside) Tj ET";
    let pdf = PdfDocument::open(written(&[hidden])).unwrap();
    assert_eq!(pdf.page_text(0), "unseen");
}

#[test]
fn text_is_selected_with_the_mouse_and_copied() {
    let mut h = view(written(&[TWO_LINES, TWO_LINES]), PdfSearch::new());
    let copy = |h: &mut Harness| {
        h.press_char("c", Modifiers::CONTROL);
        read_clipboard(h)
    };
    // From the start of the first line to the end of the second.
    h.drag((42.0, 70.0), (590.0, 150.0), 5);
    let marked = *h.render().get_pixel(100, 86);
    assert!(marked[2] > marked[0], "marked: {marked:?}");
    assert_eq!(copy(&mut h), "Hello World\nsecond line");
    // A double click takes a word, a triple click the line.
    h.double_click_at((60.0, 70.0));
    assert_eq!(copy(&mut h), "Hello");
    h.click_at((60.0, 70.0));
    assert_eq!(copy(&mut h), "Hello World");
    // Ctrl+A takes all pages.
    h.press_char("a", Modifiers::CONTROL);
    assert_eq!(
        copy(&mut h),
        "Hello World\nsecond line\nHello World\nsecond line"
    );
}

#[test]
fn a_long_press_selects_a_word() {
    let mut h = view(written(&[TWO_LINES]), PdfSearch::new());
    h.touch_down(1, (60.0, 70.0));
    std::thread::sleep(std::time::Duration::from_millis(600));
    h.pump_settled();
    h.touch_up(1, (60.0, 70.0));
    h.pump_settled();
    let copy = h.find_text("Copy").expect("a toolbar");
    h.click(copy);
    assert_eq!(read_clipboard(&mut h), "Hello");
}

#[test]
fn a_search_marks_and_shows_its_matches() {
    let mut pages = vec![TWO_LINES; 30];
    pages[20] = "BT /F1 20 Tf 20 40 Td (the Needle) Tj ET";
    pages[25] = "BT /F1 20 Tf 20 200 Td (needle again) Tj ET";
    let search = PdfSearch::new();
    let mut h = view(written(&pages), search);
    search.query().set("NEEDLE".into());
    h.pump_until(std::time::Duration::from_secs(5), |_| !search.searching());
    for _ in 0..30 {
        h.pump();
    }
    assert_eq!((search.current(), search.count()), (Some(1), 2));
    let scroller = h.scrollers()[1];
    let first = h.scroll_offset(scroller).1;
    assert!(first > 20.0 * 800.0, "at the page: {first}");
    let orange = |h: &mut Harness| {
        h.render()
            .pixels()
            .filter(|p| p[0] > 230 && (150..210).contains(&p[1]) && p[2] < 170)
            .count()
    };
    assert!(orange(&mut h) > 100, "the match is marked");
    search.next();
    for _ in 0..30 {
        h.pump();
    }
    assert_eq!(search.current(), Some(2));
    assert!(h.scroll_offset(scroller).1 > first + 1000.0);
    assert!(orange(&mut h) > 100);
    search.next();
    assert_eq!(search.current(), Some(1));
    // Over a line break, and nothing found.
    search.query().set("world second".into());
    h.pump_until(std::time::Duration::from_secs(5), |_| !search.searching());
    assert_eq!(search.count(), 28);
    search.query().set("nowhere".into());
    h.pump_until(std::time::Duration::from_secs(5), |_| !search.searching());
    assert_eq!((search.current(), search.count()), (None, 0));
}
