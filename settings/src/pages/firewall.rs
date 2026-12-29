//! The page "Firewall" of Settings: which program goes where on the network, who may come in, and what was kept out.
//!
//! On top is what is done where no rule says anything, the *mode*, and whether the network the computer is in is one at home.
//! Below it is one of three lists:
//!
//! * **Programs**: those that use the network, with how much each of them has sent and received. Inside one are its
//!   rules, each with a switch, two wide switches for all of the Internet and for the network at home, and a field for
//!   another server.
//! * **Connections**: those there are now, and the ports that wait for one. Each can be ended.
//! * **Kept out**: what a program was kept from, and who was kept from a program. Each can be allowed afterwards.
//!
//! What the lists show changes by itself. The row the keyboard is on is known by what it is about, and stays marked
//! when others come and go around it.
//!
//! On a computer with accounts the rules are the user's own. With the box below them ticked they are those for
//! everybody, and an administrator is asked for. The mode and the kind of the network are always for everybody.
//!
//! How rules are kept is in `duffos_sdk::servers`. The kernel goes by them as soon as they are written: a connection that is not
//! allowed any more ends.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_sdk::firewall::{self, Connection, Here, KeptOut, Place as End, Traffic, network_name};
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::widgets::{Choice as Offer, Chooser, Dialog, TextField};
use duffos_sdk::lang::{Name as Called, Say, Word as Text, said, shown, t, tf, tr, tr_name};
use duffos_sdk::net::SocketKind;
use duffos_sdk::permissions::{Stand, Whose, Word};
use duffos_sdk::registry::system::Settings;
use duffos_sdk::registry::{self, Value};
use duffos_sdk::servers::{
    self, About, Asked, Choice, Host, MODE, Mode, NoRoom, Ports, Program, Protocol, Reach, Rule, Ruled, Rules, Said, Server, Subnet,
    stand_of,
};
use duffos_sdk::{Error, rights, test_line, users};

use crate::list::{List, Spot};
use crate::page::{self, Page, Press, activates, beside};

mod paint;
pub mod words;

/// How often the page looks at what there is.
const REFRESH_MS: u64 = 1_000;
/// Height of a row, which has two lines of text.
const TALL_ROW: i32 = 46;
/// And of one that has a line more, for an address that is too long to stand beside a button.
const HIGH_ROW: i32 = TALL_ROW + 18;
/// The page that says whether a program may use the network at all.
const PERMISSIONS: &str = t!("Permissions");

/// The two switches that every program has: they are about more than one server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wide {
    Internet,
    Home,
}

impl Wide {
    const ALL: [Wide; 2] = [Wide::Internet, Wide::Home];

    fn about(self) -> About {
        let server = if self == Wide::Internet { Server::Internet } else { Server::Local };
        About::Out(Reach { server, ports: Ports::Every, protocol: None })
    }
}

/// The three lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Programs,
    Connections,
    KeptOut,
}

impl View {
    const ALL: [View; 3] = [View::Programs, View::Connections, View::KeptOut];

    fn title(self) -> &'static str {
        match self {
            View::Programs => t!("Programs"),
            View::Connections => t!("Connections"),
            View::KeptOut => t!("Kept out"),
        }
    }
}

/// What of the page the keyboard can be on and the pointer over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The list, whatever is in it.
    List,
    /// A row of it, or its scroll bar, under the pointer.
    InList(Spot),
    /// The button in a row, under the pointer.
    InRow(usize),
    /// The names of the lists, and one of them under the pointer.
    Views,
    View(View),
    /// The button that empties the list of what was kept out.
    Clear,
    Mode,
    /// The switch that says that the network is one at home.
    Home,
    /// The button back from a program to all of them.
    Back,
    Wide(Wide),
    /// The field for another server, and what is to be done with it.
    Server,
    Allow,
    Block,
    Everybody,
}

type Place<'a> = page::Place<'a, Part>;

/// What a row is about, however many there are above it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Row {
    /// The program whose rules lie there.
    Program(String),
    Connection(u64),
    KeptOut { rules: String, to: End, kind: Option<SocketKind>, has_come_in: bool },
    Rule(About),
}

