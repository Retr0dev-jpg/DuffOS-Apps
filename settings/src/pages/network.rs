//! The page "Network" of Settings.
//!
//! Four groups, from what the computer has to what can be set, each under
//! a heading of its own:
//!
//! * **Connection**: the state, with the speed of the cable; the adapter;
//!   its MAC address; and where a router offers IPv6, the address that the
//!   computer has made itself with it. Nothing is to be set about that one,
//!   and where there is none the line is not there.
//! * **Address**: whether a DHCP server gives the address or the user
//!   does; the address, the mask, the gateway and the name server, in two
//!   columns; the lease, with the button "Renew" beside it. With the
//!   switch off, the four values become four fields in the same places,
//!   and "Renew" becomes "Apply": nothing else on the page moves.
//! * **This computer**: its name, which the DHCP server is told, and
//!   whether the clock is set from the network.
//! * **Firewall**: whether this network is one at home, whether its devices
//!   get an answer to a ping, and the way to the page with the rules.
//!
//! What the page did, or why it could not, is said where it was done:
//! about the address beside its button, in two lines if need be, in the
//! place of the lease; about the name and the clock beside the heading
//! "This computer", and about the firewall beside that heading.
//!
//! In a window that is too low for the four groups the page scrolls, and the part
//! the keyboard comes to is brought into view.
//!
//! Like every setting, these are values of the registry, in the branch
//! `system/network` (`duffos_registry::network` names them and says how
//! they are read). The kernel reads them again a moment after a change and
//! acts at once. An address by hand is checked here before it is written,
//! with the check the kernel makes itself, so that what is wrong with it
//! is said beside the fields and nothing half-right reaches the registry.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use duffos_sdk::firewall::{self, Here};
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::color::Color;
use duffos_sdk::gui::font::{self, Weight};
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, Scrollbar, TextField, Touch};
use duffos_sdk::lang::{Plain, Said, Say, Word, english, said, shown, t, tf, tr};
use duffos_sdk::net::{self, Clock, Ipv4, Ipv6, MAX_COMPUTER_NAME, Manual, Source, State, State6, Status, Unused, Zone, mask_of, words};
use duffos_sdk::registry::network::{self as stored, Address, Network};
use duffos_sdk::registry::system::Settings;
use duffos_sdk::registry::{self, Value};
use duffos_sdk::{Error, rights, servers};

use super::firewall::{say_home, shown_of, words as rules, write as write_one};
use crate::page::{self, Page, Press};
use crate::switch;

/// How often the page looks at the network while it shows.
const REFRESH_MS: u64 = 1000;
/// Height of the heading of a group, with the line under it.
const HEADING: i32 = 22;
/// Room between the end of a group and the next heading.
const GAP: i32 = 6;
/// Height of a line of what the system says about the network.
const FACT_ROW: i32 = 19;
/// What stands on the buttons.
const RENEW: &str = t!("Renew");
const APPLY: &str = t!("Apply");
const SET: &str = t!("Set|value");
const RULES: &str = t!("Rules of the programs");
/// How many such lines the group "Connection" has, without the one for IPv6.
const FACTS: i32 = 3;
/// Where a value begins, from the left edge of the page. The text of a
/// field of the first column begins there too, so that a value and the
/// field that takes its place stand in one column.
const VALUE: i32 = 80;
/// How far inside a field its text begins (as the SDK's fields have it).
const FIELD_INSET: i32 = 8;
/// Height of a row of controls.
const ROW: i32 = 30;
/// Height of the row with the button of the address: beside the button,
/// room for two lines of text.
const ACTION_ROW: i32 = 36;
/// Room between those two lines.
const LINE_SPACE: i32 = 2;
/// Height of the row of the switch for the time, which has two lines.
const TIME_ROW: i32 = 44;
/// Height of the four groups together, without the line for IPv6.
const HEIGHT: i32 = HEADING + FACTS * FACT_ROW + GAP + HEADING + 3 * ROW + ACTION_ROW + GAP + HEADING + ROW + TIME_ROW + FIREWALL;
/// Height of the last of them: two switches, and the button.
const FIREWALL: i32 = GAP + HEADING + TIME_ROW + ROW + ACTION_ROW;
/// How far a row of a switch reaches to both sides of the page.
const EDGE: i32 = 8;
/// How far the page reaches into the empty edge of the window below it: that much, and
/// only the firewall has to be scrolled to at the size the window opens with.
const BELOW: i32 = 10;
/// Width of a field for an address: fifteen characters and the room
/// around them.
const ADDRESS_FIELD: i32 = 138;
/// Where the field of the first column begins, where the name of the
/// second column begins, and where its field does, from the left edge of
/// the page.
const COLUMNS: (i32, i32, i32) = (VALUE - FIELD_INSET, 222, 286);
/// Width of the field for the name of the computer, which begins where
/// those of the first column do.
const NAME_FIELD: i32 = 190;

/// What is said until an address was typed.
const TYPE_IT: &str = t!("Type the address and choose Apply.");

/// The group a sentence of the page is about: it is said there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum About {
    /// The address: beside "Renew" or "Apply".
    Address,
    /// The name and the clock: beside the heading "This computer".
    Computer,
    /// The firewall: beside that heading.
    Firewall,
}

/// What the page shows of the network, as words: compared to know
/// whether it has to be drawn again.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    state: String,
    adapter: String,
    mac: String,
    address: String,
    mask: String,
    gateway: String,
    dns: String,
    /// How much of the lease is left, and of how much.
    lease: String,
    /// The DHCP server it is from, if it is known: a second line.
    from: String,
    /// The line below the switch for the time.
    time: String,
}

