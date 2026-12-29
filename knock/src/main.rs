//! A sample DuffOS program that uses the network: it knocks at a port of a
//! machine and shows what answers.
//!
//! ```text
//! knock.app tcp <machine> <port> <words>    connects, sends the words as a
//!                                           line, shows the line that
//!                                           comes back
//! knock.app udp <machine> <port> <words>    the same with one datagram
//! knock.app listen <port> [both]            waits for a machine to
//!                                           connect, takes a line from it
//!                                           and answers it
//! knock.app guests <port> [both]            lets one machine after the other
//!                                           connect, and keeps each connection
//!                                           until the other side ends it or the
//!                                           system does, until Ctrl+C
//! knock.app letters <port> [both]           waits for datagrams, shows them and
//!                                           answers each, until Ctrl+C
//! knock.app hold <machine> <port>           connects and stays connected
//!                                           until the other side ends it,
//!                                           or Ctrl+C
//! knock.app each <port> <machine>...        connects to the port of one machine
//!                                           after the other, and says what came of
//!                                           it
//! knock.app all <machine> <port> <own port> sends each line that you type as a
//!                                           datagram and shows what answers,
//!                                           and answers whoever connects to
//!                                           the port of its own, all at the
//!                                           same time, until Ctrl+D
//! knock.app names <name>...                 shows the addresses of each name, of
//!                                           both kinds, in the order in which they
//!                                           are to be tried
//! knock.app fill <machine> <port>           sends datagrams until no more of them
//!                                           can wait to go out, and waits for
//!                                           room for the next one
//! knock.app page <address> [<file>]         fetches a page from the web and
//!                                           shows it, 64 KB at the most, or
//!                                           writes it to a file, and says how
//!                                           far it is on the way
//! knock.app two <machine> <machine>         asks two machines for the page at
//!                                           /, over two encrypted connections
//!                                           that are open at the same time,
//!                                           and says how much memory that takes
//! knock.app crash <machine> <port>          connects, and then does what
//!                                           a program may not do
//! knock.app sockets                         opens sockets until the system
//!                                           gives no more
//! knock.app random                          shows random numbers of the
//!                                           system, twice
//! knock.app time                            says what time it is in
//!                                           universal time
//! ```
//!
//! A machine is named by its address (`10.77.0.1`, `2001:db8:77::1`) or by its name
//! (`files.lab`), which the name servers of the computer are asked for. With `both` machines get in at the address
//! of sixteen bytes of this computer as well, and without it at the one of four bytes only.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::hint::black_box;

use duffos_sdk::net::{self, End, IpAddress, Tcp, Udp};
use duffos_sdk::poll::{self, FOREVER, Wait};
use duffos_sdk::time::{self, Date};
use duffos_sdk::web::{self, Connection, Options, Wire};
use duffos_sdk::{Error, env, io, mem, print, println, random};

duffos_sdk::program! {
    main: main,
    id: "knock",
    name: "Knock",
    version: env!("CARGO_PKG_VERSION"),
    // What it fetches it writes into the file that is named behind it: that takes no permission.
    asks: "network, network-listen",
}

/// How long a name server gets for its answer.
const NAME_MS: u64 = 12_000;
/// How long a machine gets to take a connection.
const CONNECT_MS: u64 = 5_000;
/// How long a machine gets for its answer.
const ANSWER_MS: u64 = 5_000;
/// How long `listen` waits for a machine to connect.
const LISTEN_MS: u64 = 60_000;
/// How many who say nothing `all` keeps waiting at a time.
const MOST_GUESTS: usize = 4;
/// How many datagrams `fill` sends at the most: then they go out as fast as they come.
const MOST_DATAGRAMS: usize = 500;
/// How long one wait of `hold` is; it waits again after each.
const HOLD_MS: u64 = 10_000;
/// How many random numbers are shown in a line.
const RANDOM_BYTES: usize = 32;
/// The longest line that is taken.
const LINE: usize = 512;
/// The longest page that is shown, and the longest that is written to a file.
const PAGE_BYTES: u64 = 64 * 1024;
const FILE_BYTES: u64 = 1024 * 1024 * 1024;
/// The port of the web where everything is encrypted.
const HTTPS: u16 = 443;
/// How often `page` says how far a file is.
const SAID_MS: u64 = 1_000;