/// What changes while one looks at it.
#[derive(Default, PartialEq)]
struct Now {
    mode: Mode,
    networks: Vec<Here>,
    traffic: Vec<Traffic>,
    connections: Vec<Connection>,
    kept_out: Vec<KeptOut>,
}

impl Now {
    /// A list that the system does not give is an empty one: the next look comes soon.
    fn read() -> Self {
        let mut connections = firewall::connections().unwrap_or_default();
        // How long they last is not shown, and would have the page drawn again every second.
        connections.iter_mut().for_each(|connection| connection.seconds = 0);
        Self {
            mode: servers::mode(),
            networks: firewall::networks().unwrap_or_default(),
            traffic: firewall::programs().unwrap_or_default(),
            connections,
            kept_out: firewall::kept_out().unwrap_or_default(),
        }
    }

    fn network(&self) -> Option<&Here> {
        shown_of(&self.networks)
    }

    fn is_home(&self) -> bool {
        self.networks.iter().any(|here| here.is_home)
    }
}

pub struct Firewall {
    /// Nothing before the page was shown for the first time: it takes reading all these programs.
    programs: Option<Ruled>,
    now: Now,
    view: View,
    /// The place of the rules of the program that the page is about, if it is about one.
    inside: Option<String>,
    /// Whether the rules are those for everybody.
    for_everybody: bool,
    list: List,
    /// Which rows have an address that takes the whole width of its first line.
    high: Vec<bool>,
    server: TextField,
    /// The row in which the left button went down on a button. Another one may be there when it is let go.
    pressed: Option<Row>,
}

/// How something stands, for the automated tests.
fn stand_told(stand: Stand) -> &'static str {
    match stand {
        Stand::Open => "unsaid",
        Stand::Yes => "yes",
        Stand::No => "no",
        Stand::NoForAll => "no for everybody",
    }
}

fn protocol_of(kind: SocketKind) -> Protocol {
    if kind == SocketKind::Udp { Protocol::Udp } else { Protocol::Tcp }
}

/// Where a program was kept from, as the user would have been asked about it. `None` for what no rule can be about.
fn asked_of(kept: &KeptOut) -> Option<Asked> {
    let End { host, address, port, is_local } = &kept.to;
    let host = match host {
        Some(name) => Host::read(name)?,
        None => Host::Address((*address)?),
    };
    Some(Asked { host, address: *address, port: Some(*port).filter(|port| *port != 0), is_local: *is_local, is_for_many: false })
}

impl Firewall {
    fn all(&self) -> &[Program] {
        self.programs.as_ref().map_or(&[], Ruled::all)
    }

    /// The program that the page is about, if it is about one.
    fn chosen(&self) -> Option<&Program> {
        let place = self.inside.as_deref()?;
        self.all().iter().find(|program| program.place == place)
    }

    /// Whose rules the switches are.
    fn whose(&self) -> Whose {
        if self.for_everybody { Whose::Computer } else { Whose::User }
    }

    /// How the switch stands that is about just this. For everybody it is what the administrators have said, and for the
    /// user what it comes to for him. Where nobody has an account there is no administrator, and every no is his own.
    fn stand(&self, program: &Program, about: &About) -> Stand {
        let common = program.rules_of(Whose::Computer);
        if self.for_everybody {
            return stand_of(common, &Rules::default(), about);
        }
        match stand_of(program.rules_of(Whose::User), common, about) {
            Stand::NoForAll if !users::has_accounts() => Stand::No,
            stand => stand,
        }
    }

    /// What the rows of a program are about: its rules but for those of the wide switches. Those of the administrators are
    /// among them, for they hold for the user as well.
    fn rules(&self) -> Vec<&About> {
        let Some(program) = self.chosen() else {
            return Vec::new();
        };
        let own: &[Rule] = if self.for_everybody { &[] } else { program.rules_of(Whose::User).all() };
        let mut abouts: Vec<&About> = Vec::new();
        for rule in own.iter().chain(program.rules_of(Whose::Computer).all()) {
            let is_wide = Wide::ALL.iter().any(|wide| wide.about() == rule.about);
            if !is_wide && !abouts.contains(&&rule.about) {
                abouts.push(&rule.about);
            }
        }
        abouts
    }

