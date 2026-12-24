//! Tells the linker where the executable "starts": a library starts nowhere, and has the table of its functions
//! there. (`.cargo/config.toml` names the place for programs; the last one that is named counts.)

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-link-arg-bins=--entry=DUFFOS_LIBRARY");
}