/// The words for an error, where the words of the system would not tell
/// enough at this place.
fn words(error: Error) -> &'static str {
    match error {
        Error::TimedOut => "no answer",
        other => net::describe(other),
    }
}

/// The addresses of a machine that is named by its address or by its name, to go to this port there, in the order in
/// which they are to be tried. Says what is wrong if there is none.
fn addresses_of(machine: &str, port: u16) -> Option<Vec<IpAddress>> {
    if let Some(address) = IpAddress::parse(machine) {
        return Some(vec![address]);
    }
    match net::resolve_all(machine, port, NAME_MS) {
        Ok(addresses) if addresses.is_empty() => {
            println!("knock: {machine}: the name servers gave no address");
            None
        }
        Ok(addresses) => {
            println!("knock: {machine} is {}", list_of(&addresses));
            Some(addresses)
        }
        Err(error) => {
            println!("knock: {machine}: {}", net::describe(error));
            None
        }
    }
}

fn list_of(addresses: &[IpAddress]) -> String {
    let addresses: Vec<String> = addresses.iter().map(|address| format!("{address}")).collect();
    addresses.join(", then ")
}

/// A port from its text. Says what is wrong if it is none.
fn port_of(text: &str) -> Option<u16> {
    match text.parse::<u16>() {
        Ok(port) if port != 0 => Some(port),
        _ => {
            println!("knock: \"{text}\" is not a port (a number from 1 to 65535)");
            None
        }
    }
}

/// Where datagrams for a machine go: to the first of its addresses, for nobody says whether they arrive.
fn place_of(machine: &str, port: &str) -> Option<(IpAddress, u16)> {
    let port = port_of(port)?;
    Some((*addresses_of(machine, port)?.first()?, port))
}

/// What was received, as a line: without its end, and with what is not
/// text made visible.
fn line_of(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    String::from(text.trim_end_matches(['\r', '\n']))
}

/// Reads from a connection until a line is whole, the other side ends the
/// connection or the line would be too long.
fn read_line(connection: &mut Tcp, timeout_ms: u64) -> Result<Vec<u8>, Error> {
    let mut line = Vec::new();
    let mut piece = [0u8; 128];
    while line.len() < LINE && !line.contains(&b'\n') {
        match connection.receive(&mut piece, timeout_ms)? {
            0 => break,
            received => line.extend_from_slice(&piece[..received]),
        }
    }
    if let Some(end) = line.iter().position(|byte| *byte == b'\n') {
        line.truncate(end + 1);
    }
    Ok(line)
}

/// Connects to a port of a machine and says so.
fn connect(machine: &str, port: &str) -> Option<(Tcp, End)> {
    let port = port_of(port)?;
    let addresses = addresses_of(machine, port)?;
    match Tcp::connect_first(&addresses, port, CONNECT_MS) {
        Ok((connection, address)) => {
            let place = End(address, port);
            println!("knock: connected to {place}");
            Some((connection, place))
        }
        Err(error) => {
            // If there were several, this is why the last one did not work.
            println!("knock: {}: {}", End(*addresses.last()?, port), words(error));
            None
        }
    }
}

fn tcp(machine: &str, port: &str, said: &[&str]) -> i32 {
    let Some((mut connection, place)) = connect(machine, port) else {
        return 1;
    };
    let mut line = said.join(" ");
    line.push('\n');
    if let Err(error) = connection.send_all(line.as_bytes(), ANSWER_MS) {
        println!("knock: {place}: the line could not be sent: {}", words(error));
        return 1;
    }
    match read_line(&mut connection, ANSWER_MS) {
        Ok(answer) if answer.is_empty() => {
            println!("knock: {place} ended the connection without an answer");
            1
        }
        Ok(answer) => {
            println!("knock: {place} answered over TCP: {}", line_of(&answer));
            0
        }
        Err(error) => {
            println!("knock: {place}: {}", words(error));
            1
        }
    }
}

