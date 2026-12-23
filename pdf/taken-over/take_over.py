#!/usr/bin/env python3
# Takes the crates `hayro-font` and `hayro-interpret` over from their files on
# crates.io, as TAKEN-OVER.md in the folder above says it:
#
#     curl -LO https://static.crates.io/crates/hayro-font/hayro-font-0.6.0.crate
#     python3 pdf/taken-over/take_over.py hayro-font-0.6.0.crate pdf/font
#
# First come the changes that are the same in every file, then those that were made
# by hand: they are in the patches beside this file. What is in the folder already is
# replaced, all but its `Cargo.toml`, which is ours. Without a patch (`--plain`) the
# folder is what the patch has to be made against when a new version comes.
#
# Needs nothing but Python and `patch`.
import hashlib, os, re, shutil, subprocess, sys, tarfile

here = os.path.dirname(os.path.abspath(__file__))

CRATES = {
    # The file on crates.io: its SHA-256, and what is left behind of it.
    'hayro-font-0.6.0': ('7280853684e279fa21a972f6d7da39df7a4833a055c27fa5af95412b721a6c08', ()),
    # The two profiles are for the library of colours that stays behind too.
    'hayro-interpret-0.10.0': ('dfbe7770c59913e595be4ac3b3b05b1330d3dd9a36506f79aa38f6d42bf87d5b', ('assets/',)),
}
KEPT = ('src/', 'assets/', 'LICENSE-APACHE', 'LICENSE-MIT')

# What a file has without asking where there is a standard library, and what it has
# to ask `pdf-lite` for where there is none.
NEEDS = re.compile(
    r'(?<!::)\b(Vec|Box|String|ToString|ToOwned)\b|\b(vec|format)!'
    r'|\.(to_string|to_owned)\(|\bstr::to_string\b')
ASK = 'use std::prelude::*;\n'
NEEDS_NUMBERS = re.compile(
    r'\.(sqrt|powi|powf|ln|log2|log10|sin|cos|atan2|floor|ceil|round|trunc)\(')
ASK_NUMBERS = (
    '// A test has the standard library, whose numbers can do this by themselves.\n'
    '#[cfg(not(test))]\n'
    'use std::float::Float;\n')


def without_words(text):
    """The code alone: neither remarks nor what stands in quotes."""
    text = re.sub(r'//[^\n]*', '', text)
    return re.sub(r'"(\\.|[^"\\])*"', '""', text, flags=re.S)


def first_item(text):
    """Where the first item begins, behind the remarks about the whole file."""
    at = 0
    head = re.compile(r'\s+|//[^\n]*\n|/\*.*?\*/|#!\[[^\]]*\]', re.S)
    while found := head.match(text, at):
        at = found.end()
    return at


def ask(code, at, indent=''):
    """The code with a line at its beginning for what it needs, if it needs anything."""
    needed = without_words(code)
    line = ASK if NEEDS.search(needed) else ''
    line += ASK_NUMBERS if NEEDS_NUMBERS.search(needed) and not indent else ''
    return code[:at] + ''.join(indent + part for part in line.splitlines(True)) + code[at:]


def ask_for_what_is_missing(text):
    tests = re.search(r'#\[cfg\(test\)\]\nmod \w+ \{\n', text)
    if tests is None:
        return ask(text, first_item(text))
    code, inside = text[:tests.start()], text[tests.end():]
    if '    use super::*;' not in inside:
        inside = ask(inside, 0, '    ')
    return ask(code, first_item(code)) + tests.group(0) + inside


def without_the_standard_library(name, text):
    text = text.replace('use rustc_hash::FxHashMap;', 'use std::collections::FxHashMap;')
    text = ask_for_what_is_missing(text)
    if name == 'src/lib.rs':
        text = text.replace('#![forbid(unsafe_code)]\n', '#![no_std]\n#![forbid(unsafe_code)]\n', 1)
        at = first_item(text)
        text = text[:at] + 'extern crate pdf_lite as std;\n\n' + text[at:]
    return text


def main():
    plain = '--plain' in sys.argv
    crate, folder = [word for word in sys.argv[1:] if word != '--plain']
    name = os.path.basename(crate).removesuffix('.crate')
    if name not in CRATES:
        sys.exit(f'{name} is not one of {", ".join(CRATES)}')
    digest, left_behind = CRATES[name]
    with open(crate, 'rb') as file:
        if hashlib.sha256(file.read()).hexdigest() != digest:
            sys.exit(f'{crate} is not the file that was taken over')

    for old in ('src', 'assets'):
        shutil.rmtree(os.path.join(folder, old), ignore_errors=True)
    with tarfile.open(crate) as archive:
        for member in archive:
            inside = member.name.removeprefix(name + '/')
            if not member.isfile() or not inside.startswith(KEPT) or inside.startswith(left_behind):
                continue
            data = archive.extractfile(member).read()
            if inside.endswith('.rs'):
                data = without_the_standard_library(inside, data.decode()).encode()
            path = os.path.join(folder, inside)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, 'wb') as file:
                file.write(data)
    if not plain:
        with open(os.path.join(here, name + '.patch')) as patch:
            subprocess.run(['patch', '-p1', '--no-backup-if-mismatch', '-d', folder], stdin=patch, check=True)


main()