    /// The lists in which something is changed that is about just this. Where nobody has an account what was agreed to at the
    /// installation is the user's own as well, and is changed where it lies.
    fn lists(&self, program: &Program, about: &About) -> Vec<Whose> {
        if self.for_everybody || users::has_accounts() {
            return vec![self.whose()];
        }
        let has_it = |whose: &Whose| program.rules_of(*whose).about(about).is_some();
        let lists: Vec<Whose> = [Whose::Computer, Whose::User].into_iter().filter(has_it).collect();
        if lists.is_empty() { vec![Whose::User] } else { lists }
    }

    /// Whether the user can take back what was said about this. A rule of an administrator he cannot.
    fn can_remove(&self, program: &Program, about: &About) -> bool {
        self.lists(program, about).iter().any(|whose| program.rules_of(*whose).about(about).is_some())
    }

    /// What the rows of the list are about, from its top down.
    fn rows(&self) -> Vec<Row> {
        if self.inside.is_some() {
            return self.rules().into_iter().cloned().map(Row::Rule).collect();
        }
        match self.view {
            View::Programs => self.all().iter().map(|program| Row::Program(program.place.clone())).collect(),
            View::Connections => self.now.connections.iter().map(|connection| Row::Connection(connection.number)).collect(),
            View::KeptOut => self.now.kept_out.iter().map(row_of).collect(),
        }
    }

    fn count(&self) -> usize {
        match (&self.inside, self.view) {
            (Some(_), _) => self.rules().len(),
            (None, View::Programs) => self.all().len(),
            (None, View::Connections) => self.now.connections.len(),
            (None, View::KeptOut) => self.now.kept_out.len(),
        }
    }

    /// Looks at everything again. Says whether anything has changed.
    fn look(&mut self) -> bool {
        let marked = self.rows().get(self.list.cursor).cloned();
        let now = Now::read();
        let is_first = self.programs.is_none();
        let programs = self.programs.get_or_insert_default();
        let is_other = is_first || programs.is_out_of_date();
        if is_other || !programs.take(&now.traffic) {
            programs.read(now.traffic.clone());
        }
        let has_changed = is_other || now != self.now;
        self.now = now;
        if self.inside.is_some() && self.chosen().is_none() {
            // It was taken off the system.
            self.show(self.view);
        } else if has_changed {
            let rows = self.rows();
            match marked.and_then(|marked| rows.iter().position(|row| *row == marked)) {
                Some(row) => self.list.follow(row),
                None => self.list.cursor = self.list.cursor.min(rows.len().saturating_sub(1)),
            }
        }
        has_changed
    }

    /// What the rules of the user and those of the administrators say now to something that was kept out.
    fn judged(&self, kept: &KeptOut, own: &Rules, common: &Rules) -> Said {
        if kept.has_come_in {
            let said = servers::judge_entrance(own, common, kept.to.port, kept.kind.map_or(Protocol::Tcp, protocol_of));
            return if kept.to.is_local { said.local } else { said.internet };
        }
        let networks: Vec<Subnet> =
            self.now.networks.iter().map(|here| Subnet { address: here.address, prefix: here.prefix }).collect();
        asked_of(kept).map_or(Said::Nothing, |asked| asked.judged(own, common, kept.kind.map(protocol_of), &networks))
    }

    /// The lists in which it is to be allowed: that of the user, and where nobody has an account also what was agreed to at
    /// the installation, if a no stands there. He has said that himself, and there is nobody else who could take it back.
    fn lists_against(&self, program: &Program, kept: &KeptOut) -> Vec<Whose> {
        let common = program.rules_of(Whose::Computer);
        if !users::has_accounts() && self.judged(kept, common, &Rules::default()) == Said::No {
            return vec![Whose::Computer, Whose::User];
        }
        vec![Whose::User]
    }

