//! What a program that did not come with the system can ask of the devices on the USB: which there
//! are, and nothing else.

use duffos_sdk::abi::{Error, UsbRecord, call};
use duffos_sdk::{println, sys, usb};

use crate::{KERNEL_HIGH, refused};

/// The packet of a request for the descriptor of the device.
const A_DESCRIPTOR: u64 = 0x0012_0000_0100_0680;

/// Asks for the list, and then for everything that it must not get.
pub fn asks_for_what_it_must_not_have() -> i32 {
    let devices = match usb::list() {
        Ok(devices) => devices,
        Err(error) => {
            println!("faults: there is no list for me: {}", error.message());
            return 1;
        }
    };
    for device in &devices {
        println!("faults: device {} on port {} has interface {}", device.device, device.place, device.interface);
    }
    let kernel = KERNEL_HIGH as u64;
    let mut room = [0xAA_u8; 64];
    let at = room.as_mut_ptr() as u64;
    // SAFETY: the kernel writes 8 bytes at most, and there are more.
    let whole = unsafe { sys::ask(call::USB_LIST, [at, 8, 0, 0, 0, 0]) };
    let mut all = whole == Ok((devices.len() * size_of::<UsbRecord>()) as u64) && (devices.is_empty() || room == [0xAA; 64]);
    all &= refused("the list with something more", call::USB_LIST, [at, 8, 1, 0, 0, 0], Error::BadArgument);
    if !devices.is_empty() {
        all &= refused("the list into the kernel", call::USB_LIST, [kernel, 1 << 16, 0, 0, 0, 0], Error::BadAddress);
    }
    for device in &devices {
        let taken = [device.device.into(), device.interface.into(), 0, 0, 0, 0];
        all &= refused("an interface", call::USB_OPEN, taken, Error::NotAllowed);
    }
    // Who may have which device depends on what it is, so one that is not there comes first. The list says as much.
    all &= refused("an interface of a device that never was", call::USB_OPEN, [9999, 0, 0, 0, 0, 0], Error::NoSuchDevice);
    // What somebody else has taken has small numbers.
    for handle in [0, 1, 2, u64::MAX] {
        all &= refused("giving back what is not mine", call::USB_CLOSE, [handle, 0, 0, 0, 0, 0], Error::BadHandle);
        all &= refused("descriptors", call::USB_DESCRIPTORS, [handle, at, 64, 0, 0, 0], Error::BadHandle);
        all &= refused("another setting", call::USB_SETTING, [handle, 0, 0, 0, 0, 0], Error::BadHandle);
        all &= refused("a request", call::USB_CONTROL, [handle, A_DESCRIPTOR, at, 18, 10, 0], Error::BadHandle);
        all &= refused("reading", call::USB_TRANSFER, [handle, 0x82, at, 64, 10, 0], Error::BadHandle);
        all &= refused("the packets of a camera", call::USB_STREAM, [handle, 0x81, at, 64, 10, 0], Error::BadHandle);
    }
    println!("faults: {}", if all { "every one was refused, and I am still here." } else { "NOT EVERY ONE WAS REFUSED AS EXPECTED." });
    if all { 0 } else { 3 }
}
