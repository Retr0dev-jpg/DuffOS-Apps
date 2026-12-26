//! The mode `reach <file or folder>`: every way there is to a file that is not this
//! program's to use, one after the other.

use duffos_sdk::abi::Error;
use duffos_sdk::fs::{File, Options, access};
use duffos_sdk::time::DateTime;
use duffos_sdk::{env, fs, println, process};

/// Tries it all, and says for which ways the system has refused. Returns the code to end with.
pub fn everything(path: &str) -> i32 {
    const OWN: &str = "/tmp/faults-own.txt";
    const TAKEN: &str = "/tmp/faults-taken";
    const EVERYBODY: u32 = access::OWNER_READS | access::OWNER_WRITES | access::OTHERS_READ | access::OTHERS_WRITE;
    if let Err(error) = fs::write(OWN, b"mine") {
        println!("faults: {OWN}: {}", error.message());
        return 1;
    }
    let below = alloc::format!("{path}/faults");
    let long_ago = DateTime { year: 1999, month: 2, day: 28, valid: 1, ..DateTime::default() };
    let ways = [
        ("see it", fs::metadata(path).map(drop)),
        ("list it", fs::list(path).map(drop)),
        ("read it", fs::read_at(path, 0, &mut [0; 16]).map(drop)),
        ("write it", fs::write(path, b"faults")),
        ("write behind its end", fs::append(path, b"faults")),
        ("open it", File::open(path).map(drop)),
        ("open it for writing", Options::new().write().open(path).map(drop)),
        ("open it as a new one", Options::new().write().create_new().open(path).map(drop)),
        ("open a new one in it", Options::new().write().create().open(&below).map(drop)),
        ("say when it was changed", fs::set_modified(path, long_ago)),
        ("make a file in it", fs::write(&below, b"faults")),
        ("make it a folder", fs::create_dir(path)),
        ("make a folder in it", fs::create_dir(&below)),
        ("give it another name", fs::rename(path, TAKEN)),
        ("put it in the place of mine", fs::replace(path, OWN)),
        ("give mine its name", fs::rename(OWN, path)),
        ("put mine in its place", fs::replace(OWN, path)),
        ("go into it", env::set_folder(path)),
        ("see whose it is", fs::access(path).map(drop)),
        ("open it to all", fs::set_access(path, None, Some(EVERYBODY)).map(drop)),
        ("start it", process::spawn(path, &[], false).map(drop)),
        ("delete it", fs::remove(path)),
    ];
    let (count, mut open) = (ways.len(), 0);
    for (way, result) in ways {
        // Whether there is such a file is an answer as well.
        if result != Err(Error::NotAllowed) {
            println!("faults: I COULD {way}: {}", result.map_or_else(Error::message, |()| "done"));
            open += 1;
        }
    }
    let _ = fs::remove(OWN);
    if open == 0 {
        println!("faults: {path} is closed to me in {count} ways");
        0
    } else {
        3
    }
}