    /// Whether what was kept out gets through by the rules there are now, and by the mode.
    fn is_let_through(&self, kept: &KeptOut) -> bool {
        let Some(program) = self.programs.as_ref().map(|programs| programs.at(&kept.rules, &kept.name)) else {
            return false;
        };
        let (own, common) = (program.rules_of(Whose::User), program.rules_of(Whose::Computer));
        if program.stand(needs(kept)) != Stand::Yes {
            return false;
        }
        if kept.has_come_in {
            let protocol = kept.kind.map_or(Protocol::Tcp, protocol_of);
            let said = servers::judge_entrance(own, common, kept.to.port, protocol);
            let open = self.now.mode.decide_entrance(said, program.comes_with_the_system).unwrap_or_default();
            return self.now.is_home() && if kept.to.is_local { open.local } else { open.internet };
        }
        // What no rule can be about nobody can allow either.
        let said = self.judged(kept, own, common);
        asked_of(kept).is_some() && self.now.mode.decide(said, program.comes_with_the_system) == servers::Decision::Yes
    }

    // --- What can be done -----------------------------------------------------

    /// Shows one of the lists from its start.
    fn show(&mut self, view: View) {
        self.view = view;
        self.inside = None;
        self.for_everybody = false;
        self.list = List::with_rows_of(TALL_ROW);
    }

    fn go_into(&mut self, place: &mut Place<'_>, rules: &str) {
        self.show(View::Programs);
        self.inside = Some(String::from(rules));
        self.server.set_text("");
        place.focus_on(Part::List);
        place.redraw();
    }

    /// Goes back to all programs, to the row that this one is.
    fn go_back(&mut self, place: &mut Place<'_>) {
        let row = self.inside.as_ref().and_then(|place| self.all().iter().position(|program| program.place == *place));
        self.show(View::Programs);
        self.list.cursor = row.unwrap_or(0);
        place.focus_on(Part::List);
        place.redraw();
    }

    /// What Enter does on a row, and a click on it where there is nothing in it to be pressed by mistake.
    fn act_on_row(&mut self, place: &mut Place<'_>, row: &Row) {
        match row {
            Row::Program(rules) => self.go_into(place, rules),
            Row::Connection(number) => self.end(place, *number),
            Row::KeptOut { .. } => self.allow_kept_out(place, row),
            Row::Rule(about) => {
                let about = about.clone();
                self.flip(place, &about, None);
            }
        }
    }

    /// What the button in a row does.
    fn press_in_row(&mut self, place: &mut Place<'_>, row: &Row) {
        match row {
            Row::Rule(about) => {
                let about = about.clone();
                self.remove(place, &about);
            }
            _ => self.act_on_row(place, row),
        }
    }

    /// Whoever has said no knows why nothing happens.
    fn tell_error(&mut self, place: &mut Place<'_>, done: Result<(), Error>) {
        if let Err(error) = done
            && error != Error::Cancelled
        {
            test_line!("settings", "the firewall was not changed: {}", error.message());
            let text = tf!("That could not be changed: {error}.", error = shown(&error));
            place.tell(self, Dialog::message(tr("Firewall"), &text).warning());
        }
    }

    fn choose_mode(&mut self, place: &mut Place<'_>) {
        let icons = [Icon::Shield, Icon::Firewall, Icon::NetworkBlocked];
        let offers = Mode::ALL.into_iter().zip(icons);
        let offers = offers.map(|(mode, icon)| Offer { icon, label: String::from(tr(words::of_mode(mode).0)) }).collect();
        let now = Mode::ALL.iter().position(|mode| *mode == self.now.mode).unwrap_or(0);
        let text = tr("What is to be done where no rule says anything:");
        let chosen = place.choose(self, Chooser::new(tr("Firewall"), text, offers).selected(now).accept(tr("OK")));
        if let Some(mode) = chosen.and_then(|chosen| Mode::ALL.get(chosen)).filter(|mode| **mode != self.now.mode) {
            // The page as it is, should there be a question now.
            place.draw(self);
            let done = write(&Text(t!("Change what the firewall does")), MODE, &Value::from(mode.name()));
            self.look();
            place.redraw();
            self.tell_error(place, done);
        }
    }

    /// Says that the network is one at home, or that it is not.
    fn flip_home(&mut self, place: &mut Place<'_>) {
        if let Some(here) = self.now.network().copied() {
            place.draw(self);
            let done = say_home(&here, !here.is_home);
            self.look();
            place.redraw();
            self.tell_error(place, done);
        }
    }

