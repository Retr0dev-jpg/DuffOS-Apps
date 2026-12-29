//! What the page "Firewall" says about rules, connections and what was kept out, in words.

use alloc::format;
use alloc::string::{String, ToString};

use duffos_sdk::firewall::{Connection, Here, KeptOut, Open, Place as End};
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::lang::{Moment, locale, shown, t, tf, tr, tr_name};
use duffos_sdk::net::IpAddress;
use duffos_sdk::net::words::Amount;
use duffos_sdk::permissions::Stand;
use duffos_sdk::servers::{About, Mode, Ports, Protocol, Reach, Scope, Server, port_shown};
use duffos_sdk::time;

/// What a mode is called, and what it is like.
pub fn of_mode(mode: Mode) -> (&'static str, &'static str) {
    match mode {
        Mode::Ask => (t!("You are asked about new servers"), t!("Not for the programs of DuffOS.")),
        Mode::Allowed => (t!("Only what was allowed gets out"), t!("Nobody is asked about the rest.")),
        Mode::Blocked => (t!("Nothing gets out or in"), t!("As if the cable was not there.")),
    }
}

/// The addresses of a network: "10.0.2.0/24".
pub fn addresses(here: &Here) -> String {
    here.place.map_or_else(|| format!("{}/{}", here.address, here.prefix), |place| place.shown())
}

/// What it means that a network is one at home, or public.
pub fn of_network(here: &Here) -> &'static str {
    match here {
        Here { is_home: true, .. } => tr("Others here reach what is open to them."),
        Here { is_said: true, .. } => tr("Nobody here can come in."),
        Here { place: None, .. } => tr("The router has not said which one it is."),
        _ => tr("Nobody has said that it is: it is public."),
    }
}

/// What a rule is about: a server, or who may come in.
pub fn subject(about: &About) -> String {
    match about {
        About::Out(Reach { server, .. }) => match server {
            Server::Named { name, below: true, .. } => format!("*.{name}"),
            Server::Named { name, below: false, .. } => name.to_string(),
            Server::Address(address) => address.to_string(),
            Server::Internet => String::from(tr("All of the Internet")),
            Server::Local => String::from(tr("Home network")),
        },
        About::In { from: Scope::Local, .. } => String::from(tr("Devices at home come in")),
        About::In { from: Scope::Internet, .. } => String::from(tr("Everybody comes in")),
    }
}

/// The address that a rule is about, if it is one of sixteen bytes: there is no name to know it by.
pub fn long_subject(about: &About) -> Option<String> {
    matches!(about, About::Out(Reach { server: Server::Address(IpAddress::V6(_)), .. })).then(|| subject(about))
}

/// Whether nothing says who somebody is but an address of sixteen bytes.
pub fn is_long(end: &End) -> bool {
    end.host.is_none() && matches!(end.address, Some(IpAddress::V6(_)))
}

/// Breaks what has such an address in it into a line of so many `letters` and the rest, behind a colon or before a blank.
/// Nothing of it is left out: two of them can differ in any of their digits.
pub fn broken(text: &str, letters: usize) -> (&str, &str) {
    if text.len() <= letters {
        return (text, "");
    }
    let breaks = text.char_indices().filter_map(|(at, letter)| match letter {
        ':' => Some(at + 1),
        ' ' => Some(at),
        _ => None,
    });
    let end = breaks.take_while(|end| *end <= letters).last().unwrap_or(text.len());
    (&text[..end], text[end..].trim_start())
}

/// Which ports a rule is about, and how. What a port is for is only said if there `is_room` for that.
fn ports(ports: Ports, protocol: Option<Protocol>, is_room: bool) -> String {
    let ports = match ports {
        Ports::Every => String::from(tr("all ports")),
        Ports::Web if is_room => String::from(tr("ports 80 and 443 (web)")),
        Ports::Web => String::from(tr("web")),
        Ports::Range(first, last) if first == last && is_room => tf!("port {port}", port = port_shown(first)),
        Ports::Range(first, last) if first == last => tf!("port {port}", port = first),
        Ports::Range(first, last) => tf!("ports {first}-{last}", first = first, last = last),
    };
    match protocol {
        None => ports,
        Some(Protocol::Tcp) => ports + ", TCP",
        Some(Protocol::Udp) => ports + ", UDP",
    }
}

