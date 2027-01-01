# Working on the programs of DuffOS

For whoever changes this repository, person or AI agent. The rules, the style and the checks are those of the system:
read its [AGENTS.md](https://github.com/Retr0dev-jpg/DuffOS/blob/main/AGENTS.md) first (`../DuffOS/AGENTS.md`). Here is
only what is different. All documentation is in `../DuffOS/docs/`; the pages for programs are in `../DuffOS/docs/sdk/`.

## What is where

| Folder or file | What it is |
|---|---|
| A folder from the table in [README.md](README.md) | One program: its window, its beginning and its end |
| `files/`, `choices/`, `drives/`, `check/` | Libraries: what two or more programs have in common |
| `pdf/` | The PDF Viewer without its window. `pdf/font/` and `pdf/interpret/` were taken over from others: `pdf/TAKEN-OVER.md` |
| `libc/` | The C library, in Rust; only its headers and one test program are in C |
| `ports/` | What is needed to make a program of DuffOS of one in C |
| `languages/` | The translations, a folder for each language, a file for each program |
| `xtask/` | The build tool, `cargo xtask` |
| `programs.txt` | The programs, and where each goes on the volume |
| `published.txt` | The packages that were published, with their sums. A dash stands for a sum that nobody wrote down; that number is used up |
| `.cargo/config.toml` | How a program is compiled and linked |

What a program of the system does apart from its window is mostly in a crate under `../DuffOS/crates/`, with its tests.
The SDK is in `../DuffOS/sdk/`.

## Rules

* Both repositories lie side by side, as `DuffOS` and `DuffOS Apps`. A change that needs both gets a branch of the same
  name in both: the CI of the system builds the two together.
* Logic that can run without a window goes into a crate of the system, with tests. The folder of the program keeps the
  window.
* A program that is not of the system asks for as few permissions as it can, in the line `asks` of its note.
* A text the user reads goes through `lang` and gets its Italian line in `languages/it/`.
* Icons are drawn, never emoji.
* A new program is made with `cargo xtask new <name>` and gets a row in the table of README.md, as does a new version.
* A number in `published.txt` never comes again with something else in it: raise the version.
* Never run `cargo fmt`. No tag and no release without the owner's word: a pushed tag publishes a package.

## Checks

Never run two `cargo` commands at once in one checkout.

```
cargo test                                            # the tool, the table in README.md, the translations, pdf, libc
cargo xtask build                                     # all programs, for DuffOS
cargo clippy --package xtask --all-targets -- -D warnings
cargo clippy --workspace --exclude xtask --target x86_64-unknown-none -- -D warnings
cargo clippy --package curves --package pdf --package pdf-viewer --package player --target x86_64-unknown-linux-musl -- -D warnings
```

Then, in `../DuffOS`:

```
cargo xtask run                                       # try it in QEMU
cargo xtask test <part of a name>                     # the scenarios of your part, in tests/scenarios/
```

The programs themselves have no tests that run on the build machine: the scenarios of the system test them.
