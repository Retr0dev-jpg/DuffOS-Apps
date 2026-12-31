# Who may do what with the programs of DuffOS

Copyright (c) 2026 Retr0dev-jpg

The programs are free software. There are two licences, and each crate names its
own in its `Cargo.toml`:

| What | Licence |
|---|---|
| The programs of the system, the libraries that only they have in common, and the tool | the GNU General Public License, version 3 and no other: [LICENSE](LICENSE) |
| What is there to be learned from and built with: the samples (`hello`, `faults`, `threads`, `copies`, `peek`, `knock`, `beep`, `curves`, `clock` and `clock-seconds`), the C library (`libc`) and the shared library `tls` | the MIT licence: [LICENSE-MIT](LICENSE-MIT) |
| `pdf/font` and `pdf/interpret`, which were taken over from others and changed | theirs, whose texts lie beside them |

In short: everybody may use the programs, copy them, change them and sell them. Whoever
hands on a changed program of the system hands on its source as well, under the same
licence. What is under the MIT licence may go into anything, also into what is
not free. There is no warranty for any of it. What counts is the text of the
licences and not this summary.

The system itself is in the repository
[DuffOS](https://github.com/Retr0dev-jpg/DuffOS), under the same two licences.

## Programs for DuffOS

A program that only uses DuffOS is no part of it: one that makes its system
calls, is built with the SDK, the C library or the shared libraries, reads and
writes its files and its registry, or talks to its other programs. Whoever
writes one chooses the licence of it, and may sell it and keep its source.

As far as the GNU General Public License would ask for more, this is an
additional permission under its section 7, by the holder of the copyright.
