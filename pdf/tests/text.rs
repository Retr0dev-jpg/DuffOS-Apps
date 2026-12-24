//! The text of pages, and what leads from one place of a document to another.

mod common;

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use common::Paper;
use pdf::hayro_syntax::Pdf;
use pdf::{Cache, Heading, Link, PageError, Places, Target, Text, Way, needle, text};

const FONT: &str = "/Resources << /Font << /F 4 0 R >> >>";
const HELVETICA: &str = "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>";

fn read(file: Vec<u8>, page: usize) -> Text {
    let pdf = Pdf::new(file).expect("a document");
    text(&pdf.pages()[page], &Cache::new(), &|| false).expect("its text")
}

fn page_with(content: &str) -> Text {
    let mut paper = Paper::new(300.0, 200.0, FONT);
    paper.object(HELVETICA);
    read(paper.finish(content), 0)
}

fn all(text: &Text) -> String {
    text.copy(0..usize::MAX)
}

/// What is found of some words, as it stands there.
fn found(text: &Text, words: &str) -> Vec<String> {
    text.find(&needle(words), usize::MAX).into_iter().map(|range| text.copy(range)).collect()
}

fn sample(name: &str) -> Vec<u8> {
    fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples").join(name)).expect("a sample")
}

#[test]
fn words_and_lines_follow_from_the_places_of_the_letters() {
    // The blank that is written, one that is only a gap, and a gap that is none.
    let text = page_with(
        "BT /F 10 Tf 20 150 Td (Hello world) Tj 0 -12 Td [(Two) -400 (words, o) 20 (ne w) -30 (ord)] TJ ET \
         BT /F 10 Tf 200 150 Td (beside) Tj ET",
    );
    assert_eq!(all(&text), "Hello world\nTwo words, one word\nbeside");
}

#[test]
fn a_letter_has_its_place_on_the_page() {
    // Two of ten points each: the H is 7.22 wide.
    let text = page_with("BT /F 10 Tf 20 150 Td (Ho) Tj ET");
    let spot = text.spots(0..1)[0];
    assert!((spot.left - 20.0).abs() < 0.01 && (spot.right - 27.22).abs() < 0.01, "{spot:?}");
    assert!(spot.top < 50.0 && spot.bottom > 50.0 && spot.bottom - spot.top > 9.0, "{spot:?}");
    assert!(text.is_at(23.0, 47.0) && !text.is_at(60.0, 47.0));
    // Of a turned page the upper left corner is another one.
    let mut paper = Paper::new(300.0, 200.0, &format!("/Rotate 90 {FONT}"));
    paper.object(HELVETICA);
    let text = read(paper.finish("BT /F 10 Tf 20 150 Td (Ho) Tj ET"), 0);
    let spot = text.spots(0..1)[0];
    assert!(spot.left < 150.0 && spot.right > 150.0 && (spot.top - 20.0).abs() < 0.01, "{spot:?}");
}

#[test]
fn letters_that_are_drawn_twice_are_read_once() {
    // Bold by drawing them again a little aside, and with a line around them.
    let text = page_with(
        "BT /F 10 Tf 20 150 Td (Bold) Tj ET BT /F 10 Tf 20.3 150 Td (Bold) Tj ET \
         BT /F 10 Tf 2 Tr 20 130 Td (Around) Tj ET BT /F 10 Tf 0 Tr 80 130 Td (la) Tj (la) Tj ET",
    );
    assert_eq!(all(&text), "Bold\nAround lala");
}

#[test]
fn text_that_is_not_seen_is_there_and_what_is_beside_the_page_is_not() {
    // A scan has its text behind the picture; and what is cut off is not meant to be read.
    let text = page_with("BT /F 10 Tf 3 Tr 20 150 Td (scanned) Tj ET BT /F 10 Tf 0 Tr 400 150 Td (outside) Tj ET");
    assert_eq!(all(&text), "scanned");
}