/// What holds for it, in so many `letters` if that can be.
pub fn of_rule(about: &About, stand: Stand, letters: usize) -> String {
    let (own, protocol, at_home) = match about {
        About::Out(Reach { server, ports, protocol }) => {
            (*ports, *protocol, matches!(server, Server::Named { at_home: true, .. }))
        }
        About::In { ports, protocol, .. } => (*ports, *protocol, false),
    };
    let stand = match stand {
        Stand::NoForAll => tr("Blocked for everybody"),
        Stand::No if at_home => tr("Blocked at home"),
        Stand::No => tr("Blocked"),
        Stand::Yes | Stand::Open if at_home => tr("Allowed at home"),
        Stand::Yes | Stand::Open => tr("Allowed"),
    };
    let whole = format!("{stand}, {}", ports(own, protocol, true));
    if whole.chars().count() <= letters { whole } else { format!("{stand}, {}", ports(own, protocol, false)) }
}

/// The picture of a rule, or of a connection.
pub fn icon(has_come_in: bool, is_local: bool) -> Icon {
    match (has_come_in, is_local) {
        (true, _) => Icon::Incoming,
        (false, true) => Icon::Home,
        (false, false) => Icon::Link,
    }
}

pub fn icon_of(about: &About) -> Icon {
    match about {
        About::Out(Reach { server: Server::Local | Server::Named { at_home: true, .. }, .. }) => Icon::Home,
        About::Out(_) => Icon::Link,
        About::In { .. } => Icon::Incoming,
    }
}

/// Another computer, by its name if there is one, and its port.
fn end(end: &End) -> String {
    end.shown().unwrap_or_else(|| String::from("-"))
}

/// The other end of a connection, or the port that waits for one.
pub fn of_connection(connection: &Connection) -> String {
    match (connection.open, connection.has_come_in) {
        (Some(_), _) => tf!("Waits at port {port}", port = connection.local_port),
        (None, true) => tf!("From {address}", address = end(&connection.to)),
        (None, false) => match connection.to.shown() {
            Some(server) => server,
            // It has a port, and has not said yet where it wants to go.
            None => tf!("Port {port}", port = connection.local_port),
        },
    }
}

/// Whose a connection is, and how much has gone over it. Of a port that waits, for whom it is open.
pub fn about_connection(connection: &Connection, is_home: bool) -> String {
    let program = tr_name(&connection.name);
    let Some(Open { local, internet }) = connection.open else {
        // There is no room for both: they are among the rules of the program, for all of its connections.
        let all = Amount(connection.sent.saturating_add(connection.received));
        return tf!("{program}: {size} so far", program = program, size = shown(&all));
    };
    match (local, internet) {
        (false, false) => tf!("{program}: open to nobody", program = program),
        _ if !is_home => tf!("{program}: nobody comes in here", program = program),
        (true, false) => tf!("{program}: open at home", program = program),
        (true, true) => tf!("{program}: open to everybody", program = program),
        (false, true) => tf!("{program}: open to the Internet", program = program),
    }
}

/// Where a program was kept from, or who was kept from it.
pub fn of_kept_out(kept: &KeptOut) -> String {
    if !kept.has_come_in {
        return end(&kept.to);
    }
    // The port is the one here. Who has come has none that anybody could do something with.
    let from = End { port: 0, ..kept.to.clone() };
    tf!("From {address} to port {port}", address = end(&from), port = kept.to.port)
}

/// Which program it was, when, and how often. The name is behind that: it can be too long for the line.
pub fn about_kept_out(kept: &KeptOut) -> String {
    let program = tr_name(&kept.name);
    let last = kept.last.zip(time::now()).map(|(last, now)| {
        let last = Moment { year: last.year, month: last.month, day: last.day, hour: last.hour, minute: last.minute };
        let now = Moment { year: now.year, month: now.month, day: now.day, hour: now.hour, minute: now.minute };
        locale().when(&last, &now)
    });
    match (last, kept.times) {
        (Some(last), 0 | 1) => format!("{last}: {program}"),
        (Some(last), times) => tf!("{last}, {times} times: {program}", last = last, times = times, program = program),
        (None, times) => tf!("{times} times: {program}", times = times, program = program),
    }
}