/// The state of the network in a few words, small letter first. If there is an adapter that is
/// not used it is the reason, and `adapter` of the status is its name.
fn state_words(status: &Status) -> Said {
    let words = match status.state {
        State::Connected => t!("connected"),
        State::NoAddress if status.released => t!("no address: it was given back"),
        State::NoAddress if status.automatic => t!("no address yet: asking a DHCP server"),
        State::NoAddress => t!("no address yet"),
        State::NoCable if status.blocked => t!("blocked by the firewall"),
        State::NoCable => t!("the cable is out"),
        State::NoAdapter if status.safe_mode => t!("not started in safe mode"),
        State::NoAdapter => match status.unused {
            Some(Unused::NoDriver) => return said!("not used: {why}", why = Word(Unused::NoDriver.words())),
            Some(why) => return said!("not started: {why}", why = Word(why.words())),
            None => t!("no network adapter that DuffOS knows"),
        },
    };
    Said::of(&Word(words))
}

/// What stands in the place of the adapter where the computer has none for a cable. A
/// laptop without a socket for one is told why: it does have an adapter.
/// In safe mode nobody has looked for one. In English.
fn no_adapter(status: &Status) -> &'static str {
    if status.safe_mode {
        t!("not looked for in safe mode")
    } else if status.wifi_unused {
        t!("none: DuffOS has no driver for Wi-Fi")
    } else {
        t!("none|adapter")
    }
}

/// Paints `words` in the middle of `row`, in one line or, if they need
/// it, in two, broken at a space. What does not fit in two ends in three
/// dots.
fn paint_lines(painter: &mut Painter<'_, '_>, row: Rect, words: &str, color: Color) {
    if font::text_width(words) <= row.w {
        painter.text(row.x, text_y(row), words, color);
        return;
    }
    // The longest beginning that fits and ends before a space.
    let mut cut = None;
    for (index, letter) in words.char_indices() {
        if letter == ' ' {
            if font::text_width(&words[..index]) > row.w {
                break;
            }
            cut = Some(index);
        }
    }
    let Some(cut) = cut else {
        painter.text_fitted(row.x, text_y(row), words, row.w, color, Weight::Regular);
        return;
    };
    let line = font::CELL_H as i32;
    let top = row.y + (row.h - (2 * line + LINE_SPACE)) / 2;
    painter.text(row.x, top, &words[..cut], color);
    painter.text_fitted(row.x, top + line + LINE_SPACE, words[cut..].trim_start(), row.w, color, Weight::Regular);
}

/// What the keyboard can be on, and the pointer over, on this page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    /// The button that asks the DHCP server anew.
    Renew,
    /// The switch: a DHCP server gives the address.
    Automatic,
    Address,
    Mask,
    Gateway,
    Dns,
    /// The button that puts the address by hand to use.
    Apply,
    /// The field for the name of the computer.
    Name,
    /// The button that puts that name to use.
    SetName,
    /// The switch: the clock is set from the network.
    Time,
    /// The switch: this network is one at home.
    Home,
    /// The switch: the devices of such a network get an answer to a ping.
    Pings,
    /// The button that leads to the page of the firewall.
    Rules,
    /// The scroll bar, under the pointer.
    Bar,
}

type Place<'a> = page::Place<'a, Control>;

/// The fields, in the order of Tab.
const FIELDS: [Control; 5] = [Control::Address, Control::Mask, Control::Gateway, Control::Dns, Control::Name];

pub struct NetworkPage {
    /// The network as the system last told it.
    status: Status,
    /// The IPv6 address with which programs begin something new, if there is one. `ipconfig` shows all of them.
    six: Option<Ipv6>,
    /// The settings as the registry last had them.
    stored: Network,
    /// The network the computer is in, as the firewall sees it.
    here: Option<Here>,
    answers_pings: bool,
    /// What the switch for the address shows. It is off as soon as the
    /// user turns it off; the registry hears of it with "Apply".
    automatic: bool,
    address: TextField,
    mask: TextField,
    gateway: TextField,
    dns: TextField,
    name: TextField,
    /// What was last done here, or why it could not be done.
    said: String,
    /// That sentence is about something that is wrong.
    wrong: bool,
    /// And the group it is about, where it is said.
    about: About,
    /// The part of the window the page has.
    view: Rect,
    /// How far the page is scrolled down, in pixels.
    top: i32,
    /// What the keyboard has come to, or the user types into: it is brought into view
    /// when the page is drawn next.
    follow: Option<Control>,
    bar: Scrollbar,
    /// Where the four groups are in the window: as wide as [`Self::view`], and above it with what is
    /// scrolled away.
    content: Rect,
}

/// The address of sixteen bytes that the computer has from a router and takes for what is new.
fn address_of_six() -> Option<Ipv6> {
    net::status6().given().find(|own| own.state == State6::Used).map(|own| own.address)
}

/// The settings of the network as the registry has them now.
pub fn stored_network() -> Network {
    stored::read(|key| registry::read(key).ok().flatten()).0
}

/// What an administrator is asked for before the time comes from the network, or no longer.
pub const TIME_WISH: Word = Word(t!("Change where the time comes from"));