#[test]
fn words_are_found_over_the_end_of_a_line() {
    let text = page_with(
        "BT /F 10 Tf 20 150 Td (One Word and a divi-) Tj 0 -12 Td (ded word, one) Tj 0 -12 Td (more) Tj ET",
    );
    let find = |words: &str| found(&text, words);
    assert_eq!(find("word"), ["Word", "word"]);
    assert_eq!(find("DIVIDED"), ["divi-\nded"]);
    assert_eq!(find("divi-"), ["divi-"]);
    assert_eq!(find("  one   more "), ["one\nmore"]);
    assert_eq!(find("two"), Vec::<String>::new());
    assert_eq!(find(" "), Vec::<String>::new());
    // Each line of it has a place of its own.
    let range = text.find(&needle("divided"), 1).remove(0);
    let spots = text.spots(range);
    assert_eq!(spots.len(), 2);
    assert!(spots[1].top > spots[0].top && spots[1].left < spots[0].left, "{spots:?}");
}

#[test]
fn a_hyphen_of_a_word_can_be_the_end_of_a_line() {
    let text = page_with("BT /F 10 Tf 20 150 Td (a well-) Tj 0 -12 Td (known one, and well-known) Tj ET");
    assert_eq!(found(&text, "well-known"), ["well-\nknown", "well-known"]);
    assert_eq!(found(&text, "well- known"), ["well-\nknown"]);
}

#[test]
fn a_sign_for_two_letters_is_two_letters() {
    let mut paper = Paper::new(300.0, 200.0, FONT);
    paper.object("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding << /Differences [1 /fi /fl] >> >>");
    let text = read(paper.finish("BT /F 10 Tf 20 150 Td (\\001le \\002ow) Tj ET"), 0);
    assert_eq!(all(&text), "file flow");
    assert_eq!(found(&text, "FILE"), ["file"]);
    assert_eq!(found(&text, "\u{FB02}ow"), ["flow"]);
    // They share the place of the sign: one half each.
    let (first, second) = (text.spots(0..1)[0], text.spots(1..2)[0]);
    assert!(first.left < first.right && first.right == second.left && second.left < second.right, "{first:?} {second:?}");
}

#[test]
fn a_page_with_too_many_letters_has_some_of_them() {
    // All in one piece, which nobody can stop in the middle.
    let text = page_with(&format!("BT /F 10 Tf 0 Tz 20 150 Td ({}) Tj ET", "a".repeat(400_000)));
    assert_eq!(text.count(), 1 << 18);
    assert_eq!(text.find(&needle("a"), 100).len(), 100);
}

#[test]
fn a_point_leads_to_letters_words_and_lines() {
    let text = page_with("BT /F 10 Tf 20 150 Td (Two words) Tj 0 -12 Td (and more) Tj ET");
    assert_eq!(text.nearest(0.0, 0.0), 0);
    assert_eq!(text.nearest(290.0, 47.0), 9);
    assert_eq!(text.nearest(290.0, 190.0), text.count());
    let at = text.nearest(text.spots(4..5)[0].left + 1.0, 47.0);
    assert_eq!(at, 4);
    assert_eq!(text.copy(text.word(at)), "words");
    assert_eq!(text.copy(text.word(at + 2)), "words");
    assert_eq!(text.copy(text.word(9)), "words");
    assert_eq!(text.copy(text.line(at)), "Two words");
    assert_eq!(text.copy(text.line(12)), "and more");
    let nothing = page_with("");
    assert!(nothing.is_empty());
    assert_eq!((nothing.nearest(5.0, 5.0), nothing.word(3), nothing.line(3)), (0, 0..0, 0..0));
}

#[test]
fn real_documents_say_what_is_in_them() {
    for (name, words) in [
        ("chrome-article.pdf", "article"),
        ("office-letter.pdf", "the"),
        ("fonts-inside.pdf", "fo"),
        ("drawn-letters.pdf", "a"),
        ("downwards.pdf", ""),
        ("reportlab-fonts.pdf", "Helvetica"),
    ] {
        let text = read(sample(name), 0);
        println!("--- {name}: {} characters\n{}", text.count(), all(&text));
        if !words.is_empty() {
            assert!(!found(&text, words).is_empty(), "{name} has no {words:?}: {}", all(&text));
        }
    }
}