    /// Changes the rules of a program in these lists, and shows what holds then. Says whether it was done.
    fn change(
        &mut self,
        place: &mut Place<'_>,
        program: &Program,
        lists: &[Whose],
        needs: Option<Word>,
        how: impl Fn(&mut Rules, &Rules) -> Result<(), NoRoom>,
    ) -> bool {
        place.draw(self);
        let name = tr_name(&program.name);
        let wish = said!("Change where {name} may go", name = Called(&program.name));
        let done = rights::with_administrator(&wish, || {
            for whose in lists {
                if servers::change(*whose, program, needs, &how)?.is_err() {
                    return Ok(false);
                }
            }
            Ok(true)
        });
        self.look();
        place.redraw();
        if done == Ok(false) {
            test_line!("settings", "no room for another rule of {}", program.name);
            let text = tr("There is no room for another rule. Remove one that is not needed any more.");
            place.tell(self, Dialog::message(name, text).warning());
        }
        self.tell_error(place, done.map(drop));
        done == Ok(true)
    }

    /// Turns the switch round that is about just this. `unsaid` is what it shows where nobody has said anything.
    fn flip(&mut self, place: &mut Place<'_>, about: &About, unsaid: Option<bool>) {
        let Some(program) = self.chosen().cloned() else {
            return;
        };
        let stand = self.stand(&program, about);
        if stand == Stand::NoForAll {
            self.tell_refused(place, &program);
            return;
        }
        let is_on = stand == Stand::Yes || stand == Stand::Open && unsaid == Some(true);
        let lists = self.lists(&program, about);
        // Whoever turns it on has said that the program may use the network.
        let needs = Rule { allows: !is_on, about: about.clone() }.needs();
        self.change(place, &program, &lists, needs, |rules, besides| rules.turn(besides, about, !is_on, unsaid));
    }

    fn tell_refused(&mut self, place: &mut Place<'_>, program: &Program) {
        let text = tr(
            "An administrator has blocked this for everybody who uses this computer. It can be changed inside the program, with the box below its rules ticked.",
        );
        place.tell(self, Dialog::message(tr_name(&program.name), text));
    }

    fn remove(&mut self, place: &mut Place<'_>, about: &About) {
        let Some(program) = self.chosen().filter(|program| self.can_remove(program, about)).cloned() else {
            return;
        };
        let lists = self.lists(&program, about);
        self.change(place, &program, &lists, None, |rules, _| {
            rules.forget(about);
            Ok(())
        });
    }

    /// Adds the server in the field.
    fn add(&mut self, place: &mut Place<'_>, allows: bool) {
        let Some(program) = self.chosen().cloned() else {
            return;
        };
        let typed = self.server.text();
        if typed.trim().is_empty() {
            place.focus_on(Part::Server);
            place.redraw();
            return;
        }
        let Some(rule) = Rule::typed(&typed, allows) else {
            test_line!("settings", "no server: {typed}");
            let text = tr("This is no server. These are:\n\napi.example.com\n*.example.com:443\n203.0.113.7:web");
            place.tell(self, Dialog::message(tr_name(&program.name), text));
            place.focus_on(Part::Server);
            return;
        };
        let lists = self.lists(&program, &rule.about);
        let is_done = self.change(place, &program, &lists, rule.needs(), |rules, _| rules.say(rule.clone()));
        if is_done {
            self.server.set_text("");
            // What was added is to be seen, and it is the last one of the user's own.
            if let Some(row) = self.rows().iter().position(|row| *row == Row::Rule(rule.about.clone())) {
                self.list.cursor = row;
                self.list.arrange(self.list.rect(), self.count());
                self.list.show_cursor();
            }
        }
    }

    fn end(&mut self, place: &mut Place<'_>, number: u64) {
        let done = match firewall::end(number) {
            // It has ended by itself.
            Err(Error::NotFound) => Ok(()),
            done => done,
        };
        self.look();
        place.redraw();
        self.tell_error(place, done);
    }

