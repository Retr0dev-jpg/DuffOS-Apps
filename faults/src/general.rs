//! The registers that every instruction uses. A program that is interrupted, or that calls the
//! system, finds all of them as they were, but for the one that has the answer of a call.

use core::arch::asm;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use duffos_sdk::abi::call;
use duffos_sdk::{println, thread, time};

/// For how long, unless it is told.
const SECONDS: u64 = 3;
const THREADS: usize = 3;
/// Most turns of a loop between two calls, in which the processor may be interrupted.
const TURNS: u64 = 2000;

/// Puts numbers that belong to `seed` into all registers but the stack pointer, waits for `turns`
/// turns of a loop, calls the system, and looks at all of them again. Returns zero if each has its
/// number, and otherwise some bits. RAX counts the turns, and R15 counts them once more, so an
/// interrupt that changes RAX shows as well.
fn keeps(seed: u64, turns: u64) -> u64 {
    let wrong: u64;
    // SAFETY: the call reads no memory of this program and writes none. The two registers that the
    // compiler wants to keep for itself are put back, and the stack is where it was in the end.
    unsafe {
        asm!(
            "push rbx",
            "push rbp",
            "push rax",
            "push rcx",
            "lea rbx, [rax + 1]",
            "lea rcx, [rax + 2]",
            "lea rdx, [rax + 3]",
            "lea rsi, [rax + 4]",
            "lea rdi, [rax + 5]",
            "lea rbp, [rax + 6]",
            "lea r8, [rax + 7]",
            "lea r9, [rax + 8]",
            "lea r10, [rax + 9]",
            "lea r11, [rax + 10]",
            "lea r12, [rax + 11]",
            "lea r13, [rax + 12]",
            "lea r14, [rax + 13]",
            "lea r15, [rax + 14]",
            "mov rax, [rsp]",
            "2:",
            "lea r15, [r15 + 1]",
            "dec rax",
            "jnz 2b",
            "mov eax, {uptime}",
            "int 0x80",
            // Each less its number is zero.
            "mov rax, [rsp + 8]",
            "neg rax",
            "lea rbx, [rbx + rax - 1]",
            "lea rcx, [rcx + rax - 2]",
            "lea rdx, [rdx + rax - 3]",
            "lea rsi, [rsi + rax - 4]",
            "lea rdi, [rdi + rax - 5]",
            "lea rbp, [rbp + rax - 6]",
            "lea r8, [r8 + rax - 7]",
            "lea r9, [r9 + rax - 8]",
            "lea r10, [r10 + rax - 9]",
            "lea r11, [r11 + rax - 10]",
            "lea r12, [r12 + rax - 11]",
            "lea r13, [r13 + rax - 12]",
            "lea r14, [r14 + rax - 13]",
            "lea r15, [r15 + rax - 14]",
            "sub r15, [rsp]",
            "mov rax, rbx",
            "or rax, rcx",
            "or rax, rdx",
            "or rax, rsi",
            "or rax, rdi",
            "or rax, rbp",
            "or rax, r8",
            "or rax, r9",
            "or rax, r10",
            "or rax, r11",
            "or rax, r12",
            "or rax, r13",
            "or rax, r14",
            "or rax, r15",
            "add rsp, 16",
            "pop rbp",
            "pop rbx",
            uptime = const call::UPTIME,
            inout("rax") seed => wrong,
            inout("rcx") turns => _,
            out("rdx") _,
            out("rsi") _,
            out("rdi") _,
            out("r8") _,
            out("r9") _,
            out("r10") _,
            out("r11") _,
            out("r12") _,
            out("r13") _,
            out("r14") _,
            out("r15") _,
        );
    }
    wrong
}

/// Several threads keep numbers in their registers for as long as `seconds` says, a word with a
/// number. They call the system over and over meanwhile, and are interrupted.
pub fn keep_for(seconds: &str) -> i32 {
    static ROUNDS: AtomicU64 = AtomicU64::new(0);
    static WRONG: AtomicBool = AtomicBool::new(false);
    let end = time::uptime_ms() + seconds.parse().unwrap_or(SECONDS) * 1000;
    let work = move |number: u64| {
        let mut round = 0;
        while time::uptime_ms() < end && !WRONG.load(Ordering::Relaxed) {
            round += 1;
            // Numbers with bits in both halves, others in each thread and in each round.
            let seed = (number << 56 | round).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let wrong = keeps(seed, 1 + round % TURNS);
            if wrong != 0 {
                WRONG.store(true, Ordering::Relaxed);
                println!("faults: A REGISTER OF THREAD {number} WAS CHANGED IN ROUND {round} ({wrong:#x}).");
            }
        }
        ROUNDS.fetch_add(round, Ordering::Relaxed);
    };
    let mut others = alloc::vec::Vec::new();
    for number in 1..THREADS as u64 {
        match thread::spawn("registers", move || work(number)) {
            Ok(thread) => others.push(thread),
            Err(error) => println!("faults: a thread did not start: {}", error.message()),
        }
    }
    work(0);
    let threads = others.len() + 1;
    others.into_iter().for_each(|thread| thread.join());
    if WRONG.load(Ordering::Relaxed) || threads != THREADS {
        return 3;
    }
    let rounds = ROUNDS.load(Ordering::Relaxed);
    println!("faults: {threads} threads called the system {rounds} times, and every register was what it had been.");
    0
}

/// The same for as long as is usual.
pub fn keep() -> i32 {
    keep_for("")
}