/// Writes values to the registry, one after the other; the first that
/// cannot be written ends it. They are for the whole computer, so an
/// administrator is asked first, if there is one to ask: `wish` says what
/// for. [`Error::Cancelled`] if he does not allow it; nothing is written then.
pub fn write(wish: &dyn Say, values: &[(&'static str, Value)]) -> Result<(), Error> {
    rights::with_administrator(wish, || {
        for (key, value) in values {
            registry::write(key, value)?;
        }
        Ok(())
    })
}

/// The line below the switch for the time from the network: where the time
/// comes from now.
pub fn time_words_of(stored: &Network, status: &Status) -> String {
    if !stored.time_from_network {
        return String::from(tr("The clock of the computer is used."));
    }
    match status.clock {
        Clock::Set {
            server,
            seconds_ago,
            zone_minutes,
        } => {
            let zone = Zone(zone_minutes);
            let ago = if seconds_ago >= 120 { seconds_ago / 60 * 60 } else { 0 };
            if ago == 0 {
                tf!("From {server} just now, zone {zone}.", server = server, zone = zone)
            } else {
                let ago = words::span_shown(ago);
                tf!("From {server} {ago} ago, zone {zone}.", server = server, ago = ago, zone = zone)
            }
        }
        Clock::Waiting if status.state == State::Connected => {
            String::from(tr("No time server has answered yet."))
        }
        _ => String::from(tr("As soon as the computer has an address.")),
    }
}

/// A sentence from words that begin with a small letter.
fn sentence(words: &str) -> String {
    let mut text = String::new();
    let mut letters = words.chars();
    if let Some(first) = letters.next() {
        text.extend(first.to_uppercase());
    }
    text.push_str(letters.as_str());
    text.push('.');
    text
}

/// The address a field holds; `Ok(None)` if the field is empty or says
/// `none`, `Err` if what it holds is no address.
fn optional(text: &str) -> Result<Option<Ipv4>, ()> {
    let text = text.trim();
    if text.is_empty() || text.eq_ignore_ascii_case(stored::NONE) {
        return Ok(None);
    }
    Ipv4::parse(text).map(Some).ok_or(())
}

impl NetworkPage {
    /// Shows what the registry has: the switch, the fields, the name.
    fn take_stored(&mut self) {
        self.automatic = !matches!(self.stored.address, Address::Manual(_));
        self.fill_fields();
        self.name.set_text(&self.stored.computer_name);
    }

    /// Fills the four fields of an address by hand: with what is set, or,
    /// where nothing is, with what the computer has now, to begin from.
    fn fill_fields(&mut self) {
        let text = |address: Option<Ipv4>| address.map(|address| address.to_string()).unwrap_or_default();
        let (address, mask, gateway, dns) = match self.stored.address {
            Address::Manual(manual) => (
                Some(manual.address),
                Some(mask_of(manual.prefix)),
                manual.gateway,
                manual.dns,
            ),
            _ => (
                self.status.address,
                self.status.address.map(|_| self.status.mask()),
                self.status.gateway,
                self.status.dns.first().copied(),
            ),
        };
        self.address.set_text(&text(address));
        self.mask.set_text(&text(mask));
        self.gateway.set_text(&text(gateway));
        self.dns.set_text(&text(dns));
    }

    /// Reads the network and its settings again. Says whether anything of
    /// what the page shows is different now. What the user is typing stays
    /// unless the settings were changed from elsewhere.
    fn look(&mut self) -> bool {
        let status = net::status();
        let stored = stored_network();
        let six = address_of_six();
        let here = shown_of(&firewall::networks().unwrap_or_default()).copied();
        let answers_pings = servers::answers_pings();
        let mut changed = here != self.here || answers_pings != self.answers_pings || six != self.six;
        (self.here, self.answers_pings, self.six) = (here, answers_pings, six);
        if stored != self.stored {
            self.stored = stored;
            self.take_stored();
            changed = true;
        }
        if status != self.status {
            // The seconds of the lease and of the clock run all the time;
            // they are shown in minutes.
            changed |= self.shown_of(&status) != self.shown_of(&self.status);
            changed |= status.state != self.status.state || status.automatic != self.status.automatic;
            self.status = status;
        }
        changed
    }

    // --- What the system says ---------------------------------------------------

    /// What the page shows of `status`, as words in the language in use.
    fn shown_of(&self, status: &Status) -> Shown {
        let none = || String::from(tr("none"));
        let text = |address: Option<Ipv4>| address.map_or_else(none, |address| address.to_string());
        let has_adapter = status.state != State::NoAdapter;
        let state = match status.state {
            State::Connected if status.link.up => format!("{} ({})", shown(&state_words(status)), shown(&status.link)),
            _ => shown(&state_words(status)).to_string(),
        };
        let servers = status.dns.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
        let (lease, from) = match (status.source, status.lease) {
            (Source::Dhcp, lease) => {
                let lease = if lease == 0 {
                    String::from(tr("without an end"))
                } else {
                    // Whole minutes, so that the line does not change every second.
                    let left = if status.lease_left >= 120 { status.lease_left / 60 * 60 } else { status.lease_left / 10 * 10 };
                    tf!("{left} left of {lease}", left = words::span_shown(left), lease = words::span_shown(lease))
                };
                (lease, status.dhcp_server.map_or(String::new(), |server| tf!("from {server}", server = server)))
            }
            (Source::Manual, _) => (String::from(tr("none: set by hand")), String::new()),
            (Source::Nobody, _) => (none(), String::new()),
        };
        Shown {
            state,
            adapter: if !status.adapter.is_empty() { status.adapter.clone() } else { String::from(tr(no_adapter(status))) },
            mac: if has_adapter { status.mac.to_string() } else { none() },
            address: text(status.address),
            mask: if status.address.is_some() { status.mask().to_string() } else { String::from(tr("none|adapter")) },
            gateway: text(status.gateway),
            dns: if servers.is_empty() { none() } else { servers },
            lease,
            from,
            time: time_words_of(&self.stored, status),
        }
    }

    /// Whether there is a DHCP server to ask anew.
    fn can_renew(&self) -> bool {
        self.status.automatic && !matches!(self.status.state, State::NoAdapter | State::NoCable)
    }

    // --- Layout ---------------------------------------------------------------

    /// The top of the heading "Address".
    fn address_heading(&self) -> i32 {
        self.content.y + HEADING + FACTS * FACT_ROW + self.row_of_six() + GAP
    }

    /// How much room the line for IPv6 takes, which is not there without such an address.
    fn row_of_six(&self) -> i32 {
        if self.six.is_some() { FACT_ROW } else { 0 }
    }

    /// Height of the four groups together.
    fn height(&self) -> i32 {
        HEIGHT + self.row_of_six()
    }

    /// The top of the row of the switch for the address.
    fn switch_top(&self) -> i32 {
        self.address_heading() + HEADING
    }

    /// The top of one of the two rows of the address: the address and the
    /// mask, then the gateway and the name server.
    fn values_top(&self, row: i32) -> i32 {
        self.switch_top() + ROW + row * ROW
    }

    /// The top of the row with the lease, or what was said, and the button.
    fn action_top(&self) -> i32 {
        self.values_top(2)
    }

    /// The top of the heading "This computer".
    fn computer_heading(&self) -> i32 {
        self.action_top() + ACTION_ROW + GAP
    }

    /// The top of the row of the name of the computer.
    fn name_top(&self) -> i32 {
        self.computer_heading() + HEADING
    }

    /// The top of the heading "Firewall".
    fn firewall_heading(&self) -> i32 {
        self.name_top() + ROW + TIME_ROW + GAP
    }

    fn rect_of(&self, control: Control) -> Rect {
        let content = self.content;
        let height = theme::CONTROL_HEIGHT;
        let field = |column: i32, row: i32| {
            let x = content.x + if column == 0 { COLUMNS.0 } else { COLUMNS.2 };
            let width = ADDRESS_FIELD.min(content.right() - x).max(40);
            Rect::new(x, self.values_top(row) + (ROW - height) / 2, width, height)
        };
        // "Renew" and "Apply" take turns at the end of the row of the lease.
        let button = |label: &'static str| {
            let width = widgets::button_width(tr(label));
            Rect::new(content.right() - width, self.action_top() + (ACTION_ROW - height) / 2, width, height)
        };
        match control {
            Control::Renew => button(RENEW),
            Control::Automatic => Rect::new(content.x - EDGE, self.switch_top(), content.w + 2 * EDGE, ROW - 2),
            Control::Address => field(0, 0),
            Control::Mask => field(1, 0),
            Control::Gateway => field(0, 1),
            Control::Dns => field(1, 1),
            Control::Apply => button(APPLY),
            Control::Name => Rect::new(
                content.x + COLUMNS.0,
                self.name_top() + (ROW - height) / 2,
                NAME_FIELD.min(content.right() - content.x - COLUMNS.0 - 92).max(40),
                height,
            ),
            Control::SetName => {
                let name = self.rect_of(Control::Name);
                Rect::new(name.right() + 8, name.y, widgets::button_width(tr(SET)), height)
            }
            Control::Time => Rect::new(content.x - EDGE, self.name_top() + ROW, content.w + 2 * EDGE, TIME_ROW - 4),
            Control::Home => Rect::new(content.x - EDGE, self.firewall_heading() + HEADING, content.w + 2 * EDGE, TIME_ROW - 4),
            Control::Pings => {
                let top = self.rect_of(Control::Home).y + TIME_ROW;
                Rect::new(content.x - EDGE, top, content.w + 2 * EDGE, ROW - 2)
            }
            Control::Rules => {
                let top = self.rect_of(Control::Pings).y + ROW + (ACTION_ROW - height) / 2;
                Rect::new(content.x, top, widgets::button_width(tr(RULES)), height)
            }
            // It stands in the empty edge of the window, and takes no room away.
            Control::Bar => Rect::new(self.view.right() + EDGE - 2, self.view.y, theme::SCROLLBAR, self.view.h),
        }
    }

    /// Scrolls the page to so many pixels from its top, as far as there is something below.
    fn scroll_to(&mut self, top: i32) {
        let height = self.height();
        self.top = top.clamp(0, (height - self.view.h).max(0));
        self.content = Rect::new(self.view.x, self.view.y - self.top, self.view.w, height);
        self.bar.set(self.rect_of(Control::Bar), height as usize, self.view.h.max(0) as usize, self.top as usize);
    }

    /// Whether it can be said of the network that it is one at home: its router has said which one it is.
    fn can_be_home(&self) -> bool {
        self.here.is_some_and(|here| here.place.is_some())
    }

    /// What can be used now, in the order of Tab: from the top down, as the
    /// page shows it.
    fn controls(&self) -> Vec<Control> {
        let mut stops = vec![Control::Automatic];
        if !self.automatic {
            stops.extend([Control::Address, Control::Mask, Control::Gateway, Control::Dns, Control::Apply]);
        } else if self.can_renew() {
            stops.push(Control::Renew);
        }
        stops.extend([Control::Name, Control::SetName, Control::Time]);
        if self.can_be_home() {
            stops.push(Control::Home);
        }
        stops.extend([Control::Pings, Control::Rules]);
        stops
    }

    // --- The fields -----------------------------------------------------------

    fn field(&self, control: Control) -> Option<&TextField> {
        match control {
            Control::Address => Some(&self.address),
            Control::Mask => Some(&self.mask),
            Control::Gateway => Some(&self.gateway),
            Control::Dns => Some(&self.dns),
            Control::Name => Some(&self.name),
            _ => None,
        }
    }

    fn field_mut(&mut self, control: Control) -> Option<&mut TextField> {
        match control {
            Control::Address => Some(&mut self.address),
            Control::Mask => Some(&mut self.mask),
            Control::Gateway => Some(&mut self.gateway),
            Control::Dns => Some(&mut self.dns),
            Control::Name => Some(&mut self.name),
            _ => None,
        }
    }

    /// Whether the control is a field to type into.
    fn is_field(control: Control) -> bool {
        FIELDS.contains(&control)
    }

    /// Tells the fields which of them has the keyboard, if any. One that
    /// the keyboard has come to with Tab has all of its text selected, so
    /// that typing replaces it.
    fn set_focus(&mut self, focus: Option<Control>, select: bool) {
        for control in FIELDS {
            let focused = focus == Some(control);
            if let Some(field) = self.field_mut(control) {
                if focused && select && !field.is_focused() {
                    field.select_all();
                }
                field.set_focused(focused);
            }
        }
    }

    // --- What can be done -------------------------------------------------------

    /// Says something about the address.
    fn say(&mut self, words: impl Into<String>) {
        self.said = words.into();
        self.wrong = false;
        self.about = About::Address;
    }

    /// Says what is wrong about the address.
    fn say_wrong(&mut self, words: impl Into<String>) {
        self.said = words.into();
        self.wrong = true;
        self.about = About::Address;
    }

    /// Says something about the name or the clock.
    fn say_computer(&mut self, words: impl Into<String>) {
        self.said = words.into();
        self.wrong = false;
        self.about = About::Computer;
    }

    /// Says what is wrong about the name or the clock.
    fn say_computer_wrong(&mut self, words: impl Into<String>) {
        self.said = words.into();
        self.wrong = true;
        self.about = About::Computer;
    }

    /// Asks the DHCP server anew. The window says so before the wait for
    /// the answer begins, which can take seconds.
    fn renew(&mut self, place: &mut Place<'_>) {
        self.say(tr("Asking a DHCP server for an address..."));
        place.redraw();
        place.draw(self);
        let asked = rights::with_administrator(&Word(t!("Ask for another address")), net::renew);
        self.look();
        match (asked, self.status.address) {
            (Ok(()), Some(address)) => match self.status.dhcp_server {
                Some(server) => self.say(tf!("The DHCP server {server} gave {address}.", server = server, address = address)),
                None => self.say(tf!("The address is {address}.", address = address)),
            },
            (Ok(()), None) => self.say(tr("A DHCP server is being asked.")),
            (Err(Error::TimedOut), _) => self.say_wrong(tr("No DHCP server answered; the network goes on asking.")),
            (Err(Error::NotAllowed), _) => {
                self.say_wrong(tr("The address is set by hand: there is no DHCP server to ask."));
            }
            (Err(Error::Interrupted | Error::Cancelled), _) => self.say(""),
            (Err(error), _) => self.say_wrong(sentence(net::describe(error))),
        }
    }

    /// Turns the switch for the address. "On" is put to use at once; "off"
    /// shows the fields, and the address is in use with "Apply".
    fn flip_automatic(&mut self) {
        if self.automatic {
            self.automatic = false;
            self.fill_fields();
            self.say(tr(TYPE_IT));
            return;
        }
        if matches!(self.stored.address, Address::Automatic) {
            // Nothing was applied by hand: the switch only goes back.
            self.automatic = true;
            self.say("");
            return;
        }
        match write(&Word(t!("Change where the address comes from")), &stored::automatic_values()) {
            Ok(()) => {
                self.look();
                self.automatic = true;
                self.say(tr("A DHCP server is asked for the address."));
            }
            Err(Error::Cancelled) => self.say(""),
            Err(error) => self.say_wrong(tf!("The setting could not be changed: {error}.", error = shown(&error))),
        }
    }

    /// Puts the address in the fields to use, if it is one.
    fn apply(&mut self) {
        let Some(address) = Ipv4::parse(self.address.text().trim()) else {
            self.say_wrong(tr("The address is not one: four numbers with points between, such as 192.168.1.50."));
            return;
        };
        let mask = match self.mask.text().trim() {
            "" => Some(stored::DEFAULT_MASK),
            text => Ipv4::parse(text),
        };
        let Some(mask) = mask else {
            self.say_wrong(tr("The mask is not one (255.255.255.0 is)."));
            return;
        };
        let Ok(gateway) = optional(&self.gateway.text()) else {
            self.say_wrong(tr("The gateway is not an address. Leave the field empty if there is none."));
            return;
        };
        let Ok(dns) = optional(&self.dns.text()) else {
            self.say_wrong(tr("The DNS server is not an address. Leave the field empty if there is none."));
            return;
        };
        let manual = match Manual::check(address, mask, gateway, dns) {
            Ok(manual) => manual,
            Err(error) => {
                self.say_wrong(sentence(&shown(&error).to_string()));
                return;
            }
        };
        if self.stored.address == Address::Manual(manual) {
            self.say(tr("This address is in use already."));
            return;
        }
        // The address itself is written last: until then the other three
        // values are those of an address that is not in use yet, or they
        // change together with it a moment later.
        let mut values = stored::manual_values(&manual);
        values.rotate_left(1);
        match write(&said!("Use the address {address}", address = Plain(address)), &values) {
            Ok(()) => {
                self.look();
                self.say(tf!("The address is set by hand: {address}.", address = address));
            }
            Err(Error::Cancelled) => self.say(""),
            Err(error) => {
                self.look();
                self.say_wrong(tf!("The setting could not be changed: {error}.", error = shown(&error)));
            }
        }
    }

    /// Gives the computer the name in the field, if it is one. (The
    /// sentences are short: they stand beside the heading "This computer".)
    fn set_name(&mut self) {
        let name = self.name.text();
        let name = name.trim();
        if name.len() > MAX_COMPUTER_NAME {
            self.say_computer_wrong(tf!("A name has {most} letters at most.", most = MAX_COMPUTER_NAME));
            return;
        }
        let Some(value) = stored::name_value(name) else {
            self.say_computer_wrong(tr("Letters, digits and - between them."));
            return;
        };
        if name == self.stored.computer_name {
            self.say_computer(tf!("It is called {name} already.", name = name));
            return;
        }
        match write(&said!("Call this computer {name}", name = Plain(name)), &[value]) {
            Ok(()) => {
                let name = String::from(name);
                self.look();
                self.say_computer(tf!("The computer is called {name} now.", name = name));
            }
            Err(Error::Cancelled) => self.say_computer(""),
            Err(error) => self.say_computer_wrong(tf!("Not changed: {error}.", error = shown(&error))),
        }
    }

    /// Turns the switch for the time from the network.
    fn flip_time(&mut self) {
        let on = !self.stored.time_from_network;
        match write(&TIME_WISH, &[stored::time_value(on)]) {
            Ok(()) => {
                self.look();
                self.say_computer("");
            }
            Err(Error::Cancelled) => self.say_computer(""),
            Err(error) => self.say_computer_wrong(tf!("Not changed: {error}.", error = shown(&error))),
        }
    }

    /// Turns one of the switches of the firewall round.
    fn flip_firewall(&mut self, control: Control) {
        let done = match self.here {
            Some(here) if control == Control::Home => say_home(&here, !here.is_home),
            _ => {
                let wish = Word(t!("Change whether pings are answered at home"));
                write_one(&wish, servers::ANSWER_PINGS, &Value::from(!self.answers_pings))
            }
        };
        self.look();
        (self.about, self.wrong) = (About::Firewall, done.is_err_and(|error| error != Error::Cancelled));
        self.said = match done {
            Err(error) if self.wrong => tf!("Not changed: {error}.", error = shown(&error)),
            _ => String::new(),
        };
    }

    // --- Painting -------------------------------------------------------------

    /// A row with a name, a line below it if there is one, and a switch at
    /// its right end.
    fn paint_switch(&self, painter: &mut Painter<'_, '_>, row: Rect, name: &str, hint: Option<&str>, on: bool, touch: Touch) {
        let room = switch::paint_knob(painter, row, on, touch);
        match hint {
            Some(hint) => {
                painter.text_fitted(row.x + 8, row.y + 3, name, room, theme::TEXT, Weight::Regular);
                painter.text_fitted(row.x + 8, row.y + 3 + 19, hint, room, theme::TEXT_MUTED, Weight::Regular);
            }
            None => {
                painter.text_fitted(row.x + 8, text_y(row), name, room, theme::TEXT, Weight::Regular);
            }
        }
    }

    /// The heading of a group at `y`, with a line under it. What was said
    /// about the group, if anything, follows the heading on its line.
    fn paint_heading(&self, painter: &mut Painter<'_, '_>, y: i32, title: &str, about: About) {
        let content = self.content;
        painter.text_fitted(content.x, y, title, content.w, theme::TEXT_MUTED, Weight::Bold);
        painter.fill(Rect::new(content.x, y + font::CELL_H as i32 + 2, content.w, 1), theme::DIVIDER);
        if about != About::Address && self.about == about && !self.said.is_empty() {
            let x = content.x + font::text_width(title) + 16;
            let color = if self.wrong { theme::DANGER } else { theme::TEXT_MUTED };
            painter.text_fitted(x, y, &self.said, content.right() - x, color, Weight::Regular);
        }
    }

    /// The four groups, wherever they are now.
    fn paint_groups(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let content = self.content;
        let touch = |control: Control| place.touch(control);
        let shown = self.shown_of(&self.status);

        // Connection.
        self.paint_heading(painter, content.y, tr("Connection"), About::Address);
        let six = self.six.map(|address| address.to_string());
        let mut facts = vec![(tr("State"), &shown.state), (tr("Adapter"), &shown.adapter), (tr("MAC"), &shown.mac)];
        facts.extend(six.as_ref().map(|address| ("IPv6", address)));
        // Why an adapter is not used may need two lines, and such an adapter has no address of its own.
        let is_unused = self.status.unused.is_some();
        let count = if is_unused { 2 } else { facts.len() };
        let room = content.w - VALUE;
        let mut y = content.y + HEADING;
        for (row, (name, value)) in facts.into_iter().take(count).enumerate() {
            painter.text(content.x, y, name, theme::TEXT_MUTED);
            if row == 0 && is_unused && font::text_width(value) > room {
                let place = Rect::new(content.x + VALUE, y, room, 2 * font::CELL_H as i32 + LINE_SPACE);
                paint_lines(painter, place, value, theme::TEXT);
                y += FACT_ROW;
            } else {
                painter.text_fitted(content.x + VALUE, y, value, room, theme::TEXT, Weight::Regular);
            }
            y += FACT_ROW;
        }

        // Address: the switch, then the four values, as words or as fields
        // in the same places.
        self.paint_heading(painter, self.address_heading(), tr("Address"), About::Address);
        self.paint_switch(
            painter,
            self.rect_of(Control::Automatic),
            tr("Address from a DHCP server"),
            None,
            self.automatic,
            touch(Control::Automatic),
        );
        let values = [
            (Control::Address, tr("Address|field"), 0, &shown.address),
            (Control::Mask, tr("Mask"), COLUMNS.1, &shown.mask),
            (Control::Gateway, tr("Gateway"), 0, &shown.gateway),
            (Control::Dns, tr("DNS"), COLUMNS.1, &shown.dns),
        ];
        for (control, name, x, value) in values {
            let rect = self.rect_of(control);
            painter.text(content.x + x, text_y(rect), name, theme::TEXT_MUTED);
            if self.automatic {
                let left = rect.x + FIELD_INSET;
                painter.text_fitted(left, text_y(rect), value, content.right() - left, theme::TEXT, Weight::Regular);
            }
        }
        if !self.automatic {
            for field in [&self.address, &self.mask, &self.gateway, &self.dns] {
                field.paint(painter);
            }
        }

        // The lease and "Renew", or "Apply"; what was said about the
        // address stands in the place of the lease.
        let button = if self.automatic {
            let rect = self.rect_of(Control::Renew);
            widgets::button(painter, rect, tr(RENEW), Look::Plain, touch(Control::Renew).disabled(!self.can_renew()));
            rect
        } else {
            let rect = self.rect_of(Control::Apply);
            widgets::button(painter, rect, tr(APPLY), Look::Primary, touch(Control::Apply));
            rect
        };
        let row = Rect::new(content.x, self.action_top(), button.x - 10 - content.x, ACTION_ROW);
        if self.about == About::Address && !self.said.is_empty() {
            let color = if self.wrong { theme::DANGER } else { theme::TEXT_MUTED };
            paint_lines(painter, row, &self.said, color);
        } else if self.automatic {
            let x = content.x + VALUE;
            let room = row.right() - x;
            let y = if shown.from.is_empty() {
                text_y(row)
            } else {
                let line = font::CELL_H as i32;
                let top = row.y + (row.h - (2 * line + LINE_SPACE)) / 2;
                painter.text_fitted(x, top + line + LINE_SPACE, &shown.from, room, theme::TEXT_MUTED, Weight::Regular);
                top
            };
            painter.text(content.x, y, tr("Lease"), theme::TEXT_MUTED);
            painter.text_fitted(x, y, &shown.lease, room, theme::TEXT, Weight::Regular);
        } else {
            let words = match self.stored.address {
                Address::Manual(_) => tr("The address is set by hand."),
                _ => tr(TYPE_IT),
            };
            painter.text_fitted(row.x, text_y(row), words, row.w, theme::TEXT_MUTED, Weight::Regular);
        }

        // This computer.
        self.paint_heading(painter, self.computer_heading(), tr("This computer"), About::Computer);
        let name = self.rect_of(Control::Name);
        painter.text(content.x, text_y(name), tr("Name"), theme::TEXT_MUTED);
        self.name.paint(painter);
        widgets::button(painter, self.rect_of(Control::SetName), tr(SET), Look::Plain, touch(Control::SetName));
        self.paint_switch(
            painter,
            self.rect_of(Control::Time),
            tr("Time from the network"),
            Some(&shown.time),
            self.stored.time_from_network,
            touch(Control::Time),
        );
        self.paint_firewall(painter, place);
    }

    fn paint_firewall(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        self.paint_heading(painter, self.firewall_heading(), tr("Firewall"), About::Firewall);
        let row = self.rect_of(Control::Home);
        match &self.here {
            Some(here) if self.can_be_home() => {
                let title = tf!("Home network ({addresses})", addresses = rules::addresses(here));
                self.paint_switch(painter, row, &title, Some(rules::of_network(here)), here.is_home, place.touch(Control::Home));
            }
            here => {
                let words = here.as_ref().map_or(tr("The computer is in no network."), rules::of_network);
                paint_lines(painter, Rect::new(self.content.x, row.y, self.content.w, row.h), words, theme::TEXT_MUTED);
            }
        }
        let pings = self.rect_of(Control::Pings);
        self.paint_switch(painter, pings, tr("Answer pings at home"), None, self.answers_pings, place.touch(Control::Pings));
        widgets::button(painter, self.rect_of(Control::Rules), tr(RULES), Look::Plain, place.touch(Control::Rules));
    }
}

impl Page for NetworkPage {
    type Part = Control;

    fn new(_: &Settings) -> Self {
        let mut page = Self {
            status: net::status(),
            six: address_of_six(),
            stored: stored_network(),
            here: None,
            answers_pings: true,
            automatic: true,
            address: TextField::new("192.168.1.50"),
            mask: TextField::new("255.255.255.0"),
            gateway: TextField::new(""),
            dns: TextField::new(""),
            name: TextField::new("duffos"),
            said: String::new(),
            wrong: false,
            about: About::Address,
            view: Rect::new(0, 0, 0, 0),
            top: 0,
            follow: None,
            bar: Scrollbar::new(true),
            content: Rect::new(0, 0, 0, 0),
        };
        page.take_stored();
        page
    }

    fn title(&self) -> &'static str {
        t!("Network")
    }

    fn icon(&self) -> Icon {
        Icon::Network
    }

    fn about(&self) -> &'static str {
        t!("The cable, the address, the name of the computer.")
    }

    fn enter(&mut self, _: &mut Place<'_>) {
        self.said.clear();
        self.wrong = false;
        // What the empty fields say is in the language in use.
        self.gateway = TextField::new(tr("none"));
        self.dns = TextField::new(tr("none"));
        self.look();
        self.take_stored();
        self.set_focus(None, false);
        (self.top, self.follow) = (0, None);
    }

    fn read(&mut self, _: &mut Place<'_>) {
        self.look();
    }

    fn every_ms(&self) -> Option<u64> {
        Some(REFRESH_MS)
    }

    fn tick(&mut self, _: &mut Place<'_>) -> bool {
        self.look()
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Control> {
        self.controls()
    }

    fn part_at(&self, _: &Place<'_>, x: i32, y: i32) -> Option<Control> {
        if self.bar.contains(x, y) {
            return Some(Control::Bar);
        }
        // What is scrolled away is not there for the pointer.
        let in_view = (self.view.y..self.view.bottom()).contains(&y);
        self.controls().into_iter().find(|&control| in_view && self.rect_of(control).contains(x, y))
    }

    /// Tells the page which part of the window it has, and the fields
    /// where they are.
    fn arrange(&mut self, place: &mut Place<'_>) {
        let area = place.area();
        self.view = Rect::new(area.x, area.y, area.w, area.h + BELOW);
        self.scroll_to(self.top);
        if let Some(control) = self.follow.take() {
            let rect = self.rect_of(control);
            // What is said about the field is in the rows below it.
            let below = (rect.bottom() + ROW).min(self.content.bottom()) - self.view.bottom();
            let above = (rect.y - HEADING - self.view.y).min(0);
            self.scroll_to(self.top + if below > 0 { below } else { above });
        }
        for control in FIELDS {
            let rect = self.rect_of(control);
            if let Some(field) = self.field_mut(control) {
                field.place(rect);
            }
        }
        // The field the keyboard is on shows it, and no other does.
        self.set_focus(place.keyboard_on(), false);
    }

    /// A field the keyboard comes to has its text selected: typing
    /// replaces it.
    fn come_to(&mut self, control: Control) {
        self.set_focus(Some(control), true);
        self.follow = Some(control);
    }

    fn is_button(&self, control: Control) -> bool {
        matches!(control, Control::Renew | Control::Apply | Control::SetName | Control::Rules)
    }

    fn act(&mut self, place: &mut Place<'_>, control: Control) {
        match control {
            Control::Renew => self.renew(place),
            Control::Automatic => self.flip_automatic(),
            Control::Address | Control::Mask | Control::Gateway | Control::Dns | Control::Apply => self.apply(),
            Control::Name | Control::SetName => self.set_name(),
            Control::Time => self.flip_time(),
            Control::Home | Control::Pings => {
                // The page as it is, should there be a question now.
                place.draw(self);
                self.flip_firewall(control);
            }
            Control::Rules => place.lead_to("Firewall", ""),
            Control::Bar => {}
        }
        // What the keyboard was on may be gone: the fields of an address
        // by hand, or the button that renews.
        if place.focus().is_some_and(|control| !self.controls().contains(&control)) {
            place.focus_on(Control::Automatic);
        }
        place.redraw();
    }

    fn key(&mut self, place: &mut Place<'_>, control: Control, key: KeyEvent) {
        self.follow = Some(control);
        match key.key {
            Key::Enter => self.act(place, control),
            Key::Character(' ') if !Self::is_field(control) => self.act(place, control),
            // Up, Down and Escape are not for a field of one line.
            Key::Up | Key::Down | Key::Escape => {}
            _ => {
                if let Some(field) = self.field_mut(control) {
                    let _ = field.key(&key);
                    place.redraw();
                }
            }
        }
    }

    fn press(&mut self, place: &mut Place<'_>, control: Control, press: Press) {
        if control == Control::Bar {
            if let Some(top) = self.bar.press(press.x, press.y) {
                self.scroll_to(top as i32);
                place.redraw();
            }
            return;
        }
        place.focus_on(control);
        match control {
            // A switch turns when the button goes down, like the switches
            // of the other pages.
            Control::Automatic | Control::Time | Control::Home | Control::Pings => self.act(place, control),
            _ if Self::is_field(control) => {
                self.set_focus(Some(control), false);
                if let Some(field) = self.field_mut(control) {
                    field.press(press.x, press.clicks, press.shift);
                }
            }
            // A button acts when it is let go.
            _ => {}
        }
    }

    /// The pointer moved with the button held: it may hold the scroll bar, or a field
    /// may be selecting text with it.
    fn drag(&mut self, place: &mut Place<'_>, x: i32, y: i32) -> bool {
        if self.bar.dragging() {
            if let Some(top) = self.bar.drag(x, y) {
                self.scroll_to(top as i32);
                place.redraw();
            }
            return true;
        }
        let mut selecting = false;
        for control in FIELDS {
            if let Some(field) = self.field_mut(control)
                && field.is_selecting()
            {
                field.drag(x);
                selecting = true;
            }
        }
        if selecting {
            place.redraw();
        }
        selecting
    }

    fn release(&mut self) {
        self.bar.release();
        for control in FIELDS {
            if let Some(field) = self.field_mut(control) {
                field.release();
            }
        }
    }

    fn wheel(&mut self, place: &mut Place<'_>, _: i32, _: i32, rows: isize) {
        let before = self.top;
        self.scroll_to(self.top + rows as i32 * ROW);
        if self.top != before {
            place.redraw();
        }
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        if !self.bar.needed() {
            self.paint_groups(painter, place);
            return;
        }
        self.bar.paint(painter, place.is_over(Control::Bar));
        // Nothing is painted over what stands above the page.
        let part = Rect::new(self.view.x - EDGE, self.view.y, self.view.w + 2 * EDGE - 2, self.view.h);
        let mut part_canvas = painter.canvas().region(part);
        self.paint_groups(&mut Painter::with_origin(&mut part_canvas, part.x, part.y), place);
    }

    /// (The words are those of the page before its groups, which the
    /// scenarios wait for.)
    fn told(&self, place: &Place<'_>) -> String {
        let status = &self.status;
        let none = || String::from("none");
        let address_words = match status.address {
            Some(address) => format!("{address}, mask {}", status.mask()),
            None => none(),
        };
        let servers = status.dns.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
        let ways = format!(
            "{}, DNS {}",
            status.gateway.map_or_else(none, |gateway| gateway.to_string()),
            if servers.is_empty() { none() } else { servers }
        );
        let adapter = if !status.adapter.is_empty() { status.adapter_words() } else { String::from(english(no_adapter(status))) };
        let address = match self.stored.address {
            Address::Automatic => String::from("from a DHCP server"),
            Address::Manual(manual) => format!(
                "by hand {}/{} gateway {} DNS {}",
                manual.address,
                manual.prefix,
                manual.gateway.map_or(String::from("none"), |gateway| gateway.to_string()),
                manual.dns.map_or(String::from("none"), |dns| dns.to_string())
            ),
            Address::Unusable => String::from("by hand, and not usable"),
        };
        let six = self.six.map_or(String::new(), |address| format!("; IPv6 {address}"));
        let mut told = format!(
            "Network: {}; adapter {adapter}; address {address_words}; gateway {ways}{six}; set {address}{}; name {}; time from the network {}",
            state_words(status),
            if !self.automatic && !matches!(self.stored.address, Address::Manual(_)) { ", fields open" } else { "" },
            self.stored.computer_name,
            if self.stored.time_from_network { "yes" } else { "no" },
        );
        if !self.said.is_empty() {
            told.push_str(if self.wrong { "; wrong: " } else { "; said: " });
            told.push_str(&self.said);
        }
        match place.focus() {
            Some(control) => told.push_str(&format!(", keyboard on Network({control:?})")),
            None => told.push_str(", keyboard on Pages"),
        }
        // What a field holds while the keyboard is on it.
        if let Some(field) = place.focus().and_then(|control| self.field(control)) {
            told.push_str(&format!(" holding \"{}\"", field.text()));
        }
        if matches!(place.focus(), Some(Control::Home | Control::Pings | Control::Rules)) {
            let kind = match &self.here {
                Some(here) => format!("{} {}", rules::addresses(here), if here.is_home { "home" } else { "public" }),
                None => none(),
            };
            told.push_str(&format!(", network {kind}, pings {}", if self.answers_pings { "answered" } else { "not answered" }));
        }
        told
    }
}
