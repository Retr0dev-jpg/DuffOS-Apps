//! Passwords, and which bytes their letters are.

use std::fs;
use std::path::Path;

use pdf::hayro_syntax::{DecryptionError, LoadPdfError};

/// Whether a document opens with a password.
fn opens(name: &str, password: &str) -> bool {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples").join(name);
    match pdf::open(fs::read(path).expect("a sample"), password) {
        Ok(pdf) => {
            assert_eq!(pdf.pages().len(), 1, "{name}, {password:?}");
            true
        }
        Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected)) => false,
        Err(error) => panic!("{name}, {password:?}: {error:?}"),
    }
}

#[test]
fn a_password_with_accents_opens_a_document_from_before_pdf_2() {
    // The bytes of PDFDocEncoding, which has the euro in another place than Windows.
    assert!(opens("accents-by-the-book.pdf", "perché 5 €"));
    for wrong in ["", "perche 5 €", "perché 5 e", "perchè 5 €", "perché 5 €€", "регсһé 5 €"] {
        assert!(!opens("accents-by-the-book.pdf", wrong), "{wrong:?}");
    }
}

#[test]
fn it_opens_one_whose_program_took_the_bytes_of_utf_8() {
    assert!(opens("accents-as-utf-8.pdf", "perché"));
    for wrong in ["", "perche", "perchè", "perchí", "perchß", "perch"] {
        assert!(!opens("accents-as-utf-8.pdf", wrong), "{wrong:?}");
    }
}