fn udp(machine: &str, port: &str, said: &[&str]) -> i32 {
    let Some((address, port)) = place_of(machine, port) else {
        return 1;
    };
    let place = End(address, port);
    let mut socket = match Udp::open_for_both() {
        Ok(socket) => socket,
        Err(error) => {
            println!("knock: no socket: {}", net::describe(error));
            return 1;
        }
    };
    let line = said.join(" ");
    if let Err(error) = socket.send_any(line.as_bytes(), address, port, ANSWER_MS) {
        println!("knock: {place}: the datagram could not be sent: {}", words(error));
        return 1;
    }
    let mut answer = [0u8; LINE];
    match socket.receive_any(&mut answer, ANSWER_MS) {
        Ok((received, from, from_port)) => {
            println!("knock: {} answered over UDP: {}", End(from, from_port), line_of(&answer[..received]));
            0
        }
        Err(error) => {
            println!("knock: {place}: {}", words(error));
            1
        }
    }
}

/// A socket for those who come: at an address of either kind, or at the one of four bytes only.
fn door(both: bool) -> Result<Tcp, Error> {
    if both { Tcp::open_for_both() } else { Tcp::open() }
}

fn listen(port: &str, both: bool) -> i32 {
    let Some(port) = port_of(port) else {
        return 1;
    };
    let mut socket = match door(both) {
        Ok(socket) => socket,
        Err(error) => {
            println!("knock: no socket: {}", net::describe(error));
            return 1;
        }
    };
    if let Err(error) = socket.listen(port) {
        println!("knock: port {port}: {}", net::describe(error));
        return 1;
    }
    println!("knock: listening on port {port}");
    let from = match socket.accept_any(LISTEN_MS) {
        Ok((address, port)) => End(address, port),
        Err(Error::TimedOut) => {
            println!("knock: no machine connected to port {port}");
            return 1;
        }
        Err(error) => {
            println!("knock: port {port}: {}", net::describe(error));
            return 1;
        }
    };
    println!("knock: {from} connected");
    match read_line(&mut socket, ANSWER_MS) {
        Ok(line) => {
            let heard = line_of(&line);
            println!("knock: {from} said: {heard}");
            let mut answer = String::from("knock heard: ");
            answer.push_str(&heard);
            answer.push('\n');
            if let Err(error) = socket.send_all(answer.as_bytes(), ANSWER_MS) {
                println!("knock: the answer could not be sent: {}", words(error));
                return 1;
            }
            0
        }
        Err(error) => {
            println!("knock: {from}: {}", words(error));
            1
        }
    }
}

/// Lets others in, one after the other, for as long as each of them stays.
fn guests(port: &str, both: bool) -> i32 {
    let Some(port) = port_of(port) else {
        return 1;
    };
    match let_guests_in(port, both) {
        Ok(()) => 0,
        Err(error) => {
            println!("knock: port {port}: {}", net::describe(error));
            1
        }
    }
}

fn let_guests_in(port: u16, both: bool) -> Result<(), Error> {
    let mut piece = [0u8; 128];
    loop {
        let mut door = door(both)?;
        door.listen(port)?;
        println!("knock: waiting for guests at port {port}");
        let from = loop {
            match door.accept_any(HOLD_MS) {
                Err(Error::TimedOut) => {}
                come => break come.map(|(address, port)| End(address, port))?,
            }
        };
        println!("knock: {from} connected");
        let gone = loop {
            match door.receive(&mut piece, HOLD_MS) {
                Ok(0) => break "it has ended the connection",
                Ok(count) => println!("knock: {from} said: {}", line_of(&piece[..count])),
                Err(Error::TimedOut) => {}
                Err(error) => break net::describe(error),
            }
        };
        println!("knock: {from} is gone: {gone}");
    }
}

