//! Functions with any number of arguments, such as `printf`.
//!
//! The C calling convention of this processor passes them as it passes others: whole numbers and
//! pointers in six registers, floating-point numbers in eight, and what is left on the stack. Whoever is
//! called does not know which there are. He puts all of the registers into his own memory and goes through them
//! there, one after the other, with a record of how far he is: that is C's `va_list`, and its
//! layout belongs to the convention, because functions like `vprintf` are handed one.
//!
//! Rust can define such functions itself from a later version on (`c_variadic`). The one that builds DuffOS,
//! 1.98.1, says that they are unstable. So [`variadic!`] makes their beginning in assembly, which puts the
//! registers down as the convention has it, and then calls a function of Rust with a pointer to the record. What
//! is in Rust stays as it is on the day when the macro is no longer needed.

/// How many bytes of the saved registers are for whole numbers, and how many there are of them.
const WHOLE_BYTES: u32 = 6 * 8;
const SAVED_BYTES: u32 = WHOLE_BYTES + 8 * 16;

/// Where somebody is who goes through the arguments of a function: C's `va_list`. (In C the type is an
/// array with one of these, so that a function that is handed one gets a pointer to it.)
#[repr(C)]
pub struct VaList {
    /// Where the next whole number is in `saved`, and where the next floating-point number.
    whole: u32,
    floating: u32,
    /// The next argument on the stack. Each takes eight bytes there.
    on_the_stack: *const u64,
    /// The registers: six of eight bytes, and then eight of sixteen.
    saved: *const u8,
}

impl VaList {
    /// The next argument, a whole number or a pointer. One that is shorter than eight bytes has
    /// anything at all in the rest of them.
    ///
    /// # Safety
    ///
    /// There is one more argument, and it is of this kind.
    pub unsafe fn word(&mut self) -> u64 {
        if self.whole < WHOLE_BYTES {
            let place = self.whole as usize;
            self.whole += 8;
            // SAFETY: the place lies in the part of the saved registers with whole numbers.
            unsafe { self.saved.add(place).cast::<u64>().read() }
        } else {
            // SAFETY: the caller says that there is one, and it is not in a register.
            unsafe { self.next_on_the_stack() }
        }
    }

    /// The next argument, a floating-point number. C passes no shorter ones than `double` here.
    ///
    /// # Safety
    ///
    /// There is one more argument, and it is of this kind.
    pub unsafe fn floating(&mut self) -> f64 {
        if self.floating < SAVED_BYTES {
            let place = self.floating as usize;
            self.floating += 16;
            // SAFETY: the place lies in the part of the saved registers with floating-point numbers.
            unsafe { self.saved.add(place).cast::<f64>().read() }
        } else {
            // SAFETY: as above.
            f64::from_bits(unsafe { self.next_on_the_stack() })
        }
    }

    /// # Safety
    ///
    /// There is an argument on the stack that nobody has fetched yet.
    unsafe fn next_on_the_stack(&mut self) -> u64 {
        // SAFETY: the caller says that there is one. They lie behind each other.
        unsafe {
            let word = self.on_the_stack.read();
            self.on_the_stack = self.on_the_stack.add(1);
            word
        }
    }
}

