# What is taken over here

`font` and `interpret` are two crates of the project **hayro**, which reads and draws PDF documents in Rust. They are not used from crates.io, because a program of DuffOS has no standard library and they want one. What they want of it needs no system underneath, so the same files work
here with few changes. The third crate of hayro that DuffOS uses, `hayro-syntax`, works without the standard library as it is and comes from crates.io.

| Folder | Crate | Version | SHA-256 of the file on crates.io |
|---|---|---|---|
| `font` | [`hayro-font`](https://crates.io/crates/hayro-font) | 0.6.0 | `7280853684e279fa21a972f6d7da39df7a4833a055c27fa5af95412b721a6c08` |
| `interpret` | [`hayro-interpret`](https://crates.io/crates/hayro-interpret) | 0.10.0 | `dfbe7770c59913e595be4ac3b3b05b1330d3dd9a36506f79aa38f6d42bf87d5b` |

Both come from <https://github.com/LaurenzV/hayro> and may be used under the Apache License 2.0 or the MIT License, whichever one likes; both texts are in each folder. The fonts in `font/assets` stand in for the 14 fonts that a document may use without bringing
them. They are those of PDFium, by Foxit, under a licence of the BSD kind that is beside them.

`font/LICENSE_AGL` is not from the crate; it was put there by us. The names of letters in `font/src/generated/glyph_names.rs` are those of the Adobe Glyph List: all 4,281 names of the list are in it, each with the same letters (compared with the list that `read-fonts` 0.47.0 has in its folder
`data`). That list wants its text beside a program, and the crate does not say where it has the names from. The text is the one at the top of the list. The table has 127 names more, which are not in the list, and the crate says nothing about those either.

`lite` is ours: the few things the two ask the standard library for, made of `core`, `alloc`, `libm` and `once_cell`.

**When these copies can go:** as soon as the two crates work without the standard library themselves. Then `pdf/Cargo.toml` names them as it names `hayro-syntax` now, and what is listed below under *By hand* is either in them or is asked of them.

## How they were changed

`taken-over/take_over.py` makes both folders from the files on crates.io, byte for byte: first what is the same in every file, then the changes made by hand, which are the patches beside it. Nothing in the two folders is to be changed without the patch.

```text
curl -LO https://static.crates.io/crates/hayro-font/hayro-font-0.6.0.crate
python3 pdf/taken-over/take_over.py hayro-font-0.6.0.crate pdf/font
```

**In every file, by the script**

* `lib.rs` says `#![no_std]`, and `extern crate pdf_lite as std;`: whatever a file asks `std` for comes from `lite`.
* A file that uses `Vec`, `String`, `Box`, `format!` and the like without asking for them asks for them, and so does one that takes roots, powers or sines of numbers.
* Tables are those of `pdf-lite` instead of those of the crate `rustc-hash`.

**Left behind:** the examples and the test files of the packages, their `Cargo.toml` (that one is ours, with pinned versions; the lints are theirs), and in `interpret/assets` the two profiles that colours of printers were worked out with.

**By hand, in `font`**

* `cid.rs`: a table is not told how large it will become. Tables that are kept in order have no use for it.
* `true_type.rs`: a letter with a number as large as numbers get does not count up beyond it. That ended the program.
* `cid.rs`, a test only: its lock is that of the real standard library.

**By hand, in `interpret`**

* `color/device_cmyk.rs`: colours out of the four inks are worked out with the plain formula, *(255 - ink) x (255 - black) / 255*. The original asks another outside crate, `moxcms`, which works with profiles of colours, and brings a profile for it. On a screen that has no profile itself the colours would not be exact either.
* `color/icc.rs`: of a profile that a document brings, only the number of its colours counts, and whether they are those of L\*a\*b\*. Gray, red-green-blue or the four inks is what remains of it.
* `color/lab.rs`: L\*a\*b\* is worked out here, for the same reason. The white of the document is the white of the screen.
* `cache.rs`: what is kept is behind an `Rc` without a lock. A document cannot leave its thread, so the lock could not be waited for, and an `Arc` around it only looked as if it could.
* `interpret/mod.rs` and the description in `lib.rs`: the tables that say which letter of a Chinese, Japanese or Korean font is meant are not there to be chosen (`embed-cmaps`): they are packed in a way that wants one more crate and the standard library. A document that names such a table instead of bringing its own does not show that text rightly, and the interpreter gives a warning. What programs write today brings its own.
* `device.rs`, the loop in `interpret/mod.rs`, and the two drawers in `pattern.rs` and `font/type3.rs` that stand between the interpreter and the real one: before every instruction the drawer is asked whether the rest is still wanted (`Device::is_over`). A few lines of a document can say
  that ten things are to be drawn, each of ten others, and so on: nobody would see the end of it, and the program could not be stopped.
* `font/type3.rs`: a letter that is drawn by the document itself and has no colours of its own is all in the colour of the text. The original draws the lines in it in the colour that lines have outside of letters; Poppler and PDFium do not.
* `interpret/path.rs`: an outline that is one point and closed again stays closed. With round ends it is a dot, and the original left it out.
* `x_object/soft_mask.rs`: a mask that does not say in which colours its brightness is meant is a mask as well. The original showed everything then.
* `context.rs`, and where `NESTED_DRAWING` is used: patterns, masks and letters drawn by the document count four times when they are in one another. A program of DuffOS has a stack of 256 KiB, and fifty of them needed twice as much.
* `types.rs`: clips have no key to be kept under. Nobody uses it, and it was made with `BezPath::to_svg`, which wants the standard library.
* `types.rs`, `color/mod.rs`, `color/device_n.rs`: a picture says how many colours a pixel has, and how much memory it takes to turn so many pixels into colours of the screen. That memory is asked for in a way that ends the program, so the drawer makes sure of it beforehand.
* `function/type0.rs`: a table of colours has eight million numbers at the most, and a colour is worked out between the samples of eight inks; for the others the nearest sample counts. Every ink doubles the work: with sixteen a picture of 100 by 100 pixels took half a minute, and nothing could stop it.
* `function/type4.rs`: a formula has 16,384 steps at the most, for the same reason.
* `interpret/mod.rs`: a gradient or tiles that cannot be read give a warning (`UnresolvedPattern`), as pictures do. They were left out without a word.

## Taking a new version

1. Put the version, the SHA-256 that crates.io says and the versions of `Cargo.toml` in here and in `take_over.py`; compare the `[dependencies]` and `[lints]` of the new package with ours.
2. Unpack it without the patch into a folder of its own, `take_over.py --plain <file> <folder>`, and try the patch on it: `patch -p1 --dry-run`.
3. Where it does not fit, make the change again by hand, and the patch anew from the plain folder and the changed one: `diff -ruN a b`, with `Cargo.toml` left out.
4. Run the script as above, then `cargo test`: the crates bring tests of their own, `tests/steps.rs` holds what they make of a page against what it was, and the other tests look at the pages.
