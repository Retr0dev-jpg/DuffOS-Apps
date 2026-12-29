//! `setjmp` and `longjmp`: leaving any number of functions at once.
//!
//! In assembly, because it is about registers and nothing else: a function of Rust cannot come back twice. What is kept
//! is what a function has to leave as it was by the calling convention: whoever called `setjmp` finds everything else
//! gone after a call anyway.

use core::arch::naked_asm;
use core::ffi::c_int;

/// Keeps where the program is, in eight numbers at the address, and answers 0. It comes back from here once more
/// when somebody calls `longjmp` with the same address.
#[unsafe(naked)]
#[cfg_attr(not(test), unsafe(no_mangle))]
#[cfg_attr(test, unsafe(export_name = "duffos_setjmp"))]
unsafe extern "sysv64" fn setjmp(_place: *mut [i64; 8]) -> c_int {
    naked_asm!(
        "mov [rdi], rbx",
        "mov [rdi + 8], rbp",
        "mov [rdi + 16], r12",
        "mov [rdi + 24], r13",
        "mov [rdi + 32], r14",
        "mov [rdi + 40], r15",
        // The stack as it is when this function has returned, and where that goes on.
        "lea rdx, [rsp + 8]",
        "mov [rdi + 48], rdx",
        "mov rdx, [rsp]",
        "mov [rdi + 56], rdx",
        "xor eax, eax",
        "ret",
    )
}

/// Goes back to where `setjmp` was called with this address, which returns `value` this time, or 1 in the place of 0. The
/// function that has called it must not have returned.
#[unsafe(naked)]
#[cfg_attr(not(test), unsafe(no_mangle))]
#[cfg_attr(test, unsafe(export_name = "duffos_longjmp"))]
unsafe extern "sysv64" fn longjmp(_place: *mut [i64; 8], _value: c_int) -> ! {
    naked_asm!(
        "mov eax, esi",
        // One more if it is zero.
        "cmp eax, 1",
        "adc eax, 0",
        "mov rbx, [rdi]",
        "mov rbp, [rdi + 8]",
        "mov r12, [rdi + 16]",
        "mov r13, [rdi + 24]",
        "mov r14, [rdi + 32]",
        "mov r15, [rdi + 40]",
        "mov rsp, [rdi + 48]",
        "jmp qword ptr [rdi + 56]",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Calls `setjmp`, and the first time that it comes back `then` with the same address. Returns what `setjmp` has
    /// answered last. (In assembly because the compiler for Rust does not know that a function can come back twice.)
    #[unsafe(naked)]
    unsafe extern "sysv64" fn sets(_place: *mut [i64; 8], _then: extern "sysv64" fn(*mut [i64; 8])) -> c_int {
        naked_asm!(
            "push rbx",
            "push r12",
            "sub rsp, 8",
            "mov rbx, rdi",
            "mov r12, rsi",
            "call {setjmp}",
            "test eax, eax",
            "jne 2f",
            "mov rdi, rbx",
            "call r12",
            "mov eax, -1",
            "2:",
            "add rsp, 8",
            "pop r12",
            "pop rbx",
            "ret",
            setjmp = sym setjmp,
        )
    }

    /// Goes back out of several functions, with what is left of `deep` as the value.
    #[inline(never)]
    fn from_below(place: *mut [i64; 8], deep: c_int, value: c_int) -> c_int {
        if deep == 0 {
            // SAFETY: `sets` has set the place and has not returned. Nothing on the way has to be dropped.
            unsafe { longjmp(place, value) };
        }
        std::hint::black_box(from_below(place, deep - 1, value)) + 1
    }

    #[test]
    fn a_jump_comes_back_with_its_value_and_with_the_registers_as_they_were() {
        extern "sysv64" fn seven(place: *mut [i64; 8]) {
            from_below(place, 20, 7);
        }
        extern "sysv64" fn zero(place: *mut [i64; 8]) {
            from_below(place, 0, 0);
        }
        extern "sysv64" fn less(place: *mut [i64; 8]) {
            from_below(place, 3, -5);
        }
        extern "sysv64" fn does_not_jump(_: *mut [i64; 8]) {}
        let mut place = [0; 8];
        // What the compiler keeps in registers over the call is to be found again: many values, and all used.
        let kept: Vec<u64> = std::hint::black_box((0..12).collect());
        let mut sum = 0;
        for (then, value) in [(seven as extern "sysv64" fn(_), 7), (zero, 1), (less, -5), (does_not_jump, -1)] {
            // SAFETY: the place is there for all of the call.
            assert_eq!(unsafe { sets(&raw mut place, then) }, value);
            sum += kept.iter().sum::<u64>();
        }
        assert_eq!(sum, 4 * 66);
    }
}