/// Waits for datagrams that others send to a port of its own, and answers them.
fn letters(port: &str, both: bool) -> i32 {
    let Some(port) = port_of(port) else {
        return 1;
    };
    match answer_letters(port, both) {
        Ok(()) => 0,
        Err(error) => {
            println!("knock: port {port}: {}", net::describe(error));
            1
        }
    }
}

fn answer_letters(port: u16, both: bool) -> Result<(), Error> {
    let mut socket = if both { Udp::open_for_both()? } else { Udp::open()? };
    socket.bind(port)?;
    println!("knock: waiting for datagrams on port {port}");
    let mut letter = [0u8; LINE];
    loop {
        match socket.receive_any(&mut letter, HOLD_MS) {
            Ok((count, from, from_port)) => {
                let said = line_of(&letter[..count]);
                println!("knock: {} said over UDP: {said}", End(from, from_port));
                let answer = format!("knock heard: {said}");
                if let Err(error) = socket.send_any(answer.as_bytes(), from, from_port, ANSWER_MS) {
                    println!("knock: the answer could not be sent: {}", words(error));
                }
            }
            Err(Error::TimedOut) => {}
            Err(error) => return Err(error),
        }
    }
}

fn hold(machine: &str, port: &str) -> i32 {
    let Some((mut connection, place)) = connect(machine, port) else {
        return 1;
    };
    println!("knock: holding the connection (Ctrl+C ends it)");
    let mut piece = [0u8; 128];
    loop {
        match connection.receive(&mut piece, HOLD_MS) {
            Ok(0) => {
                println!("knock: {place} ended the connection");
                return 0;
            }
            Ok(received) => println!("knock: {place} said: {}", line_of(&piece[..received])),
            Err(Error::TimedOut) => {}
            Err(error) => {
                println!("knock: {place}: {}", words(error));
                return 1;
            }
        }
    }
}

/// Connects to one machine after the other, whatever comes of it.
fn each(port: &str, machines: &[&str]) -> i32 {
    for machine in machines {
        connect(machine, port);
    }
    println!("knock: that were all");
    0
}

/// Shows the addresses of names, also those of sixteen bytes.
fn names(names: &[&str]) -> i32 {
    let mut code = 0;
    for name in names {
        match net::resolve_all(name, 0, NAME_MS) {
            Ok(addresses) => println!("knock: {name} is {}", list_of(&addresses)),
            Err(error) => {
                println!("knock: {name}: {}", net::describe(error));
                code = 1;
            }
        }
    }
    code
}

/// Waits for a machine that connects, for datagrams and for what is typed, whatever comes first.
fn all(machine: &str, port: &str, own: &str) -> i32 {
    let (Some((address, port)), Some(own)) = (place_of(machine, port), port_of(own)) else {
        return 1;
    };
    match all_at_once(address, port, own) {
        Ok(()) => 0,
        Err(error) => {
            println!("knock: {}", words(error));
            1
        }
    }
}