#[test]
fn reading_can_be_stopped_and_has_an_end() {
    // Text ten times in ten times something else, and so on.
    let mut paper = Paper::new(300.0, 200.0, "/Resources << /Font << /F 4 0 R >> /XObject << /X 14 0 R >> >>");
    paper.object(HELVETICA);
    let resources = |below: usize| format!("/Resources << /Font << /F 4 0 R >> /XObject << /X {below} 0 R >> >>");
    let form = "/Type /XObject /Subtype /Form /BBox [0 0 300 200]";
    paper.stream(&format!("{form} {}", resources(5)), "BT /F 10 Tf 20 150 Td (again and again) Tj ET");
    for below in 5..14 {
        paper.stream(&format!("{form} {}", resources(below)), "/X Do ".repeat(10));
    }
    let pdf = Pdf::new(paper.finish("/X Do ".repeat(10))).expect("a document");
    let begun = Instant::now();
    let text = |stop: &dyn Fn() -> bool| text(&pdf.pages()[0], &Cache::new(), stop);
    assert!(matches!(text(&|| begun.elapsed() > Duration::from_millis(50)), Err(PageError::Stopped)));
    assert!(begun.elapsed() < Duration::from_secs(5));
    // Nobody has to stop it: it gives up by itself, and has what it found until then.
    assert_eq!(all(&text(&|| false).expect("its text")), "again and again");
    assert!(begun.elapsed() < Duration::from_secs(60), "{:?}", begun.elapsed());
}

/// Three pages with an outline and links. The objects: 4 font, 5 and 6 more pages, 7
/// outline, 8 to 11 its headings, 12 a list of names, 13 the one above it, 14 and on links.
fn with_places() -> Vec<u8> {
    let mut paper = Paper::new(300.0, 200.0, &format!("/Annots [14 0 R 15 0 R 16 0 R 17 0 R 18 0 R 99 0 R] {FONT}"));
    paper.object(HELVETICA);
    for height in [400, 600] {
        paper.object(&format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 {height}] >>"));
    }
    paper.object("<< /Type /Outlines /First 8 0 R /Last 11 0 R /Count 3 >>");
    paper.object("<< /Title (One) /Parent 7 0 R /Dest [3 0 R /XYZ 0 150 0] /First 9 0 R /Last 10 0 R /Next 11 0 R >>");
    paper.object("<< /Title <FEFF0050006500720063006800E9> /Dest (chapter) /Next 10 0 R >>");
    // This one leads back to where it came from.
    paper.object("<< /Title (Three) /A << /S /GoTo /D [6 0 R /Fit] >> /Next 9 0 R >>");
    paper.object("<< /Title (Nowhere) /A << /S /URI /URI (https://example.org/) >> /First 8 0 R >>");
    paper.object("<< /Names [(book) [3 0 R /Fit] (chapter) << /D [5 0 R /FitH 300] >>] /Limits [(book) (chapter)] >>");
    paper.object("<< /Kids [12 0 R 13 0 R] >>");
    let link = "/Type /Annot /Subtype /Link /Rect";
    paper.object(&format!("<< {link} [10 150 60 170] /Dest /old >>"));
    paper.object(&format!("<< {link} [10 120 60 140] /A << /S /URI /URI (https://example.org/a?b=1) >> >>"));
    paper.object(&format!("<< {link} [10 90 60 110] /A << /S /GoTo /D (chapter) >> >>"));
    paper.object(&format!("<< {link} [10 60 60 80] /A << /S /GoTo /D (no such place) >> >>"));
    paper.object("<< /Type /Annot /Subtype /Text /Rect [0 0 9 9] /Contents (A note) >>");
    let file = String::from_utf8(paper.finish("")).expect("nothing but letters");
    // The catalogue and the list of pages are written by `Paper`, for one page.
    let more = "<< /Type /Catalog /Pages 2 0 R /Outlines 7 0 R /Names << /Dests 13 0 R >> /Dests << /old [2 /FitH 500] >> >>";
    let file = file.replace("<< /Type /Catalog /Pages 2 0 R >>", more);
    file.replace("/Kids [3 0 R] /Count 1", "/Kids [3 0 R 5 0 R 6 0 R] /Count 3").into_bytes()
}

