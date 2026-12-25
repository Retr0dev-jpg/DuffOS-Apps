//! A program that fills much memory with numbers and looks whether they stay. With more than the
//! computer has, the system has to keep a part of them somewhere else and to bring it back unchanged.

use alloc::vec::Vec;
use core::ptr::NonNull;
use core::slice;

use duffos_sdk::abi::Error;
use duffos_sdk::{fs, mem, println, test_line, thread};

/// How much is asked for at a time.
const BLOCK_BYTES: usize = 256 * 1024;
const WORDS_OF_PAGE: usize = mem::PAGE_BYTES / 8;
const BLOCKS_OF_MIB: usize = (1 << 20) / BLOCK_BYTES;
/// Each of them looks after one part of the memory.
const THREADS: usize = 2;
/// A file whose text the kernel writes into some of the pages.
const FILE: &str = "/samples/hello.txt";

/// A block, of which only one thread knows at a time.
struct Block(NonNull<u8>);

// SAFETY: it is memory of the program, and whoever has the block has it alone.
unsafe impl Send for Block {}

impl Block {
    fn pages(&mut self) -> impl Iterator<Item = &mut [u64]> {
        // SAFETY: the block is this program's until the end and has so many bytes, beginning with a page;
        // it is borrowed for as long as the pages are in use, and any bits are a number.
        let words = unsafe { slice::from_raw_parts_mut(self.0.as_ptr().cast::<u64>(), BLOCK_BYTES / 8) };
        words.chunks_exact_mut(WORDS_OF_PAGE)
    }
}

/// The number that a word has in a round. No two words of the program have the same, so that a page
/// in the place of another one is found, and no page looks like another one to whoever moves it.
fn number(round: u64, page: u64, word: u64) -> u64 {
    let mixed = ((round << 48 | page << 16 | word) ^ 0x5DF0_5A11_D15C_0B1E).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    mixed ^ mixed >> 29
}

/// The blocks of one thread. `first_page` is the number of their first page among those of the program.
struct Part {
    first_page: u64,
    blocks: Vec<Block>,
}

impl Part {
    fn pages(&mut self) -> impl Iterator<Item = (u64, &mut [u64])> {
        (self.first_page..).zip(self.blocks.iter_mut().flat_map(Block::pages))
    }

    fn fill(&mut self, round: u64) {
        for (page, words) in self.pages() {
            for (index, word) in (0..).zip(words) {
                *word = number(round, page, index);
            }
        }
    }

    /// Looks at everything and leaves the numbers of the next round. Returns how many pages were not as
    /// they were left.
    fn check(&mut self, round: u64) -> usize {
        let mut wrong = 0;
        for (page, words) in self.pages() {
            let is_right = (0..).zip(&*words).all(|(index, &word)| word == number(round, page, index));
            if !is_right {
                wrong += 1;
                println!("faults: PAGE {page} IS NOT WHAT I LEFT THERE IN ROUND {round}.");
            }
            for (index, word) in (0..).zip(words) {
                *word = number(round + 1, page, index);
            }
        }
        wrong
    }

    /// Has the kernel write the text of a file to one page of each block, wherever that is, and puts the
    /// numbers back that were there. Returns how many times the text was not there.
    fn have_the_kernel_write(&mut self, round: u64, text: &[u8]) -> Result<usize, Error> {
        let pages_of_block = (BLOCK_BYTES / mem::PAGE_BYTES) as u64;
        let mut wrong = 0;
        for (page, words) in self.pages().filter(|(page, _)| page % pages_of_block == round % pages_of_block) {
            // SAFETY: the same memory as bytes, borrowed for as long.
            let bytes = unsafe { slice::from_raw_parts_mut(words.as_mut_ptr().cast::<u8>(), mem::PAGE_BYTES) };
            let length = fs::read_at(FILE, 0, bytes)?;
            wrong += usize::from(bytes[..length] != *text);
            for (index, word) in (0..).zip(words) {
                *word = number(round, page, index);
            }
        }
        Ok(wrong)
    }
}

/// `faults.app pattern <MiB> <rounds>`.
pub fn fills_and_checks(mib: &str, rounds: &str) -> i32 {
    let (Ok(mib), Ok(rounds)) = (mib.parse::<usize>(), rounds.parse::<u64>()) else {
        println!("faults: how many MiB, and how many rounds?");
        return 2;
    };
    let text = match fs::read(FILE) {
        Ok(text) if text.len() <= mem::PAGE_BYTES => text,
        _ => {
            println!("faults: there is no {FILE}, or it is too long");
            return 1;
        }
    };
    let mut parts: Vec<Part> = Vec::with_capacity(THREADS);
    let of_thread = (mib * BLOCKS_OF_MIB).div_ceil(THREADS);
    for index in 0..THREADS {
        let mut blocks = Vec::with_capacity(of_thread);
        while blocks.len() < of_thread {
            match mem::map(BLOCK_BYTES) {
                Ok(block) => blocks.push(Block(block)),
                Err(error) => {
                    let had = (index * of_thread + blocks.len()) / BLOCKS_OF_MIB;
                    test_line!("faults", "refused after {had} of {mib} MiB ({})", error.message());
                    return 1;
                }
            }
        }
        parts.push(Part { first_page: (index * of_thread * (BLOCK_BYTES / mem::PAGE_BYTES)) as u64, blocks });
    }
    test_line!("faults", "has {mib} MiB");

    let mut threads = Vec::with_capacity(THREADS);
    for mut part in parts {
        let text = text.clone();
        let work = move || {
            part.fill(0);
            let mut wrong = 0;
            for round in 0..rounds {
                wrong += part.check(round);
                match part.have_the_kernel_write(round + 1, &text) {
                    Ok(count) => wrong += count,
                    Err(error) => {
                        println!("faults: THE KERNEL DOES NOT WRITE INTO MY MEMORY ({}).", error.message());
                        wrong += 1;
                    }
                }
            }
            wrong
        };
        match thread::spawn("looks after memory", work) {
            Ok(thread) => threads.push(thread),
            Err(error) => {
                println!("faults: a thread did not start: {}", error.message());
                return 1;
            }
        }
    }
    let wrong: usize = threads.into_iter().map(thread::JoinHandle::join).sum();
    if wrong == 0 {
        test_line!("faults", "{rounds} rounds over {mib} MiB, and every page was as I left it");
        0
    } else {
        test_line!("faults", "{wrong} PAGES WERE NOT AS I LEFT THEM");
        3
    }
}