fn all_at_once(address: IpAddress, port: u16, own: u16) -> Result<(), Error> {
    let (mut door, mut letters, input) = (Tcp::open_for_both()?, Udp::open_for_both()?, io::stdin());
    door.listen(own)?;
    letters.bind(0)?;
    println!("knock: listening on port {own}, and to you");
    let mut guests: Vec<Guest> = Vec::new();
    let mut piece = [0u8; LINE];
    loop {
        let mut things = vec![Wait::to_read(&door), Wait::to_read(&letters), Wait::to_read(&input)];
        things.extend(guests.iter().map(|guest| Wait::to_read(&guest.connection)));
        poll::wait(&mut things, FOREVER)?;
        let can_read: Vec<bool> = things.iter().map(Wait::can_read).collect();
        let (first, those_of_guests) = can_read.split_at(3);
        let mut has_said_more = those_of_guests.iter();
        guests.retain_mut(|guest| !has_said_more.next().is_some_and(|has| *has) || guest.stays());
        if first[0] {
            match door.accept_any(0) {
                Ok((address, port)) => {
                    let from = End(address, port);
                    println!("knock: {from} connected");
                    // Those who say nothing make room for those who come.
                    if guests.len() == MOST_GUESTS {
                        guests.remove(0);
                    }
                    // The next one who comes gets a socket of his own.
                    let connection = core::mem::replace(&mut door, Tcp::open_for_both()?);
                    guests.push(Guest { connection, from, said: Vec::new() });
                    door.listen(own)?;
                }
                // Gone again before anybody has opened.
                Err(Error::TimedOut) => {}
                Err(error) => return Err(error),
            }
        }
        if first[1] {
            let (count, from, from_port) = letters.receive_any(&mut piece, 0)?;
            println!("knock: {} answered over UDP: {}", End(from, from_port), line_of(&piece[..count]));
        }
        if first[2] {
            let Some(line) = input.read_line()? else {
                println!("knock: that was all");
                return Ok(());
            };
            letters.send_any(line.as_bytes(), address, port, ANSWER_MS)?;
        }
    }
}

/// Somebody who has connected and has not said a whole line yet.
struct Guest {
    connection: Tcp,
    from: End,
    said: Vec<u8>,
}

impl Guest {
    /// Takes what he says now, and answers when that is a whole line. Returns whether there is more to
    /// come.
    fn stays(&mut self) -> bool {
        let Self { connection, from, said } = self;
        let mut piece = [0u8; 128];
        let has_ended = match connection.receive(&mut piece, 0) {
            Ok(count) => {
                said.extend_from_slice(&piece[..count]);
                count == 0
            }
            Err(Error::TimedOut) => return true,
            Err(error) => {
                println!("knock: {from}: {}", words(error));
                return false;
            }
        };
        let end = said.iter().position(|byte| *byte == b'\n');
        if end.is_none() && !has_ended && said.len() < LINE {
            return true;
        }
        let heard = line_of(&said[..end.unwrap_or(said.len())]);
        println!("knock: {from} said: {heard}");
        // Whoever has nothing more to say can still listen, and is not gone for that.
        let mut room = [Wait::to_write(connection)];
        if poll::wait(&mut room, ANSWER_MS).is_ok() && room[0].has_ended() {
            println!("knock: {from} is gone and gets no answer");
            return false;
        }
        if let Err(error) = connection.send_all(format!("knock heard: {heard}\n").as_bytes(), ANSWER_MS) {
            println!("knock: the answer could not be sent: {}", words(error));
        }
        // With the socket the connection ends, in good order.
        false
    }
}

/// Sends the longest datagrams there are to a machine, best to an address that nobody has, until there is no
/// room for another one. Then waits for some.
fn fill(machine: &str, port: &str) -> i32 {
    let Some((address, port)) = place_of(machine, port) else {
        return 1;
    };
    match fill_with_datagrams(address, port) {
        Ok(()) => 0,
        Err(error) => {
            println!("knock: {}", words(error));
            1
        }
    }
}

fn fill_with_datagrams(address: IpAddress, port: u16) -> Result<(), Error> {
    let mut socket = Udp::open_for_both()?;
    let datagram = [b'.'; net::MAX_DATAGRAM];
    // The system cuts none into pieces, and those with longer addresses have less room for the rest.
    let most = if matches!(address, IpAddress::V6(_)) { net::MAX_DATAGRAM_SIX } else { net::MAX_DATAGRAM };
    let datagram = &datagram[..most];
    let mut sent = 0;
    while poll::wait(&mut [Wait::to_write(&socket)], 0)? != 0 {
        // There is room, so this does not wait.
        if let Err(error) = socket.send_any(datagram, address, port, 0) {
            println!("knock: there was to be room for datagram {}, and there is none", sent + 1);
            return Err(error);
        }
        sent += 1;
        if sent == MOST_DATAGRAMS {
            println!("knock: {sent} datagrams went out, and there is still room");
            return Ok(());
        }
    }
    println!("knock: {sent} datagrams wait to go out, and I wait for room");
    poll::wait(&mut [Wait::to_write(&socket)], FOREVER)?;
    socket.send_any(datagram, address, port, 0)?;
    println!("knock: now there was room");
    Ok(())
}