    /// Lets a program go where it was kept from, or somebody come in who was kept from it.
    fn allow_kept_out(&mut self, place: &mut Place<'_>, row: &Row) {
        let Some(kept) = self.now.kept_out.iter().find(|kept| row_of(kept) == *row).cloned() else {
            return;
        };
        if self.is_let_through(&kept) {
            return;
        }
        let Some(program) = self.programs.as_ref().map(|programs| programs.at(&kept.rules, &kept.name)) else {
            return;
        };
        let name = tr_name(&program.name);
        let needs = needs(&kept);
        if matches!(program.stand(needs), Stand::No | Stand::NoForAll) {
            let text = if kept.has_come_in {
                tf!("{name} may not let other computers connect to it at all. That is said on the page Permissions.", name = name)
            } else {
                tf!("{name} may not use the network at all. That is said on the page Permissions.", name = name)
            };
            if place.tell(self, Dialog::message(name, &text).leading_to(tr(PERMISSIONS))) == 0 {
                place.lead_to(PERMISSIONS, &program.place);
            }
            return;
        }
        let done = if kept.has_come_in {
            let choice = if kept.to.is_local { Choice::This } else { Choice::All };
            if choice == Choice::All {
                let text = tf!(
                    "Whoever wanted to come in is on the Internet. Open port {port} of {name} to everybody there?",
                    port = kept.to.port,
                    name = name
                );
                let dialog = Dialog::confirm(name, &text, &[tr("Open to everybody"), tr("Cancel")]).warning().careful();
                if place.tell(self, dialog) != 0 {
                    return;
                }
            }
            let protocol = kept.kind.map_or(Protocol::Tcp, protocol_of);
            let how = |rules: &mut Rules, _: &Rules| rules.allow_entrance(kept.to.port, protocol, choice);
            self.change(place, &program, &self.lists_against(&program, &kept), Some(needs), how)
        } else if let Some(asked) = asked_of(&kept) {
            self.change(place, &program, &self.lists_against(&program, &kept), Some(needs), |rules, _| rules.allow(&asked))
        } else {
            false
        };
        if !done || self.is_let_through(&kept) {
            return;
        }
        // It is written down, and something else is in the way.
        if self.now.mode == Mode::Blocked {
            let text = tr("That is allowed from now on. Nothing gets out or in all the same, as long as the firewall blocks everything.");
            place.tell(self, Dialog::message(name, text));
        } else if kept.has_come_in && !self.now.is_home() {
            let text = tr("That is allowed from now on. Nobody comes in all the same, as long as this network is a public one.");
            place.tell(self, Dialog::message(name, text));
        } else {
            self.tell_refused(place, &program);
        }
    }

    fn clear(&mut self, place: &mut Place<'_>) {
        let done = firewall::forget_kept_out();
        self.look();
        place.focus_on(Part::List);
        place.redraw();
        self.tell_error(place, done);
    }
}

/// Writes something of the whole computer, for which an administrator is asked.
pub fn write(wish: &dyn Say, key: &str, value: &Value) -> Result<(), Error> {
    rights::with_administrator(wish, || registry::write(key, value).map(drop))
}

/// Of the networks the computer is in the one that a page is about: one of which it can be said what it is, if there is.
pub fn shown_of(networks: &[Here]) -> Option<&Here> {
    networks.iter().find(|here| here.place.is_some()).or(networks.first())
}

/// Says whether a network is one at home, as far as it is known which one it is.
pub fn say_home(here: &Here, is_home: bool) -> Result<(), Error> {
    let Some(network) = here.place else {
        return Ok(());
    };
    let kind = if is_home { firewall::Network::Home } else { firewall::Network::Public };
    write(&Text(t!("Change whether this network is at home")), &network.key(), &Value::from(network_name(kind)))
}

/// The permission that a program needs for what it was kept from, or for others to come to it.
fn needs(kept: &KeptOut) -> Word {
    if kept.has_come_in { Word::NetworkListen } else { Word::Network }
}

fn row_of(kept: &KeptOut) -> Row {
    Row::KeptOut { rules: kept.rules.clone(), to: kept.to.clone(), kind: kept.kind, has_come_in: kept.has_come_in }
}