/// Makes the function `$name` with these arguments and any number of others behind them, which calls `$then`
/// with the same arguments and a pointer to a [`VaList`] with the others. `$next` is the register
/// that `$then` finds this pointer in, and `$bytes` what the arguments with a name take of the registers for whole
/// numbers: of those they are, one, two or three.
macro_rules! variadic {
    ($($(#[$attribute:meta])* fn $name:ident($($argument:ident: $kind:ty),*; ...) = $then:path [$next:literal, $bytes:literal];)*) => {$(
        $(#[$attribute])*
        #[unsafe(naked)]
        #[cfg_attr(not(test), unsafe(no_mangle))]
        #[cfg_attr(test, unsafe(export_name = concat!("duffos_", stringify!($name))))]
        unsafe extern "sysv64" fn $name($($argument: $kind),*) -> core::ffi::c_int {
            core::arch::naked_asm!(
                // The record at the bottom, 24 bytes and 8 for nothing, and the registers above it. With the
                // address to return to that is a multiple of 16, as the call wants it.
                "sub rsp, 216",
                "mov [rsp + 32], rdi",
                "mov [rsp + 40], rsi",
                "mov [rsp + 48], rdx",
                "mov [rsp + 56], rcx",
                "mov [rsp + 64], r8",
                "mov [rsp + 72], r9",
                // Whoever calls says in `al` whether there are floating-point numbers at all.
                "test al, al",
                "je 2f",
                "movaps [rsp + 80], xmm0",
                "movaps [rsp + 96], xmm1",
                "movaps [rsp + 112], xmm2",
                "movaps [rsp + 128], xmm3",
                "movaps [rsp + 144], xmm4",
                "movaps [rsp + 160], xmm5",
                "movaps [rsp + 176], xmm6",
                "movaps [rsp + 192], xmm7",
                "2:",
                concat!("mov dword ptr [rsp], ", $bytes),
                "mov dword ptr [rsp + 4], 48",
                "lea rax, [rsp + 224]",
                "mov [rsp + 8], rax",
                "lea rax, [rsp + 32]",
                "mov [rsp + 16], rax",
                concat!("mov ", $next, ", rsp"),
                "call {then}",
                "add rsp, 216",
                "ret",
                then = sym $then,
            )
        }
    )*};
}
pub(crate) use variadic;

#[cfg(test)]
mod tests {
    use core::ffi::c_int;

    use super::*;

    std::thread_local! {
        static FOUND: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// Notes what it is handed: `kinds` says of each argument whether it is whole (`w`).
    unsafe extern "sysv64" fn note(kinds: *const u8, arguments: *mut VaList) -> c_int {
        for index in 0.. {
            // SAFETY: the tests say what they pass, and end it with a zero.
            let found = unsafe {
                match *kinds.add(index) {
                    0 => return index as c_int,
                    b'w' => (*arguments).word().to_string(),
                    _ => (*arguments).floating().to_string(),
                }
            };
            FOUND.with_borrow_mut(|list| list.push(found));
        }
        0
    }

    unsafe extern "sysv64" fn note_third(_: u64, _: u64, kinds: *const u8, arguments: *mut VaList) -> c_int {
        // SAFETY: the tests promise `note` what it wants.
        unsafe { note(kinds, arguments) }
    }

    variadic! {
        fn takes_one(_kinds: *const u8; ...) = note ["rsi", 8];
        fn takes_three(_one: u64, _two: u64, _kinds: *const u8; ...) = note_third ["rcx", 24];
    }

    /// What a function with any number of arguments looks like to whoever calls it.
    type One = unsafe extern "sysv64" fn(*const u8, ...) -> c_int;
    type Three = unsafe extern "sysv64" fn(u64, u64, *const u8, ...) -> c_int;

    #[test]
    fn arguments_are_found_in_registers_and_on_the_stack() {
        // SAFETY: the function takes any number of arguments behind its first one.
        let takes_one = unsafe { core::mem::transmute::<*const (), One>(takes_one as *const ()) };
        // SAFETY: and this one behind its third.
        let takes_three = unsafe { core::mem::transmute::<*const (), Three>(takes_three as *const ()) };
        let found = || FOUND.with_borrow_mut(std::mem::take);

        // SAFETY: here and below, what is passed is what the text says.
        assert_eq!(unsafe { takes_one(c"".as_ptr().cast()) }, 0);
        assert!(found().is_empty());
        assert_eq!(unsafe { takes_one(c"wfw".as_ptr().cast(), 1u64, 2.5f64, u64::MAX) }, 3);
        assert_eq!(found(), ["1", "2.5", "18446744073709551615"]);

        // More of both than there are registers: five and three whole ones are left, and eight others.
        let kinds = c"wfwfwfwfwfwfwfwfwfwf".as_ptr().cast();
        let wanted: Vec<String> = (1..=10).flat_map(|n| [n.to_string(), format!("{}", f64::from(n) + 0.5)]).collect();
        let count = unsafe {
            takes_one(
                kinds, 1u64, 1.5f64, 2u64, 2.5f64, 3u64, 3.5f64, 4u64, 4.5f64, 5u64, 5.5f64, 6u64, 6.5f64, 7u64, 7.5f64, 8u64,
                8.5f64, 9u64, 9.5f64, 10u64, 10.5f64,
            )
        };
        assert_eq!((count, found()), (20, wanted.clone()));
        let count = unsafe {
            takes_three(
                0, 0, kinds, 1u64, 1.5f64, 2u64, 2.5f64, 3u64, 3.5f64, 4u64, 4.5f64, 5u64, 5.5f64, 6u64, 6.5f64, 7u64, 7.5f64,
                8u64, 8.5f64, 9u64, 9.5f64, 10u64, 10.5f64,
            )
        };
        assert_eq!((count, found()), (20, wanted));
    }
}