/// Fetches a page and shows it.
fn page(address: &str) -> i32 {
    match web::to_memory(address, &Options::up_to(PAGE_BYTES), &mut |_| true) {
        Ok((done, bytes)) => {
            println!("knock: {}: {} bytes", done.url, done.bytes);
            print!("{}", String::from_utf8_lossy(&bytes));
            0
        }
        Err(error) => {
            println!("knock: {error}");
            1
        }
    }
}

/// Fetches a page into a file, and goes on where an earlier attempt ended.
fn page_to_file(address: &str, file: &str) -> i32 {
    let mut said = 0;
    let done = web::to_file(address, file, &Options::up_to(FILE_BYTES), &mut |progress| {
        if progress.since_ms / SAID_MS > said {
            said = progress.since_ms / SAID_MS;
            println!("knock: {} bytes so far", progress.done);
        }
        true
    });
    match done {
        Ok(done) => {
            println!("knock: {}: {} bytes, {} of them were there before", done.url, done.bytes, done.from);
            0
        }
        Err(error) => {
            println!("knock: {error}");
            1
        }
    }
}

/// Talks to two machines at once, a piece with one and a piece with the
/// other.
fn two(machines: [&str; 2]) -> i32 {
    println!("knock: {} KB of memory before the first connection", mem::info().used / 1024);
    let mut talks = Vec::new();
    for machine in machines {
        let started_ms = time::uptime_ms();
        let mut connection = Connection::new();
        if let Err(error) = connection.open(true, machine, HTTPS, NAME_MS) {
            println!("knock: {machine}: {error}");
            return 1;
        }
        let passed_ms = time::uptime_ms() - started_ms;
        println!("knock: {machine} has shown who it is after {passed_ms} ms; {} KB of memory", mem::info().used / 1024);
        talks.push((machine, connection, Vec::new(), false));
    }
    for (machine, connection, ..) in &mut talks {
        let request = format!("GET / HTTP/1.1\r\nHost: {machine}\r\nConnection: close\r\n\r\n");
        if let Err(error) = connection.send(request.as_bytes()) {
            println!("knock: {machine}: {error}");
            return 1;
        }
    }
    let mut piece = [0u8; LINE];
    while talks.iter().any(|(.., is_over)| !is_over) {
        for (machine, connection, page, is_over) in talks.iter_mut().filter(|(.., is_over)| !is_over) {
            match connection.receive(&mut piece, ANSWER_MS) {
                Ok(0) => *is_over = true,
                Ok(count) => page.extend_from_slice(&piece[..count]),
                Err(error) => {
                    println!("knock: {machine}: {error}");
                    return 1;
                }
            }
        }
    }
    for (machine, _, page, _) in &talks {
        let status = page.split(|&byte| byte == b'\r').next().unwrap_or_default();
        println!("knock: {machine} answered with {} bytes: {}", page.len(), line_of(status));
    }
    println!("knock: {} KB of memory at the end", mem::info().used / 1024);
    0
}

fn crash(machine: &str, port: &str) -> i32 {
    let Some((_connection, _)) = connect(machine, port) else {
        return 1;
    };
    println!("knock: now I read through a null pointer, with the connection open");
    // SAFETY: none; the read is expected to end the program.
    let found = unsafe { core::ptr::read_volatile(black_box(0usize) as *const u8) };
    println!("knock: I READ {found:#x} THROUGH A NULL POINTER.");
    3
}