impl Page for Firewall {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        Self {
            programs: None,
            now: Now::default(),
            view: View::Programs,
            inside: None,
            for_everybody: false,
            list: List::with_rows_of(TALL_ROW),
            high: Vec::new(),
            server: TextField::new(""),
            pressed: None,
        }
    }

    fn title(&self) -> &'static str {
        t!("Firewall")
    }

    fn icon(&self) -> Icon {
        Icon::Firewall
    }

    fn about(&self) -> &'static str {
        t!("Where programs go on the network, and who comes in.")
    }

    fn enter(&mut self, place: &mut Place<'_>) {
        self.show(View::Programs);
        self.look();
        place.redraw();
    }

    fn come_for(&mut self, place: &mut Place<'_>, what: &str) {
        if self.all().iter().any(|program| program.place == what) {
            self.go_into(place, what);
        }
    }

    fn read(&mut self, place: &mut Place<'_>) {
        if self.programs.is_some() {
            self.look();
            place.redraw();
        }
    }

    fn every_ms(&self) -> Option<u64> {
        Some(REFRESH_MS)
    }

    fn tick(&mut self, _: &mut Place<'_>) -> bool {
        self.look()
    }

    fn arrange(&mut self, place: &mut Place<'_>) {
        // What the keyboard was on can be gone, with the network or with the program that the page was about.
        if place.focus().is_some_and(|part| !self.stops(place).contains(&part)) {
            place.focus_on(Part::List);
        }
        let (rect, count) = (self.list_rect(place.area()), self.count());
        self.list.arrange(rect, count);
        self.make_room();
        self.list.arrange(rect, count);
        self.server.set_hint(tr("Server: api.example.com"));
        self.server.place(Self::field_rect(place.area()));
        self.server.set_focused(place.keyboard_on() == Some(Part::Server));
    }

    fn stops(&self, place: &Place<'_>) -> Vec<Part> {
        let controls: Vec<Part> = self.controls(place.area()).into_iter().map(|(part, _)| part).collect();
        let has = |part: &Part| controls.contains(part);
        // The way back stands above the list, and is the last one all the same: the list is what one wants first.
        let order: &[Part] = if self.inside.is_some() {
            &[Part::Server, Part::Allow, Part::Block, Part::Everybody, Part::Wide(Wide::Internet), Part::Wide(Wide::Home), Part::Back]
        } else {
            &[Part::Clear, Part::Mode, Part::Home]
        };
        let views = self.inside.is_none().then_some(Part::Views);
        [Part::List].into_iter().chain(views).chain(order.iter().copied().filter(has)).collect()
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        if let Some((part, _)) = self.controls(place.area()).into_iter().find(|(_, rect)| rect.contains(x, y)) {
            return Some(part);
        }
        match self.list.at(x, y)? {
            Spot::Row(row) if self.button_in(row).is_some_and(|rect| rect.contains(x, y)) => Some(Part::InRow(row)),
            spot => Some(Part::InList(spot)),
        }
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        self.paint_all(painter, place);
    }

    fn told(&self, place: &Place<'_>) -> String {
        let rows = self.rows();
        let told: Vec<String> = rows.iter().map(|row| self.row_told(row)).collect();
        let marked = told.get(self.list.cursor).map_or("nothing", String::as_str);
        let what = match self.chosen() {
            Some(program) => {
                let [internet, home] = Wide::ALL.map(|wide| stand_told(self.stand(program, &wide.about())));
                let for_whom = if self.for_everybody { " for everybody" } else { "" };
                format!("{}{for_whom}: Internet {internet}, home {home}; rules", program.name)
            }
            None => {
                let network = match self.now.network() {
                    Some(here) => {
                        let kind = if here.is_home { "home" } else { "public" };
                        format!("{} {kind}{}", words::addresses(here), if here.is_said { "" } else { " (unsaid)" })
                    }
                    None => String::from("none"),
                };
                let view = match self.view {
                    View::Programs => "programs",
                    View::Connections => "connections",
                    View::KeptOut => "kept out",
                };
                format!("mode {}, network {network}; {view}", self.now.mode.name())
            }
        };
        let all = if told.is_empty() { String::from("none") } else { told.join(", ") };
        format!("Firewall: {what}: {all}; marked {marked}, keyboard on {}", place.keyboard_told())
    }

    fn is_button(&self, part: Part) -> bool {
        matches!(part, Part::InRow(_) | Part::Clear | Part::Mode | Part::Back | Part::Allow | Part::Block)
    }

    fn come_to(&mut self, part: Part) {
        if part == Part::Server {
            self.server.select_all();
        }
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        match part {
            Part::List => {
                if let Some(row) = self.rows().get(self.list.cursor) {
                    self.act_on_row(place, row);
                }
            }
            Part::InRow(row) => {
                // Another row may have come here while the button was held.
                let pressed = self.pressed.take();
                if let Some(row) = self.rows().get(row).filter(|row| pressed.as_ref() == Some(row)) {
                    self.press_in_row(place, row);
                }
            }
            Part::Clear => self.clear(place),
            Part::Mode => self.choose_mode(place),
            Part::Home => self.flip_home(place),
            Part::Back => self.go_back(place),
            Part::Wide(wide) => {
                let unsaid = self.chosen().is_some_and(|program| program.comes_with_the_system);
                self.flip(place, &wide.about(), Some(unsaid));
            }
            Part::Server | Part::Allow => self.add(place, true),
            Part::Block => self.add(place, false),
            Part::Everybody => {
                self.for_everybody = !self.for_everybody;
                self.list = List::with_rows_of(TALL_ROW);
                place.redraw();
            }
            Part::Views | Part::View(_) | Part::InList(_) => {}
        }
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        match (part, key.key) {
            (Part::Server, Key::Enter) => self.act(place, part),
            (Part::Server, Key::Escape) if !self.server.is_empty() => {
                self.server.set_text("");
                place.redraw();
            }
            (_, Key::Escape) if self.inside.is_some() => self.go_back(place),
            (Part::Server, _) => {
                self.server.key(&key);
                place.redraw();
            }
            (_, Key::Backspace) if self.inside.is_some() => self.go_back(place),
            (Part::List, Key::Left) if self.inside.is_some() => self.go_back(place),
            (Part::List, Key::Right) if self.inside.is_none() && self.view == View::Programs => self.act(place, part),
            (Part::List, Key::Delete) => {
                if let Some(row @ (Row::Rule(_) | Row::Connection(_))) = self.rows().get(self.list.cursor) {
                    self.press_in_row(place, row);
                }
            }
            (Part::List, _) if self.list.key(&key) => place.redraw(),
            (Part::Views, Key::Left | Key::Right) => {
                self.show(beside(&View::ALL, self.view, key.key == Key::Right));
                place.redraw();
            }
            _ if activates(&key) => self.act(place, part),
            _ => {}
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, press: Press) {
        match part {
            Part::InList(Spot::Row(row)) => {
                place.focus_on(Part::List);
                self.list.cursor = row;
                // A connection does not end because somebody has marked it.
                if let Some(row @ (Row::Program(_) | Row::Rule(_))) = self.rows().get(row) {
                    self.act_on_row(place, row);
                }
            }
            Part::InRow(row) => {
                place.focus_on(Part::List);
                self.list.cursor = row;
                self.pressed = self.rows().into_iter().nth(row);
            }
            Part::InList(Spot::Bar) => self.list.press_bar(press.x, press.y),
            Part::View(view) => {
                place.focus_on(Part::Views);
                self.show(view);
            }
            Part::Server => {
                place.focus_on(part);
                self.server.press(press.x, press.clicks, press.shift);
            }
            Part::Everybody | Part::Home | Part::Wide(_) => {
                place.focus_on(part);
                self.act(place, part);
            }
            _ => place.focus_on(part),
        }
    }

    fn drag(&mut self, place: &mut Place<'_>, x: i32, y: i32) -> bool {
        let is_selecting = self.server.is_selecting();
        if is_selecting {
            self.server.drag(x);
        }
        let moves = is_selecting || self.list.drag(x, y);
        if moves {
            place.redraw();
        }
        moves
    }

    fn release(&mut self) {
        self.server.release();
        self.list.release();
    }

    fn wheel(&mut self, place: &mut Place<'_>, x: i32, y: i32, rows: isize) {
        // A notch is so many rows of a list with low ones.
        if self.list.wheel(x, y, rows.signum()) {
            place.redraw();
        }
    }
}
