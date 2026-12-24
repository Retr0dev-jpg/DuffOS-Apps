//! What a program can ask of its sounds that cannot be.

use duffos_sdk::abi::{Error, StreamState, call, sound as abi};
use duffos_sdk::{println, sys};

use crate::{KERNEL_HIGH, refused};

/// Asks for sounds, and things of sounds, that cannot be.
pub fn asks_for_the_impossible() -> i32 {
    let mut all = refused("a sound that is neither played nor recorded", call::SOUND_OPEN, [3, 0, 0, 0, 0, 0], Error::BadArgument);
    all &= refused("a sound with something more", call::SOUND_OPEN, [abi::PLAY, 1, 0, 0, 0, 0], Error::BadArgument);
    all &= refused("a sound that is not mine", call::SOUND_CLOSE, [u64::MAX, 0, 0, 0, 0, 0], Error::BadHandle);
    let sound = match sys::ask_plain(call::SOUND_OPEN, [abi::PLAY, 0, 0, 0, 0, 0]) {
        Ok(sound) => sound,
        Err(error) => {
            println!("faults: there is no sound for me: {}", error.message());
            return 1;
        }
    };
    let frames = [[0i16; 2]; 1024];
    let (at, bytes) = (frames.as_ptr() as u64, size_of_val(&frames) as u64);
    let kernel = KERNEL_HIGH as u64;
    all &= refused("playing memory of the kernel", call::SOUND_WRITE, [sound, kernel, 4096, 0, 0, 0], Error::BadAddress);
    all &= refused("playing half a frame", call::SOUND_WRITE, [sound, at, 6, 0, 0, 0], Error::BadArgument);
    all &= refused("playing more than there can be", call::SOUND_WRITE, [sound, at, u64::MAX - 3, 0, 0, 0], Error::BadAddress);
    all &= refused("its state into the kernel", call::SOUND_STATE, [sound, kernel, 32, 0, 0, 0], Error::BadAddress);
    all &= refused("a level of 101", call::SOUND_CONTROL, [sound, abi::LEVEL, 101, 0, 0, 0], Error::BadArgument);
    all &= refused("a level of 256", call::SOUND_CONTROL, [sound, abi::LEVEL, 256, 0, 0, 0], Error::BadArgument);
    all &= refused("stopping it with something more", call::SOUND_CONTROL, [sound, abi::PAUSE, 1, 0, 0, 0], Error::BadArgument);
    all &= refused("doing something with it that does not exist", call::SOUND_CONTROL, [sound, 99, 0, 0, 0, 0], Error::BadArgument);

    // Stopped, it takes what fits and no more, whoever waits.
    let mut taken = sys::ask_plain(call::SOUND_CONTROL, [sound, abi::PAUSE, 0, 0, 0, 0]).unwrap_or(0);
    // SAFETY: the kernel only reads the frames.
    while let Ok(more) = unsafe { sys::ask(call::SOUND_WRITE, [sound, at, bytes, 0, 0, 0]) } {
        taken += more;
        if taken > 1 << 20 {
            break;
        }
    }
    println!("faults: a stopped sound took {} frames.", taken / abi::FRAME_BYTES as u64);
    all &= taken == (abi::QUEUE_FRAMES * abi::FRAME_BYTES) as u64;
    all &= refused("one frame more, and waiting for it", call::SOUND_WRITE, [sound, at, 4, 50, 0, 0], Error::TimedOut);
    all &= refused("the end of a sound that is stopped", call::SOUND_CONTROL, [sound, abi::FINISH, 50, 0, 0, 0], Error::TimedOut);

    // A program that was built when the record was shorter gets as much as it knows of.
    let mut state = [0xAA_u8; size_of::<StreamState>()];
    // SAFETY: the kernel writes eight bytes at most, and there are more.
    let whole = unsafe { sys::ask(call::SOUND_STATE, [sound, state.as_mut_ptr() as u64, 8, 0, 0, 0]) };
    all &= whole == Ok(state.len() as u64) && state[..8] == [0; 8] && state[8..].iter().all(|&byte| byte == 0xAA);
    all &= sys::ask_plain(call::SOUND_CLOSE, [sound, 0, 0, 0, 0, 0]).is_ok();
    all &= refused("a sound that I have closed", call::SOUND_CONTROL, [sound, abi::GO_ON, 0, 0, 0, 0], Error::BadHandle);
    println!("faults: {}", if all { "every one was refused, and I am still here." } else { "NOT EVERY ONE WAS REFUSED AS EXPECTED." });
    if all { 0 } else { 3 }
}