fn sockets() -> i32 {
    let mut open = Vec::new();
    let refused = loop {
        match Tcp::open() {
            Ok(socket) => open.push(socket),
            Err(error) => break error,
        }
        if open.len() > 64 {
            println!("knock: THE SYSTEM GAVE MORE THAN 64 SOCKETS.");
            return 3;
        }
    };
    println!(
        "knock: the system gave {} sockets and refused the next one: {}",
        open.len(),
        net::describe(refused)
    );
    if open.len() == net::MAX_SOCKETS { 0 } else { 1 }
}

/// Two lines of random numbers. A connection that nobody is to read begins
/// with some of them.
fn random_numbers() -> i32 {
    let mut both = [[0u8; RANDOM_BYTES]; 2];
    for numbers in &mut both {
        if let Err(error) = random::fill(numbers) {
            println!("knock: no random numbers: {}", error.message());
            return 1;
        }
        let digits: String = numbers.iter().map(|byte| format!("{byte:02x}")).collect();
        println!("knock: random numbers: {digits}");
    }
    if both[0] == both[1] {
        println!("knock: THE SYSTEM GAVE THE SAME NUMBERS TWICE.");
        return 3;
    }
    0
}

fn universal_time() -> i32 {
    let date = time::utc().and_then(|seconds| Some((seconds, Date::from_seconds(i64::try_from(seconds).ok()?)?)));
    match date {
        Some((seconds, date)) => {
            println!("knock: it is {date} in universal time, {seconds} seconds after the start of 1970");
            0
        }
        None => {
            println!("knock: the clock of the computer cannot be read");
            1
        }
    }
}

fn main() -> i32 {
    let arguments: Vec<&str> = env::arguments().collect();
    match arguments.as_slice() {
        ["tcp", machine, port, said @ ..] if !said.is_empty() => tcp(machine, port, said),
        ["udp", machine, port, said @ ..] if !said.is_empty() => udp(machine, port, said),
        ["listen", port] => listen(port, false),
        ["listen", port, "both"] => listen(port, true),
        ["guests", port] => guests(port, false),
        ["guests", port, "both"] => guests(port, true),
        ["letters", port] => letters(port, false),
        ["letters", port, "both"] => letters(port, true),
        ["hold", machine, port] => hold(machine, port),
        ["each", port, machines @ ..] if !machines.is_empty() => each(port, machines),
        ["all", machine, port, own] => all(machine, port, own),
        ["names", list @ ..] if !list.is_empty() => names(list),
        ["fill", machine, port] => fill(machine, port),
        ["page", address] => page(address),
        ["page", address, file] => page_to_file(address, file),
        ["two", first, second] => two([first, second]),
        ["crash", machine, port] => crash(machine, port),
        ["sockets"] => sockets(),
        ["random"] => random_numbers(),
        ["time"] => universal_time(),
        _ => {
            println!("A program that knocks at a port of a machine on the network. Start it with one of:");
            println!("  tcp <machine> <port> <words>   connect, send the words, show the answer");
            println!("  udp <machine> <port> <words>   the same with one datagram");
            println!("  listen <port> [both]           wait for a machine to connect and answer it");
            println!("  guests <port> [both]           let one after the other connect, for as long as each stays");
            println!("  letters <port> [both]          wait for datagrams and answer them");
            println!("  hold <machine> <port>          connect and stay connected");
            println!("  each <port> <machine>...       connect to one after the other");
            println!("  all <machine> <port> <own>     send what you type, and answer who connects, at once");
            println!("  names <name>...                show the addresses of names, of both kinds");
            println!("  fill <machine> <port>          send datagrams until no more can wait, and wait for room");
            println!("  page <address> [<file>]        fetch a page from the web, to show it or into a file");
            println!("  two <machine> <machine>        fetch from two at once, over encrypted connections");
            println!("  crash <machine> <port>         connect, then do what a program may not do");
            println!("  sockets                        open sockets until the system gives no more");
            println!("  random                         show random numbers of the system, twice");
            println!("  time                           say what time it is in universal time");
            println!("A machine is named by its address or by its name. With \"both\" machines get in at the IPv6 address, too.");
            if arguments.is_empty() { 0 } else { 2 }
        }
    }
}