#[test]
fn an_outline_is_read_as_a_list() {
    let pdf = Pdf::new(with_places()).expect("a document");
    let heading = |title: &str, level, target| Heading { title: title.into(), level, target };
    let to = |page, top| Some(Target { page, top });
    assert_eq!(
        Places::new(&pdf).outline(),
        [
            heading("One", 0, to(0, Some(50.0))),
            heading("Perché", 1, to(1, Some(100.0))),
            heading("Three", 1, to(2, None)),
            heading("Nowhere", 0, None),
        ]
    );
    let plain = Pdf::new(Paper::new(9.0, 9.0, "").finish("")).expect("a document");
    assert_eq!(Places::new(&plain).outline(), []);
}

#[test]
fn links_lead_to_pages_and_out() {
    let pdf = Pdf::new(with_places()).expect("a document");
    let places = Places::new(&pdf);
    let links = places.links(0);
    let ways: Vec<Way> = links.iter().map(|link| link.way.clone()).collect();
    assert_eq!(
        ways,
        [
            Way::To(Target { page: 2, top: Some(100.0) }),
            Way::Out("https://example.org/a?b=1".into()),
            Way::To(Target { page: 1, top: Some(100.0) }),
        ]
    );
    let Link { spot, .. } = &links[0];
    assert_eq!((spot.left, spot.top, spot.right, spot.bottom), (10.0, 30.0, 60.0, 50.0));
    assert_eq!(places.links(1), []);
    assert_eq!(places.links(9), []);
}

#[test]
fn what_is_missing_does_not_hide_what_is_behind_it() {
    let mut paper = Paper::new(300.0, 200.0, "/Annots [99 0 R null 5 0 R 6 0 R]");
    paper.object("<< /Kids [99 0 R 7 0 R] >>");
    for (left, name) in [(10, "one"), (20, "two")] {
        paper.object(&format!("<< /Type /Annot /Subtype /Link /Rect [{left} 10 {} 20] /Dest ({name}) >>", left + 5));
    }
    paper.object("<< /Names [(gone) 99 0 R (nothing) null (one) [3 0 R /FitH 150] (two) [3 0 R /FitH 50] (two) [3 0 R /Fit]] >>");
    let file = String::from_utf8(paper.finish("")).expect("nothing but letters");
    let more = "<< /Type /Catalog /Pages 2 0 R /Names << /Dests 4 0 R >> /Dests << /gone 99 0 R >> >>";
    let pdf = Pdf::new(file.replace("<< /Type /Catalog /Pages 2 0 R >>", more).into_bytes()).expect("a document");
    let ways: Vec<Way> = Places::new(&pdf).links(0).into_iter().map(|link| link.way).collect();
    assert_eq!(ways, [50.0, 150.0].map(|top| Way::To(Target { page: 0, top: Some(top) })));
}

#[test]
fn a_book_with_many_names_is_read_in_a_moment() {
    // Each heading asks for a name, and all names were looked through each time.
    const NAMES: usize = 20_000;
    const HEADINGS: usize = 2_000;
    let mut paper = Paper::new(300.0, 200.0, "");
    let names: String = (0..NAMES).map(|name| format!("(equation.{name}) [3 0 R /FitH {}] ", name % 200)).collect();
    paper.object(&format!("<< /Names [{names}] >>"));
    paper.object("<< /Type /Outlines /First 6 0 R >>");
    for heading in 0..HEADINGS {
        paper.object(&format!("<< /Title (T) /Dest (equation.{}) /Next {} 0 R >>", NAMES - 1 - heading, heading + 7));
    }
    let file = String::from_utf8(paper.finish("")).expect("nothing but letters");
    let more = "<< /Type /Catalog /Pages 2 0 R /Outlines 5 0 R /Names << /Dests 4 0 R >> >>";
    let pdf = Pdf::new(file.replace("<< /Type /Catalog /Pages 2 0 R >>", more).into_bytes()).expect("a document");
    let begun = Instant::now();
    let outline = Places::new(&pdf).outline();
    assert!(outline.len() >= HEADINGS && outline[..HEADINGS].iter().all(|heading| heading.target.is_some()));
    println!("{NAMES} names, {HEADINGS} headings: {:?}", begun.elapsed());
    assert!(begun.elapsed() < Duration::from_secs(5), "{:?}", begun.elapsed());
}
