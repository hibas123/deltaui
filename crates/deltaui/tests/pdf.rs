//! `pdf_view` and `pdf_page`: the pages of a PDF file.
#![cfg(all(feature = "testing", feature = "pdf"))]

use deltaui::prelude::*;
use deltaui::testing::Harness;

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
