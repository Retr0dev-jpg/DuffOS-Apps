//! Opening a document, also one that is locked with a password.
//!
//! A password is a row of bytes, and which bytes a letter with an accent is has changed.
//! Since PDF 2.0 they are those of UTF-8. Before, they are those of an encoding of its own,
//! PDFDocEncoding, with a byte for each letter: that of Latin-1 wherever Latin-1 has a letter.
//! The two differ where Latin-1 has none: from 0x18 to 0x1F, from 0x80 to 0x9E and at 0xA0
//! PDFDocEncoding has accents without a letter, signs such as dashes and quotation marks, a
//! few letters more and the sign of the euro; 0x7F, 0x9F and 0xAD are nothing. `hayro-syntax`
//! knows which of the two a document wants, and brings the words into it.
//!
//! Some of the programs that lock documents do not: ReportLab writes the bytes of UTF-8 in
//! the old way as well, and pypdf does if there is one letter that Latin-1 has not. Such a
//! document wants another word than the user knows, the one that has these bytes in
//! PDFDocEncoding, and that is what is tried behind his own.

use alloc::string::String;
use core::hint::black_box;

use hayro_interpret::hayro_syntax::{DecryptionError, LoadPdfError, Pdf, PdfData};

/// What PDFDocEncoding has from 0x80 on, up to the first byte that is nothing.
const FROM_0X80: [char; 31] = [
    '\u{2022}', '\u{2020}', '\u{2021}', '\u{2026}', '\u{2014}', '\u{2013}', '\u{0192}', '\u{2044}', '\u{2039}', '\u{203A}', '\u{2212}',
    '\u{2030}', '\u{201E}', '\u{201C}', '\u{201D}', '\u{2018}', '\u{2019}', '\u{201A}', '\u{2122}', '\u{FB01}', '\u{FB02}', '\u{0141}',
    '\u{0152}', '\u{0160}', '\u{0178}', '\u{017D}', '\u{0131}', '\u{0142}', '\u{0153}', '\u{0161}', '\u{017E}',
];

/// Opens a document. The password is empty for one that has none, or that everybody may read.
pub fn open(data: impl Into<PdfData>, password: &str) -> Result<Pdf, LoadPdfError> {
    let data = data.into();
    let result = Pdf::new_with_password(data.clone(), password);
    if !matches!(result, Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected))) || password.is_ascii() {
        return result;
    }
    let Some(other) = with_the_bytes_of(password) else { return result };
    let result = Pdf::new_with_password(data, &other);
    let mut bytes = other.into_bytes();
    bytes.fill(0);
    // Nobody reads it any more, and without this the compiler would know that.
    black_box(&bytes);
    result
}

/// The word that in PDFDocEncoding has the bytes which `word` has in UTF-8. There is none for a
/// word with a byte that is nothing there: "í" and "ß" have one.
fn with_the_bytes_of(word: &str) -> Option<String> {
    if word.bytes().any(|byte| matches!(byte, 0x7F | 0x9F | 0xAD)) {
        return None;
    }
    // Room for all of it, so that no part of it stays behind where it was before.
    let mut other = String::with_capacity(4 * word.len());
    for byte in word.bytes() {
        other.push(match byte {
            0x80..=0x9E => FROM_0X80[usize::from(byte - 0x80)],
            0xA0 => '\u{20AC}',
            // The others are those of Latin-1, and what no key makes is no part of a password.
            _ => char::from(byte),
        });
    }
    Some(other)
}
