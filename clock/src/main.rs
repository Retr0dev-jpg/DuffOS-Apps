//! Clock: a DuffOS program that is not part of the system. It comes as a
//! package (`clock-2.2.0.duff`), and the Installer puts it into
//! `/Apps/Clock` and into the Menu.
//!
//! Four pages, listed at the left as in Settings:
//!
//! * **Clock**: the time in large digits, or on a dial, and the date. `H`
//!   changes between the 24 hours of the day and twice 12.
//! * **Alarms**: up to six alarms, each with a time, a name, the days it
//!   rings on (none: once) and how long "Snooze" puts it off.
//! * **Timer**: counts down from a length that is set, on a ring of sixty
//!   dots that empties.
//! * **Stopwatch**: counts up to the hundredth of a second, on a dial with
//!   a hand for the seconds and a small one for 30 minutes, and keeps laps:
//!   the time of each lap and the total, the fastest and the slowest marked.
//!
//! An alarm, or a timer that is over, rings: a sound that is made here
//! ([`bell`]) is played until somebody answers, together with whatever else is
//! played; the window comes to the front with a panel that blinks; and a
//! notification says it, which is still in the list above the clock of the taskbar
//! when the window was closed over it. If nobody answers, it is quiet after ten
//! minutes, and the panel stays. If nobody would hear it, because the user has turned
//! the sound off or there is no device, the window says so beforehand.
//!
//! Alarms ring while Clock runs, also while its window is put away or the screen is
//! locked. Whoever closes the window while an alarm is on is told that it does not ring
//! then. A program that is not of the system is not started by itself, so what
//! was due while Clock was closed, or the computer off, or its user signed out, is told
//! when Clock is opened again. When an alarm is due, whatever happens to the clock of
//! the computer, is in the crate `clock-alarms` beside this one, which is tested on the
//! build machine. The timer and "Snooze" go by the time the system has run, and
//! nobody can set that.
//!
//! Started with the name of a page (`clock.app Timer`), Clock opens on it. That
//! is what a click on such a notification does.
//!
//! What Clock says is in the language of the user, and its package brings those
//! texts along. The name of a page as an argument is English in every language,
//! and so are the lines for the tests.
//!
//! What Clock keeps is in its own branch of the registry, `apps/clock/`:
//! `hours` (12 or 24), `seconds` and `dial` (yes or no), `alarms`, a list
//! with one alarm in each item, `seen`, what the clock showed when the alarms
//! were last looked at, and `rings for`, after how many minutes it is quiet. It
//! goes when the program is taken off the system.
//!
//! There are two versions of it, so that one can be installed over the
//! other: 2.2.0 shows hours and minutes on the page Clock; 2.3.0, which the
//! package `clock-seconds` builds from this same file with the feature
//! `seconds`, can show the seconds too.

#![no_std]
#![no_main]

extern crate alloc;

mod bell;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use bell::{Bell, Silence, Tune};
use clock_alarms::{Alarm, Due, Keeper, MAX_NAME, Minute, Reading, SNOOZES, What};
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::color::Color;
use duffos_sdk::gui::font::{self, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Edited, Look, TextField, Touch};
use duffos_sdk::gui::window::{Media, MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{ENGLISH, Locale, Moment, english, locale, t, tf, tr};
use duffos_sdk::notify::{self, Notification};
use duffos_sdk::registry::{self, Value};
use duffos_sdk::time::{self, Date, DateTime};
use duffos_sdk::{env, println, test_line};

/// Whether this is the version that can show the seconds.
const SECONDS: bool = cfg!(feature = "seconds");
const VERSION: &str = env!("CARGO_PKG_VERSION");

duffos_sdk::program! {
    main: main,
    id: "clock",
    name: "Clock",
    version: VERSION,
    window: "640x420",
    window_min: "620x400",
    // One Clock at a time, or every alarm would ring twice.
    single: "yes",
    icon: "#2C6CB0 disc 32 32 30; #FFFFFF disc 32 32 24; #1B2733 line 32 32 32 15 4, line 32 32 43 38 4, disc 32 32 4",
    about: t!("The time, alarms, a timer, and a stopwatch with laps."),
}

/// What the program keeps in its branch of the registry.
const HOURS_KEY: &str = "apps/clock/hours";
const SECONDS_KEY: &str = "apps/clock/seconds";
const DIAL_KEY: &str = "apps/clock/dial";
const ALARMS_KEY: &str = "apps/clock/alarms";
const SEEN_KEY: &str = "apps/clock/seen";
const RINGS_KEY: &str = "apps/clock/rings for";

/// How long the program waits for something to happen before it looks at
/// the time again; and how long while the stopwatch runs in front.
const TICK_MS: u64 = 200;
const FAST_MS: u64 = 40;
/// The panel of something that rings changes its look this often.
const BLINK_MS: u64 = 500;
/// Nobody answers: it is quiet after so many minutes, if the registry does not name another
/// number, which can be this many at most.
const RINGS_MINUTES: i64 = 10;
const MOST_RINGS_MINUTES: i64 = 60;
/// What is typed or clicked so soon after something has begun to ring was meant for another
/// window, or for what this one showed before, and answers nothing.
const NOT_MEANT_MS: u64 = 1000;
/// How often it is looked whether anything would be heard.
const LISTEN_MS: u64 = 1000;
const MAX_ALARMS: usize = 6;
/// What an alarm is called that was given no name.
const NO_NAME: &str = t!("Alarm");
/// The most laps the stopwatch keeps.
const MAX_LAPS: usize = 999;
/// The longest timer: 99 hours, 59 minutes and 59 seconds.
const MAX_TIMER_MS: u64 = (99 * 3600 + 59 * 60 + 59) * 1000;
/// The lengths the page Timer offers at a click, in minutes.
const PRESETS: [u64; 6] = [1, 3, 5, 10, 15, 30];

/// The list of pages at the left, as in Settings.
const SIDEBAR: i32 = 150;
const PAGE_ROW: i32 = 34;
const MARGIN: i32 = 20;
/// Where the part of a page below its title and its sentence begins.
const TOP: i32 = 78;
const STATUS: i32 = theme::STATUS_HEIGHT;
const ALARM_ROW: i32 = 44;
/// The side of a small square button: a day of the week.
const CHIP: i32 = 28;

/// A date and a time as the languages write them.
fn moment(now: &DateTime) -> Moment {
    Moment {
        year: now.year,
        month: now.month,
        day: now.day,
        hour: now.hour,
        minute: now.minute,
    }
}

/// The same as the alarms count it.
fn minute_of(now: &DateTime) -> Minute {
    Minute::new(now.year, now.month, now.day, now.hour, now.minute)
}

/// The same with universal time, which tells the end of summer time from a clock that was set back.
/// Without it any clock that goes back was set.
fn reading_of(now: &DateTime) -> Reading {
    let universal = time::utc().and_then(|seconds| Date::from_seconds(i64::try_from(seconds).ok()?));
    Reading {
        shows: minute_of(now),
        universal: universal.map_or(minute_of(now), |date| Minute::new(date.year, date.month, date.day, date.hour, date.minute)),
    }
}

/// What says a text in a language: [`tr`] for the window, [`english`] for the
/// lines the tests read.
type Say = fn(&'static str) -> &'static str;

/// The hour as it is shown: 0 to 23, or 1 to 12.
fn shown_hour(hour: u8, twelve: bool) -> u8 {
    match (twelve, hour % 12) {
        (false, _) => hour,
        (true, 0) => 12,
        (true, hour) => hour,
    }
}

/// The time as hours and minutes: "16:05", or "4:05" counted to 12.
fn hours_and_minutes(now: &DateTime, twelve: bool) -> String {
    let hour = shown_hour(now.hour, twelve);
    if twelve {
        format!("{hour}:{:02}", now.minute)
    } else {
        format!("{hour:02}:{:02}", now.minute)
    }
}

/// The line below the time: the day, and before or after noon where the
/// hours are counted to 12.
fn date_of(now: &DateTime, twelve: bool, tr: Say, locale: &Locale) -> String {
    let date = locale.date_with_weekday(&moment(now));
    match (twelve, now.hour < 12) {
        (false, _) => date,
        (true, true) => format!("{date}  {}", tr("(before noon)")),
        (true, false) => format!("{date}  {}", tr("(after noon)")),
    }
}

/// The time a timer has left, to the second above: "4:59:59", "04:59".
fn timer_text(ms: u64) -> String {
    let seconds = ms.div_ceil(1000);
    let hours = seconds / 3600;
    if hours > 0 {
        format!("{hours}:{:02}:{:02}", seconds / 60 % 60, seconds % 60)
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

/// The time of the stopwatch: "01:23.45", or "1:02:03" past an hour.
fn watch_text(ms: u64) -> String {
    let hundredths = ms / 10;
    if ms >= 3_600_000 {
        format!(
            "{}:{:02}:{:02}",
            ms / 3_600_000,
            ms / 60_000 % 60,
            ms / 1000 % 60
        )
    } else {
        format!(
            "{:02}:{:02}.{:02}",
            hundredths / 6000,
            hundredths / 100 % 60,
            hundredths % 100
        )
    }
}

/// A length in words, for the line at the bottom: "9 h 12 min", "5 min". The
/// signs of the hour and the minute are the same in all languages.
fn minutes_words(minutes: i64) -> String {
    if minutes >= 60 {
        format!("{} h {} min", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} min")
    }
}

// --- Drawing --------------------------------------------------------------

/// Which of the seven bars of a digit are lit: top, top left, top right,
/// middle, bottom left, bottom right, bottom.
const BARS: [[bool; 7]; 10] = [
    [true, true, true, false, true, true, true],
    [false, false, true, false, false, true, false],
    [true, false, true, true, true, false, true],
    [true, false, true, true, false, true, true],
    [false, true, true, true, false, true, false],
    [true, true, false, true, false, true, true],
    [true, true, false, true, true, true, true],
    [true, false, true, false, false, true, false],
    [true, true, true, true, true, true, true],
    [true, true, true, true, false, true, true],
];

/// The width of a digit of bars `height` high, and the room between two.
fn digit_size(height: i32) -> (i32, i32) {
    (height * 3 / 5, (height / 10).max(2))
}

/// Draws one digit of bars into a box `width` wide and `height` high; the
/// middle bar alone for `None`.
fn paint_digit(
    painter: &mut Painter<'_, '_>,
    digit: Option<usize>,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    color: Color,
) {
    let bar = (width / 5).max(2);
    let half = (height - bar) / 2;
    let bars = [
        Rect::new(x, y, width, bar),
        Rect::new(x, y, bar, half + bar),
        Rect::new(x + width - bar, y, bar, half + bar),
        Rect::new(x, y + half, width, bar),
        Rect::new(x, y + half, bar, height - half),
        Rect::new(x + width - bar, y + half, bar, height - half),
        Rect::new(x, y + height - bar, width, bar),
    ];
    let lit = match digit {
        Some(digit) => BARS[digit % 10],
        None => [false, false, false, true, false, false, false],
    };
    for (rect, lit) in bars.into_iter().zip(lit) {
        if lit {
            painter.round(rect, bar / 2, color);
        }
    }
}

/// The width of digits, colons and dots `height` high.
fn digits_width(text: &str, height: i32) -> i32 {
    let (width, gap) = digit_size(height);
    let total: i32 = text
        .chars()
        .map(|character| {
            if matches!(character, ':' | '.') {
                width / 2 + gap
            } else {
                width + gap
            }
        })
        .sum();
    (total - gap).max(0)
}

/// Draws digits, colons and dots `height` high, from `x`.
fn paint_digits(
    painter: &mut Painter<'_, '_>,
    text: &str,
    x: i32,
    y: i32,
    height: i32,
    color: Color,
) {
    let (width, gap) = digit_size(height);
    let dot = (width / 5).max(2);
    let mut x = x;
    for character in text.chars() {
        match character {
            ':' | '.' => {
                let centre = x + width / 4 - dot / 2;
                if character == ':' {
                    painter.round(
                        Rect::new(centre, y + height / 3 - dot / 2, dot, dot),
                        dot / 2,
                        color,
                    );
                    painter.round(
                        Rect::new(centre, y + height * 2 / 3 - dot / 2, dot, dot),
                        dot / 2,
                        color,
                    );
                } else {
                    painter.round(
                        Rect::new(centre, y + height - dot, dot, dot),
                        dot / 2,
                        color,
                    );
                }
                x += width / 2 + gap;
            }
            _ => {
                paint_digit(
                    painter,
                    character.to_digit(10).map(|digit| digit as usize),
                    x,
                    y,
                    width,
                    height,
                    color,
                );
                x += width + gap;
            }
        }
    }
}

/// The largest height up to `most` at which digits fit into `room`.
fn digits_height(text: &str, room: i32, most: i32) -> i32 {
    let mut height = most;
    while height > 12 && digits_width(text, height) > room {
        height -= 2;
    }
    height
}

/// The sine of 0 to 90 degrees in steps of 6, in thousandths: a dial has
/// sixty steps, and this is all the angles it needs.
const SINE: [i32; 16] = [
    0, 105, 208, 309, 407, 500, 588, 669, 743, 809, 866, 914, 951, 978, 995, 1000,
];

/// The sine of `step` sixtieths of a turn, in thousandths.
fn sine(step: i32) -> i32 {
    let step = step.rem_euclid(60) as usize;
    match step {
        0..=15 => SINE[step],
        16..=30 => SINE[30 - step],
        31..=45 => -SINE[step - 30],
        _ => -SINE[60 - step],
    }
}

/// The point `radius` from a centre, `tenths` tenths of a sixtieth of a turn
/// past twelve o'clock, clockwise.
fn point(centre: (i32, i32), radius: i32, tenths: i32) -> (i32, i32) {
    let (step, part) = (tenths.div_euclid(10), tenths.rem_euclid(10));
    let between = |first: i32, second: i32| first + (second - first) * part / 10;
    let x = between(sine(step), sine(step + 1));
    let y = between(sine(step + 15), sine(step + 16));
    (centre.0 + radius * x / 1000, centre.1 - radius * y / 1000)
}

fn disc(painter: &mut Painter<'_, '_>, centre: (i32, i32), radius: i32, color: Color) {
    painter.round(
        Rect::new(centre.0 - radius, centre.1 - radius, 2 * radius, 2 * radius),
        radius,
        color,
    );
}

/// A hand of a dial, as dots from one distance from the centre to another.
fn hand(
    painter: &mut Painter<'_, '_>,
    centre: (i32, i32),
    reach: (i32, i32),
    tenths: i32,
    width: i32,
    color: Color,
) {
    let mut radius = reach.0;
    while radius <= reach.1 {
        disc(painter, point(centre, radius, tenths), width / 2, color);
        radius += (width / 4).max(1);
    }
}

/// The marks of a dial: sixty dots, every fifth one larger.
fn marks(painter: &mut Painter<'_, '_>, centre: (i32, i32), radius: i32) {
    for step in 0..60 {
        let (size, color) = if step % 5 == 0 {
            (3, theme::TEXT)
        } else {
            (1, theme::TEXT_MUTED)
        };
        disc(painter, point(centre, radius, step * 10), size, color);
    }
}

// --- What Clock keeps -------------------------------------------------------

/// What an alarm is called that has this name, or none.
fn called(name: &str, tr: Say) -> &str {
    if name.is_empty() { tr(NO_NAME) } else { name }
}

/// The days of an alarm in words.
fn days_words(days: &[bool; 7], tr: Say, locale: &Locale) -> String {
    let count = days.iter().filter(|day| **day).count();
    match count {
        0 => String::from(tr("Once")),
        7 => String::from(tr("Every day")),
        5 if !days[5] && !days[6] => String::from(tr("Monday to Friday")),
        2 if days[5] && days[6] => String::from(tr("Saturday and Sunday")),
        _ => {
            let names: Vec<&str> = (0..7)
                .filter(|day| days[*day])
                .map(|day| locale.short_day_name(day))
                .collect();
            names.join(", ")
        }
    }
}

/// The letter on the button of a day, from Monday: the first of its name.
fn day_letter(day: usize) -> String {
    let first = locale().short_day_name(day).chars().next();
    first.map(|letter| letter.to_uppercase().collect()).unwrap_or_default()
}

fn read_alarms() -> Vec<Alarm> {
    match registry::read(ALARMS_KEY) {
        Ok(Some(Value::List(items))) => items
            .iter()
            .filter_map(|item| Alarm::parse(item))
            .take(MAX_ALARMS)
            .collect(),
        _ => Vec::new(),
    }
}

/// An alarm while it is changed: the name is in its field.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Draft {
    /// Which alarm it changes; `None` for a new one.
    index: Option<usize>,
    hour: u8,
    minute: u8,
    days: [bool; 7],
    snooze: u8,
}

/// What rings.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ring {
    Alarm {
        time: String,
        /// The name the user gave it, or nothing.
        name: String,
        snooze: u8,
    },
    Timer,
}

impl Ring {
    /// What rings, for the tests.
    fn words(&self) -> String {
        match self {
            Ring::Alarm { time, name, .. } => format!("alarm {time} {}", called(name, english)),
            Ring::Timer => String::from("the timer is over"),
        }
    }

    /// What the notification says: what rings, and its name. `set` is what the
    /// timer was set to.
    fn told(&self, set: u64) -> (String, String) {
        match self {
            Ring::Alarm { time, name, .. } => (tf!("Alarm {time}", time = time), name.clone()),
            Ring::Timer => (
                String::from(tr("The timer is over")),
                tf!("It was set to {time}.", time = timer_text(set)),
            ),
        }
    }

    /// The page it belongs to.
    fn page(&self) -> Page {
        match self {
            Ring::Alarm { .. } => Page::Alarms,
            Ring::Timer => Page::Timer,
        }
    }

    fn tune(&self) -> Tune {
        match self {
            Ring::Alarm { .. } => Tune::Alarm,
            Ring::Timer => Tune::Timer,
        }
    }
}

/// Something that rings, until it is answered.
struct Ringing {
    ring: Ring,
    /// The number of the notification about it, if there is one.
    notice: Option<u32>,
    /// When it is quiet if nobody has answered, in milliseconds since the start.
    until: u64,
    /// It is quiet.
    is_over: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Clock,
    Alarms,
    Timer,
    Stopwatch,
}

const PAGES: [Page; 4] = [Page::Clock, Page::Alarms, Page::Timer, Page::Stopwatch];

impl Page {
    /// The page that is called this, in small letters or large ones.
    fn named(name: &str) -> Option<Page> {
        PAGES.into_iter().find(|page| page.title().eq_ignore_ascii_case(name))
    }

    /// What it is called as an argument, and by the tests. The window shows
    /// the name in the language of the user.
    fn title(self) -> &'static str {
        match self {
            Page::Clock => t!("Clock"),
            Page::Alarms => t!("Alarms"),
            Page::Timer => t!("Timer"),
            Page::Stopwatch => t!("Stopwatch"),
        }
    }

    fn about(self) -> &'static str {
        match self {
            Page::Clock => tr("The time of the computer, and the date."),
            Page::Alarms => tr("They ring while Clock is open, also when put away."),
            Page::Timer => tr("Counts down, and says so when the time is over."),
            Page::Stopwatch => tr("Counts up to the hundredth of a second, with laps."),
        }
    }

    /// Its picture in the list, a drawing in the colour of the text.
    fn drawing(self) -> &'static str {
        match self {
            Page::Clock => "tint ring 32 32 26 6, line 32 32 32 16 6, line 32 32 44 38 6",
            Page::Alarms => {
                "tint ring 32 35 22 6, line 32 35 32 22 6, line 8 14 18 6 6, line 56 14 46 6 6, line 18 56 14 61 5, line 46 56 50 61 5"
            }
            Page::Timer => "tint ring 32 36 22 6, block 24 4 16 6 2, line 32 36 42 26 6",
            Page::Stopwatch => {
                "tint ring 32 36 22 6, block 28 4 8 10 2, line 52 12 57 17 6, line 32 36 32 22 6"
            }
        }
    }
}

/// What can be clicked, and what Tab goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ctl {
    Hours24,
    Seconds,
    Dial,
    NewAlarm,
    Alarm(usize),
    AlarmOn(usize),
    HourUp,
    HourDown,
    MinuteUp,
    MinuteDown,
    Name,
    Day(usize),
    Snooze(u8),
    Delete,
    Cancel,
    Save,
    /// Up and down for the hours, the minutes or the seconds of the timer.
    Up(usize),
    Down(usize),
    Preset(u64),
    TimerReset,
    TimerMore,
    TimerGo,
    Lap,
    WatchGo,
    RingLater,
    RingStop,
    /// The two answers when the window is to be closed and something would not ring then.
    CloseNow,
    KeepOpen,
}

/// The seconds in an hour, a minute and a second: the units of the timer.
const UNITS: [u64; 3] = [3600, 60, 1];
const UNIT_NAMES: [&str; 3] = [t!("hours"), t!("min"), t!("sec")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Pages,
    On(Ctl),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Nothing,
    Page(Page),
    Ctl(Ctl),
}

#[derive(PartialEq, Eq)]
enum Flow {
    Go,
    End,
}

/// The timer: its length, what is left, and when it ends while it runs.
struct Timer {
    set: u64,
    left: u64,
    end: Option<u64>,
}

/// The stopwatch: the time it counted until it last stopped, since when it
/// runs, and the total at each lap.
struct Stopwatch {
    total: u64,
    since: Option<u64>,
    laps: Vec<u64>,
}

impl Stopwatch {
    fn elapsed(&self, now: u64) -> u64 {
        self.total + self.since.map_or(0, |since| now.saturating_sub(since))
    }
}

struct App {
    window: Rc<Window>,
    size: (i32, i32),
    focused: bool,
    page: Page,
    focus: Focus,
    hover: Part,
    pressed: Part,
    pictures: [Icon; 4],
    twelve: bool,
    seconds: bool,
    dial: bool,
    alarms: Vec<Alarm>,
    draft: Option<Draft>,
    name: TextField,
    /// Why the alarm that is changed cannot be saved, in English; empty if
    /// nothing is against it.
    refusal: &'static str,
    timer: Timer,
    watch: Stopwatch,
    /// What rings, the first one shown.
    rings: Vec<Ringing>,
    bell: Bell,
    /// Until when keys and the mouse answer nothing.
    not_meant_until: Option<u64>,
    /// When a key was last pressed here.
    typed: Option<u64>,
    /// Why nobody would hear it, and when that was last looked at.
    silence: Option<Silence>,
    listened: Option<u64>,
    /// The window is to be closed, and the user is asked whether he means it.
    is_closing: bool,
    /// What "Snooze" put off, and when it rings again.
    snoozed: Vec<(u64, Ring)>,
    /// Says which alarms are due; nothing until the clock was read for the first time.
    keeper: Option<Keeper>,
    /// What changes by itself on the screen, as last drawn.
    moment: String,
    /// The time and the date as the tests were last told.
    shown: String,
    told: String,
    stale: bool,
}

impl App {
    fn new(window: Rc<Window>) -> Self {
        let (width, height) = window.size();
        let pictures =
            PAGES.map(|page| Icon::from_description(page.drawing()).unwrap_or(Icon::Program));
        Self {
            window,
            size: (width as i32, height as i32),
            focused: true,
            page: Page::Clock,
            focus: Focus::Pages,
            hover: Part::Nothing,
            pressed: Part::Nothing,
            pictures,
            twelve: registry::read_number(HOURS_KEY) == Some(12),
            seconds: SECONDS && registry::read_yes_no(SECONDS_KEY) != Some(false),
            dial: registry::read_yes_no(DIAL_KEY) == Some(true),
            alarms: read_alarms(),
            draft: None,
            name: TextField::new(tr(NO_NAME)),
            refusal: "",
            timer: Timer {
                set: 5 * 60_000,
                left: 5 * 60_000,
                end: None,
            },
            watch: Stopwatch {
                total: 0,
                since: None,
                laps: Vec::new(),
            },
            rings: Vec::new(),
            bell: Bell::default(),
            not_meant_until: None,
            typed: None,
            silence: None,
            listened: None,
            is_closing: false,
            snoozed: Vec::new(),
            keeper: None,
            moment: String::new(),
            shown: String::new(),
            told: String::new(),
            stale: true,
        }
    }

    // --- Time going by ------------------------------------------------------

    /// Looks at the time: rings what is due, and says whether the window
    /// shows something else now.
    fn tick(&mut self) {
        let uptime = time::uptime_ms();
        let now = time::now();
        self.listen(uptime);
        if let Some(now) = &now {
            self.ring_alarms(reading_of(now));
            // What the tests are told about the time, as the clock always
            // told them: hours and minutes, and the date.
            let shown = format!(
                "{} on {}",
                hours_and_minutes(now, self.twelve),
                date_of(now, self.twelve, english, &ENGLISH)
            );
            if shown != self.shown {
                test_line!("clock", "shows {shown}");
                self.shown = shown;
            }
        }
        if let Some(end) = self.timer.end {
            self.timer.left = end.saturating_sub(uptime);
            if self.timer.left == 0 {
                self.timer.end = None;
                self.start_ringing(Ring::Timer);
            }
        }
        let due: Vec<Ring> = self
            .snoozed
            .iter()
            .filter(|(when, _)| *when <= uptime)
            .map(|(_, ring)| ring.clone())
            .collect();
        if !due.is_empty() {
            self.snoozed.retain(|(when, _)| *when > uptime);
            for ring in due {
                self.start_ringing(ring);
            }
        }
        self.keep_ringing(uptime);
        let moment = self.moment(now.as_ref(), uptime);
        if moment != self.moment {
            self.moment = moment;
            self.stale = true;
        }
    }

    /// Everything on the screen that changes by itself, as a text.
    fn moment(&self, now: Option<&DateTime>, uptime: u64) -> String {
        let time = now.map_or(String::new(), |now| {
            format!("{:?}", (now.hour, now.minute, now.second, now.day))
        });
        let watch = if self.page == Page::Stopwatch {
            self.watch.elapsed(uptime) / 10
        } else {
            0
        };
        let blink = if self.is_loud() { uptime / BLINK_MS % 2 } else { 0 };
        format!("{time} {} {watch} {blink}", self.timer.left.div_ceil(1000))
    }

    /// Rings the alarms that are due now, and tells of those that were due when
    /// nobody could ring them.
    fn ring_alarms(&mut self, now: Reading) {
        let was_closed = self.keeper.is_none();
        let due = match &mut self.keeper {
            Some(keeper) => keeper.look(now, &mut self.alarms),
            None => {
                let seen = registry::read_text(SEEN_KEY).and_then(|seen| Minute::parse(&seen));
                let (keeper, due) = Keeper::open(now, seen, &mut self.alarms);
                self.keeper = Some(keeper);
                due
            }
        };
        if due.is_empty() {
            return;
        }
        // One that rings once is off now.
        self.keep_alarms();
        for due in due.iter().filter(|due| due.what == What::Rings) {
            let alarm = &self.alarms[due.index];
            self.start_ringing(Ring::Alarm {
                time: alarm.time(),
                name: alarm.name.clone(),
                snooze: alarm.snooze,
            });
        }
        self.tell_of_missed(&due, was_closed);
    }

    /// Tells the user of the alarms that did not ring, and why.
    fn tell_of_missed(&self, due: &[Due], was_closed: bool) {
        let missed: Vec<(&Due, &Alarm)> = due
            .iter()
            .filter(|due| due.what == What::Missed)
            .map(|due| (due, &self.alarms[due.index]))
            .collect();
        if missed.is_empty() {
            return;
        }
        for (due, alarm) in &missed {
            test_line!("clock", "did not ring: {} {}", due.at, called(&alarm.name, english));
        }
        let list: Vec<String> = missed
            .iter()
            .map(|(due, alarm)| {
                let day = locale().short_day_name(due.at.weekday());
                String::from(format!("{day} {} {}", alarm.time(), alarm.name).trim_end())
            })
            .collect();
        let list = list.join(", ");
        let title = if missed.len() == 1 { tr("An alarm did not ring") } else { tr("Some alarms did not ring") };
        let text = if was_closed {
            tf!("{alarms}. Clock was not open then.", alarms = list)
        } else {
            tf!("{alarms}. The clock of the computer went past that time.", alarms = list)
        };
        let told = notify::show(&Notification {
            title,
            text: &text,
            kind: notify::Kind::Warning,
            argument: Some(Page::Alarms.title()),
        });
        if let Err(error) = told {
            test_line!("clock", "no notification: {}", error.message());
        }
    }

    fn start_ringing(&mut self, ring: Ring) {
        test_line!(
            "clock",
            "rings: {}; the window comes to the front",
            ring.words()
        );
        let now = time::uptime_ms();
        // Somebody may be at work in another window, or type the name of an alarm or press Space for
        // each lap in this one, and what he does next would answer it before he has seen it.
        let was_typing = self.typed.is_some_and(|last| now < last + NOT_MEANT_MS);
        if !self.focused || self.focus == Focus::On(Ctl::Name) || was_typing {
            self.not_meant_until = Some(now + NOT_MEANT_MS);
        }
        let minutes = registry::read_number(RINGS_KEY).unwrap_or(RINGS_MINUTES).clamp(1, MOST_RINGS_MINUTES);
        self.rings.push(Ringing {
            notice: self.tell(&ring),
            ring,
            until: now + minutes as u64 * 60_000,
            is_over: false,
        });
        self.window.raise();
        // A second one waits behind the first, whose answer may be chosen already.
        if self.rings.len() == 1 {
            self.focus = Focus::On(Ctl::RingStop);
        }
        self.stale = true;
    }

    /// Whether what the user does now was meant for something else than what rings.
    fn is_not_meant(&self) -> bool {
        !self.rings.is_empty() && self.not_meant_until.is_some_and(|until| time::uptime_ms() < until)
    }

    /// Whether anything still wants to be heard.
    fn is_loud(&self) -> bool {
        self.rings.iter().any(|ringing| !ringing.is_over)
    }

    /// Has the bell play what belongs to the panel, for as long as it is to be heard.
    fn keep_ringing(&mut self, uptime: u64) {
        if self.not_meant_until.is_some_and(|until| until <= uptime) {
            self.not_meant_until = None;
            test_line!("clock", "takes keys for an answer now");
        }
        for ringing in self.rings.iter_mut().filter(|ringing| !ringing.is_over && ringing.until <= uptime) {
            ringing.is_over = true;
            self.stale = true;
            test_line!("clock", "nobody has answered {}", ringing.ring.words());
        }
        // Whatever is in the panel, somebody has to come for what is behind it as well.
        let tune = if self.is_loud() { self.rings.first().map(|ringing| ringing.ring.tune()) } else { None };
        self.bell.play(tune);
    }

    /// Looks whether anybody would hear it.
    fn listen(&mut self, uptime: u64) {
        if self.listened.is_some_and(|last| uptime < last + LISTEN_MS) {
            return;
        }
        self.listened = Some(uptime);
        let silence = bell::silence();
        if silence != self.silence {
            self.silence = silence;
            self.stale = true;
            match silence {
                None => test_line!("clock", "what rings is heard"),
                Some(Silence::NoDevice) => test_line!("clock", "what rings is not heard: no device"),
                Some(Silence::TurnedOff) => test_line!("clock", "what rings is not heard: turned off"),
            }
        }
    }

    /// Tells the user in the corner of the screen that something rings. If the
    /// system does not take that, the window still says it.
    fn tell(&self, ring: &Ring) -> Option<u32> {
        let (title, text) = ring.told(self.timer.set);
        let told = notify::show(&Notification {
            title: &title,
            text: &text,
            argument: Some(ring.page().title()),
            ..Notification::default()
        });
        if let Err(error) = told {
            test_line!("clock", "no notification: {}", error.message());
        }
        told.ok()
    }

    // --- Keeping ------------------------------------------------------------

    fn keep(key: &str, value: Value) {
        if let Err(error) = registry::write(key, &value) {
            test_line!("clock", "{key} could not be stored: {}", error.message());
        }
    }

    fn keep_alarms(&self) {
        Self::keep(
            ALARMS_KEY,
            Value::List(self.alarms.iter().map(Alarm::item).collect()),
        );
        self.keep_seen();
    }

    /// Keeps until when the alarms were looked after: what is due from then on until Clock is
    /// opened again has not rung. Without an alarm there is nothing to look after.
    fn keep_seen(&self) {
        if let Some(keeper) = self.keeper.filter(|_| !self.alarms.is_empty()) {
            Self::keep(SEEN_KEY, Value::from(format!("{}", keeper.seen()).as_str()));
        }
    }

    // --- Doing things -------------------------------------------------------

    fn change_hours(&mut self) {
        self.twelve = !self.twelve;
        let hours = if self.twelve { 12 } else { 24 };
        match registry::write(HOURS_KEY, &Value::Number(hours)) {
            Ok(_) => test_line!(
                "clock",
                "counts {hours} hours, and keeps that in {HOURS_KEY}"
            ),
            Err(error) => test_line!(
                "clock",
                "counts {hours} hours; {HOURS_KEY} could not be stored: {}",
                error.message()
            ),
        }
        self.stale = true;
    }

    fn go_to_page(&mut self, page: Page) {
        if page != self.page {
            self.page = page;
            self.draft = None;
            self.refusal = "";
            self.stale = true;
        }
    }

    fn edit(&mut self, index: Option<usize>) {
        let draft = match index.and_then(|index| self.alarms.get(index).map(|alarm| (index, alarm)))
        {
            Some((index, alarm)) => {
                self.name.set_text(&alarm.name);
                Draft {
                    index: Some(index),
                    hour: alarm.hour,
                    minute: alarm.minute,
                    days: alarm.days,
                    snooze: alarm.snooze,
                }
            }
            None => {
                // A new alarm begins at the next minute.
                let (hour, minute) = time::now().map_or((7, 0), |now| {
                    let next = (u16::from(now.hour) * 60 + u16::from(now.minute) + 1) % 1440;
                    ((next / 60) as u8, (next % 60) as u8)
                });
                self.name.set_text("");
                Draft {
                    index: None,
                    hour,
                    minute,
                    days: [false; 7],
                    snooze: SNOOZES[0],
                }
            }
        };
        self.draft = Some(draft);
        self.refusal = "";
        self.focus = Focus::On(Ctl::HourUp);
        self.stale = true;
    }

    fn save_draft(&mut self) {
        let Some(draft) = self.draft.clone() else {
            return;
        };
        let name: String = self.name.text().trim().chars().take(MAX_NAME).collect();
        let same = self.alarms.iter().enumerate().any(|(index, alarm)| {
            Some(index) != draft.index
                && alarm.hour == draft.hour
                && alarm.minute == draft.minute
                && alarm.name == name
        });
        if same {
            self.refusal = t!("An alarm at that time with that name is there already.");
            self.stale = true;
            return;
        }
        let alarm = Alarm::new(draft.hour, draft.minute, name, draft.days, draft.snooze);
        match draft.index {
            Some(index) if index < self.alarms.len() => self.alarms[index] = alarm,
            _ => self.alarms.push(alarm),
        }
        self.alarms.sort_by_key(|alarm| (alarm.hour, alarm.minute));
        self.keep_alarms();
        self.close_draft();
    }

    fn close_draft(&mut self) {
        self.draft = None;
        self.refusal = "";
        self.focus = Focus::On(Ctl::NewAlarm);
        self.stale = true;
    }

    fn timer_setting(&self) -> bool {
        self.timer.end.is_none() && self.timer.left == self.timer.set
    }

    fn timer_go(&mut self) {
        let now = time::uptime_ms();
        match self.timer.end {
            Some(end) => {
                self.timer.left = end.saturating_sub(now);
                self.timer.end = None;
            }
            None if self.timer.left > 0 => self.timer.end = Some(now + self.timer.left),
            None => {}
        }
    }

    fn set_timer(&mut self, ms: u64) {
        self.timer.set = ms.min(MAX_TIMER_MS);
        self.timer.left = self.timer.set;
        self.timer.end = None;
    }

    fn answer_ring(&mut self, later: bool) {
        if self.rings.is_empty() {
            return;
        }
        let Ringing { ring, notice, .. } = self.rings.remove(0);
        // Answered here: the notification has nothing to say any more. The user
        // may have thrown it away before.
        if let Some(number) = notice {
            let _ = notify::withdraw(number);
        }
        match (&ring, later) {
            (Ring::Alarm { snooze, .. }, true) => {
                test_line!("clock", "snoozed {} for {snooze} min", ring.words());
                self.snoozed.push((
                    time::uptime_ms() + u64::from(*snooze) * 60_000,
                    ring.clone(),
                ));
            }
            (Ring::Timer, true) => {
                self.timer.left = self.timer.set;
                self.timer_go();
                test_line!("clock", "the timer runs again");
            }
            (Ring::Timer, false) => {
                self.timer.left = self.timer.set;
                test_line!("clock", "dismissed {}", ring.words());
            }
            (Ring::Alarm { .. }, false) => test_line!("clock", "dismissed {}", ring.words()),
        }
        self.focus = if !self.rings.is_empty() {
            Focus::On(Ctl::RingStop)
        } else if self.is_closing {
            Focus::On(Ctl::KeepOpen)
        } else {
            Focus::Pages
        };
        // Not only when the time is looked at the next time.
        self.keep_ringing(time::uptime_ms());
        self.stale = true;
    }

    /// What does not ring if the window is closed now, as the question says it.
    fn waits_for(&self) -> Option<String> {
        if let Some((_, ring)) = self.snoozed.iter().min_by_key(|(when, _)| *when) {
            let time = match ring {
                Ring::Alarm { time, .. } => time.as_str(),
                Ring::Timer => "",
            };
            return Some(tf!("The alarm of {time} was put off, and rings again only while Clock is open.", time = time));
        }
        if let Some((_, alarm)) = self.next_alarm() {
            return Some(tf!("The alarm of {time} rings only while Clock is open.", time = alarm.time()));
        }
        let runs = self.timer.end.is_some();
        runs.then(|| String::from(tr("The timer runs only while Clock is open.")))
    }

    /// The user wants the window closed. He is asked first if that keeps something from
    /// ringing. What rings already is over with it, and stays in the list of the
    /// notifications.
    fn close(&mut self) -> Flow {
        if self.rings.drain(..).any(|ringing| ringing.ring == Ring::Timer) {
            self.timer.left = self.timer.set;
        }
        self.bell.play(None);
        if self.is_closing || self.waits_for().is_none() {
            return Flow::End;
        }
        self.is_closing = true;
        self.focus = Focus::On(Ctl::KeepOpen);
        self.stale = true;
        Flow::Go
    }

    fn keep_open(&mut self) {
        self.is_closing = false;
        self.focus = Focus::Pages;
        self.stale = true;
        self.window.close_declined();
    }

    fn activate(&mut self, ctl: Ctl) -> Flow {
        let now = time::uptime_ms();
        match ctl {
            Ctl::Hours24 => self.change_hours(),
            Ctl::Seconds => {
                self.seconds = !self.seconds;
                Self::keep(SECONDS_KEY, Value::YesNo(self.seconds));
            }
            Ctl::Dial => {
                self.dial = !self.dial;
                Self::keep(DIAL_KEY, Value::YesNo(self.dial));
            }
            Ctl::NewAlarm => {
                if self.alarms.len() < MAX_ALARMS {
                    self.edit(None);
                }
            }
            Ctl::Alarm(index) => self.edit(Some(index)),
            Ctl::AlarmOn(index) => {
                if let Some(alarm) = self.alarms.get_mut(index) {
                    alarm.turn(!alarm.on);
                    self.keep_alarms();
                }
            }
            Ctl::HourUp | Ctl::HourDown | Ctl::MinuteUp | Ctl::MinuteDown => {
                self.step_draft(ctl, true)
            }
            Ctl::Name => {}
            Ctl::Day(day) => {
                if let Some(draft) = &mut self.draft {
                    draft.days[day] = !draft.days[day];
                }
            }
            Ctl::Snooze(minutes) => {
                if let Some(draft) = &mut self.draft {
                    draft.snooze = minutes;
                }
            }
            Ctl::Delete => {
                if let Some(index) = self.draft.as_ref().and_then(|draft| draft.index)
                    && index < self.alarms.len()
                {
                    self.alarms.remove(index);
                    self.keep_alarms();
                }
                self.close_draft();
            }
            Ctl::Cancel => self.close_draft(),
            Ctl::Save => self.save_draft(),
            Ctl::Up(unit) | Ctl::Down(unit) => self.step_timer(ctl, unit, true),
            Ctl::Preset(minutes) => self.set_timer(minutes * 60_000),
            Ctl::TimerReset => {
                self.timer.end = None;
                self.timer.left = self.timer.set;
            }
            Ctl::TimerMore => {
                if let Some(end) = self.timer.end {
                    self.timer.end = Some(end + 60_000);
                    self.timer.set = (self.timer.set + 60_000).min(MAX_TIMER_MS);
                }
            }
            Ctl::TimerGo => self.timer_go(),
            Ctl::Lap => {
                if self.watch.since.is_some() {
                    let total = self.watch.elapsed(now);
                    if self.watch.laps.len() < MAX_LAPS {
                        self.watch.laps.push(total);
                    }
                } else {
                    self.watch.total = 0;
                    self.watch.laps.clear();
                }
            }
            Ctl::WatchGo => match self.watch.since {
                Some(_) => {
                    self.watch.total = self.watch.elapsed(now);
                    self.watch.since = None;
                }
                None => self.watch.since = Some(now),
            },
            Ctl::RingLater => self.answer_ring(true),
            Ctl::RingStop => self.answer_ring(false),
            Ctl::CloseNow => return Flow::End,
            Ctl::KeepOpen => self.keep_open(),
        }
        self.stale = true;
        Flow::Go
    }

    /// Changes the hour or the minute of the alarm that is changed, up or
    /// down: `forward` keeps the way the button says.
    fn step_draft(&mut self, ctl: Ctl, forward: bool) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        let up = matches!(ctl, Ctl::HourUp | Ctl::MinuteUp) == forward;
        match ctl {
            Ctl::HourUp | Ctl::HourDown => {
                draft.hour = if up {
                    (draft.hour + 1) % 24
                } else {
                    (draft.hour + 23) % 24
                }
            }
            _ => {
                draft.minute = if up {
                    (draft.minute + 1) % 60
                } else {
                    (draft.minute + 59) % 60
                }
            }
        }
        self.stale = true;
    }

    fn step_timer(&mut self, ctl: Ctl, unit: usize, forward: bool) {
        if !self.timer_setting() {
            return;
        }
        let up = matches!(ctl, Ctl::Up(_)) == forward;
        let step = UNITS[unit.min(2)] * 1000;
        let set = if up {
            self.timer.set + step
        } else {
            self.timer.set.saturating_sub(step)
        };
        self.set_timer(set);
        self.stale = true;
    }

    // --- Layout -------------------------------------------------------------

    fn page_rect(&self, page: Page) -> Rect {
        let index = PAGES.iter().position(|other| *other == page).unwrap_or(0) as i32;
        Rect::new(8, 10 + index * PAGE_ROW, SIDEBAR - 16, PAGE_ROW - 4)
    }

    /// The part of the window below the title of the page.
    fn content(&self) -> Rect {
        let left = SIDEBAR + 1 + MARGIN;
        Rect::new(
            left,
            TOP,
            (self.size.0 - left - MARGIN).max(0),
            (self.size.1 - TOP - STATUS - MARGIN).max(0),
        )
    }

    /// The line of buttons at the bottom of a page.
    fn bottom(&self) -> i32 {
        self.content().bottom() - theme::CONTROL_HEIGHT
    }

    /// A button at the right end of the bottom line, `slot` buttons in from
    /// it.
    fn right_button(&self, labels: &[&str], slot: usize) -> Rect {
        let mut right = self.content().right();
        for label in &labels[..slot] {
            right -= widgets::button_width(label) + 8;
        }
        let width = widgets::button_width(labels[slot]);
        Rect::new(right - width, self.bottom(), width, theme::CONTROL_HEIGHT)
    }

    fn left_button(&self, label: &str, x: i32) -> Rect {
        Rect::new(
            x,
            self.bottom(),
            widgets::button_width(label),
            theme::CONTROL_HEIGHT,
        )
    }

    /// Whether something in front of the page is to be answered first.
    fn has_panel(&self) -> bool {
        !self.rings.is_empty() || self.is_closing
    }

    /// The panel of what rings, or of the question before the window is closed, in the middle
    /// of the window.
    fn panel_rect(&self) -> Rect {
        let (width, height) = (340.min(self.size.0 - 40), 230.min(self.size.1 - 40));
        Rect::new(
            (self.size.0 - width) / 2,
            (self.size.1 - height) / 2,
            width,
            height,
        )
    }

    /// What the two buttons of the panel say.
    fn panel_labels(&self) -> (String, &'static str) {
        match self.rings.first().map(|ringing| &ringing.ring) {
            Some(Ring::Alarm { snooze, .. }) => {
                (tf!("Snooze {minutes} min", minutes = snooze), tr("Dismiss"))
            }
            Some(Ring::Timer) => (String::from(tr("Again")), tr("OK")),
            None => (String::from(tr("Close")), tr("Keep open")),
        }
    }

    /// The size of the timer's ring, and of the stopwatch's dial.
    fn round_side(&self) -> i32 {
        let content = self.content();
        (content.h - theme::CONTROL_HEIGHT - 12)
            .min(content.w * 40 / 100)
            .max(60)
    }

    fn switch_at(&self, x: i32) -> Rect {
        let (width, height) = widgets::SWITCH_SIZE;
        Rect::new(
            x,
            self.bottom() + (theme::CONTROL_HEIGHT - height) / 2,
            width,
            height,
        )
    }

    /// The labels beside the switches of the page Clock.
    fn clock_switches(&self) -> Vec<(Ctl, &'static str)> {
        let mut switches = Vec::from([(Ctl::Hours24, tr("24 hours"))]);
        if SECONDS {
            switches.push((Ctl::Seconds, tr("Seconds")));
        }
        switches.push((Ctl::Dial, tr("Dial")));
        switches
    }

    /// The columns of the alarm that is changed: hours, minutes, and the
    /// rest.
    fn draft_columns(&self) -> (i32, i32, i32) {
        let content = self.content();
        (content.x, content.x + 92, content.x + 196)
    }

    /// Everything that can be clicked on the page, in the order Tab goes;
    /// a later one lies on top of an earlier one.
    fn controls(&self) -> Vec<(Ctl, Rect)> {
        if self.has_panel() {
            let panel = self.panel_rect();
            let (first, second) = self.panel_labels();
            let ctls = if self.rings.is_empty() { [Ctl::CloseNow, Ctl::KeepOpen] } else { [Ctl::RingLater, Ctl::RingStop] };
            let (first_w, second_w) = (widgets::button_width(&first), widgets::button_width(second));
            let y = panel.bottom() - 16 - theme::CONTROL_HEIGHT;
            let x = panel.x + (panel.w - first_w - second_w - 8) / 2;
            return Vec::from([
                (ctls[0], Rect::new(x, y, first_w, theme::CONTROL_HEIGHT)),
                (ctls[1], Rect::new(x + first_w + 8, y, second_w, theme::CONTROL_HEIGHT)),
            ]);
        }
        let content = self.content();
        let mut controls = Vec::new();
        match self.page {
            Page::Clock => {
                let mut x = content.x;
                for (ctl, label) in self.clock_switches() {
                    let switch = self.switch_at(x);
                    controls.push((ctl, switch));
                    x = switch.right() + 10 + font::text_width(label) + 24;
                }
            }
            Page::Alarms => match &self.draft {
                Some(draft) => {
                    let (hours, minutes, rest) = self.draft_columns();
                    for (column, up, down) in [
                        (hours, Ctl::HourUp, Ctl::HourDown),
                        (minutes, Ctl::MinuteUp, Ctl::MinuteDown),
                    ] {
                        controls.push((up, Rect::new(column + 8, content.y, 56, 24)));
                        controls.push((down, Rect::new(column + 8, content.y + 84, 56, 24)));
                    }
                    let width = (content.right() - rest).clamp(120, 260);
                    controls.push((
                        Ctl::Name,
                        Rect::new(rest, content.y + 18, width, theme::CONTROL_HEIGHT),
                    ));
                    for day in 0..7 {
                        controls.push((
                            Ctl::Day(day),
                            Rect::new(rest + day as i32 * (CHIP + 4), content.y + 72, CHIP, CHIP),
                        ));
                    }
                    for (index, minutes) in SNOOZES.into_iter().enumerate() {
                        controls.push((
                            Ctl::Snooze(minutes),
                            Rect::new(rest + index as i32 * 66, content.y + 126, 60, CHIP),
                        ));
                    }
                    if draft.index.is_some() {
                        controls.push((Ctl::Delete, self.left_button(tr("Delete"), content.x)));
                    }
                    let labels = [tr("Save"), tr("Cancel")];
                    controls.push((Ctl::Cancel, self.right_button(&labels, 1)));
                    controls.push((Ctl::Save, self.right_button(&labels, 0)));
                }
                None => {
                    for index in 0..self.alarms.len() {
                        let row = Rect::new(
                            content.x,
                            content.y + index as i32 * ALARM_ROW,
                            content.w,
                            ALARM_ROW - 4,
                        );
                        let (width, height) = widgets::SWITCH_SIZE;
                        controls.push((Ctl::Alarm(index), row));
                        controls.push((
                            Ctl::AlarmOn(index),
                            Rect::new(
                                row.right() - width - 10,
                                row.y + (row.h - height) / 2,
                                width,
                                height,
                            ),
                        ));
                    }
                    controls.push((Ctl::NewAlarm, self.right_button(&[tr("New alarm")], 0)));
                }
            },
            Page::Timer => {
                let side = self.round_side();
                if self.timer_setting() {
                    let x = content.x + side + 24;
                    for unit in 0..3 {
                        let column = x + unit as i32 * 60;
                        controls.push((Ctl::Up(unit), Rect::new(column, content.y + 4, 52, 24)));
                        controls.push((Ctl::Down(unit), Rect::new(column, content.y + 70, 52, 24)));
                    }
                    for (index, minutes) in PRESETS.into_iter().enumerate() {
                        let (row, column) = (index as i32 / 3, index as i32 % 3);
                        let rect = Rect::new(
                            x + column * 60,
                            content.y + 140 + row * (CHIP + 6),
                            52,
                            CHIP,
                        );
                        controls.push((Ctl::Preset(minutes), rect));
                    }
                }
                let reset = self.left_button(tr("Reset"), content.x);
                controls.push((Ctl::TimerReset, reset));
                if self.timer.end.is_some() {
                    controls.push((
                        Ctl::TimerMore,
                        self.left_button("+1 min", reset.right() + 8),
                    ));
                }
                let go = self.timer_go_label();
                controls.push((Ctl::TimerGo, self.right_button(&[go], 0)));
            }
            Page::Stopwatch => {
                controls.push((Ctl::Lap, self.left_button(self.lap_label(), content.x)));
                controls.push((Ctl::WatchGo, self.right_button(&[self.watch_go_label()], 0)));
            }
        }
        controls
    }

    fn timer_go_label(&self) -> &'static str {
        match (self.timer.end, self.timer_setting()) {
            (Some(_), _) => tr("Pause"),
            (None, true) => tr("Start"),
            (None, false) => tr("Resume"),
        }
    }

    fn lap_label(&self) -> &'static str {
        if self.watch.since.is_some() || self.watch.total == 0 {
            tr("Lap")
        } else {
            tr("Reset")
        }
    }

    fn watch_go_label(&self) -> &'static str {
        match (self.watch.since, self.watch.total) {
            (Some(_), _) => tr("Stop"),
            (None, 0) => tr("Start"),
            (None, _) => tr("Go on"),
        }
    }

    /// Whether a control does something now.
    fn usable(&self, ctl: Ctl) -> bool {
        match ctl {
            Ctl::NewAlarm => self.alarms.len() < MAX_ALARMS,
            Ctl::TimerGo => self.timer.end.is_some() || self.timer.left > 0,
            Ctl::TimerReset => !self.timer_setting(),
            Ctl::Lap => match self.watch.since {
                Some(_) => self.watch.laps.len() < MAX_LAPS,
                None => self.watch.total > 0,
            },
            _ => true,
        }
    }

    fn part_at(&self, x: i32, y: i32) -> Part {
        if !self.has_panel() {
            for page in PAGES {
                if self.page_rect(page).contains(x, y) {
                    return Part::Page(page);
                }
            }
        }
        self.controls()
            .into_iter()
            .rev()
            .find(|(_, rect)| rect.contains(x, y))
            .map_or(Part::Nothing, |(ctl, _)| Part::Ctl(ctl))
    }

    /// Places the field of the name and tells it whether it has the keyboard.
    fn arrange(&mut self) {
        let field = self
            .controls()
            .into_iter()
            .find(|(ctl, _)| *ctl == Ctl::Name)
            .map(|(_, rect)| rect);
        if let Some(rect) = field {
            self.name.place(rect);
        }
        self.name
            .set_focused(self.focused && self.focus == Focus::On(Ctl::Name));
    }

    // --- Painting -----------------------------------------------------------

    fn touch(&self, ctl: Ctl) -> Touch {
        Touch::new(self.hover == Part::Ctl(ctl), self.pressed == Part::Ctl(ctl))
            .focused(self.focused && self.focus == Focus::On(ctl))
            .disabled(!self.usable(ctl))
    }

    /// A small button that is on or off: a day, a length.
    fn paint_chip(
        &self,
        painter: &mut Painter<'_, '_>,
        rect: Rect,
        label: &str,
        on: bool,
        ctl: Ctl,
    ) {
        if on {
            painter.round(rect, theme::RADIUS_CONTROL, theme::ACCENT);
        } else {
            let fill = if self.hover == Part::Ctl(ctl) {
                theme::HOVER
            } else {
                theme::SURFACE
            };
            painter.panel(rect, theme::RADIUS_CONTROL, fill, theme::BORDER);
        }
        if self.focused && self.focus == Focus::On(ctl) {
            painter.stroke(rect.inset(-2), theme::RADIUS_CONTROL + 2, theme::ACCENT_MARK);
        }
        let color = if on { theme::ON_ACCENT } else { theme::TEXT };
        painter.text(
            rect.x + (rect.w - font::text_width(label)) / 2,
            text_y(rect),
            label,
            color,
        );
    }

    fn paint_controls(&self, painter: &mut Painter<'_, '_>) {
        for (ctl, rect) in self.controls() {
            match ctl {
                Ctl::Hours24 | Ctl::Seconds | Ctl::Dial => {
                    let on = match ctl {
                        Ctl::Hours24 => !self.twelve,
                        Ctl::Seconds => self.seconds,
                        _ => self.dial,
                    };
                    widgets::switch(painter, rect, on, self.touch(ctl));
                    let label = self
                        .clock_switches()
                        .into_iter()
                        .find(|(other, _)| *other == ctl)
                        .map_or("", |(_, label)| label);
                    painter.text(rect.right() + 10, text_y(rect), label, theme::TEXT);
                }
                Ctl::Alarm(index) => self.paint_alarm(painter, index, rect),
                Ctl::AlarmOn(index) => {
                    let on = self.alarms.get(index).is_some_and(|alarm| alarm.on);
                    widgets::switch(painter, rect, on, self.touch(ctl));
                }
                Ctl::HourUp | Ctl::MinuteUp | Ctl::Up(_) => {
                    widgets::button(painter, rect, "+", Look::Plain, self.touch(ctl))
                }
                Ctl::HourDown | Ctl::MinuteDown | Ctl::Down(_) => {
                    widgets::button(painter, rect, "-", Look::Plain, self.touch(ctl))
                }
                Ctl::Name => self.name.paint(painter),
                Ctl::Day(day) => {
                    let on = self.draft.as_ref().is_some_and(|draft| draft.days[day]);
                    self.paint_chip(painter, rect, &day_letter(day), on, ctl);
                }
                Ctl::Snooze(minutes) => {
                    let on = self
                        .draft
                        .as_ref()
                        .is_some_and(|draft| draft.snooze == minutes);
                    self.paint_chip(painter, rect, &format!("{minutes} min"), on, ctl);
                }
                Ctl::Preset(minutes) => {
                    let on = self.timer.set == minutes * 60_000;
                    self.paint_chip(painter, rect, &format!("{minutes}m"), on, ctl);
                }
                _ => {
                    let (label, look) = match ctl {
                        Ctl::NewAlarm => (String::from(tr("New alarm")), Look::Primary),
                        Ctl::Delete => (String::from(tr("Delete")), Look::Plain),
                        Ctl::Cancel => (String::from(tr("Cancel")), Look::Plain),
                        Ctl::Save => (String::from(tr("Save")), Look::Primary),
                        Ctl::TimerReset => (String::from(tr("Reset")), Look::Plain),
                        Ctl::TimerMore => (String::from("+1 min"), Look::Plain),
                        Ctl::TimerGo => (String::from(self.timer_go_label()), Look::Primary),
                        Ctl::Lap => (String::from(self.lap_label()), Look::Plain),
                        Ctl::WatchGo => (String::from(self.watch_go_label()), Look::Primary),
                        Ctl::RingLater | Ctl::CloseNow => (self.panel_labels().0, Look::Plain),
                        _ => (String::from(self.panel_labels().1), Look::Primary),
                    };
                    widgets::button(painter, rect, &label, look, self.touch(ctl));
                }
            }
        }
    }

    fn paint_alarm(&self, painter: &mut Painter<'_, '_>, index: usize, row: Rect) {
        let Some(alarm) = self.alarms.get(index) else {
            return;
        };
        let ctl = Ctl::Alarm(index);
        if self.hover == Part::Ctl(ctl) || self.hover == Part::Ctl(Ctl::AlarmOn(index)) {
            painter.round(row, theme::RADIUS_CONTROL, theme::HOVER);
        }
        if self.focused && self.focus == Focus::On(ctl) {
            painter.stroke(row, theme::RADIUS_CONTROL, theme::ACCENT_MARK);
        }
        painter.fill(Rect::new(row.x, row.bottom() + 1, row.w, 1), theme::DIVIDER);
        let (main, faint) = if alarm.on {
            (theme::TEXT, theme::TEXT_MUTED)
        } else {
            (theme::TEXT_FAINT, theme::TEXT_FAINT)
        };
        paint_digits(
            painter,
            &alarm.time(),
            row.x + 10,
            row.y + (row.h - 26) / 2,
            26,
            main,
        );
        let x = row.x + 10 + digits_width("00:00", 26) + 20;
        let room = row.right() - widgets::SWITCH_SIZE.0 - 20 - x;
        painter.text_fitted(x, row.y + 4, called(&alarm.name, tr), room, main, Weight::Regular);
        painter.text_fitted(
            x,
            row.y + 21,
            &days_words(&alarm.days, tr, locale()),
            room,
            faint,
            Weight::Regular,
        );
    }

    fn paint_clock(&self, painter: &mut Painter<'_, '_>) {
        let content = self.content();
        let area = Rect::new(
            content.x,
            content.y,
            content.w,
            content.h - theme::CONTROL_HEIGHT - 12,
        );
        painter.fill(
            Rect::new(content.x, self.bottom() - 12, content.w, 1),
            theme::DIVIDER,
        );
        let Some(now) = time::now() else {
            paint_digits(
                painter,
                "--:--",
                area.x + (area.w - digits_width("--:--", 60)) / 2,
                area.y + 40,
                60,
                theme::TEXT,
            );
            painter.text(
                area.x,
                area.y + 120,
                tr("The clock of the computer cannot be read."),
                theme::TEXT_MUTED,
            );
            return;
        };
        let date = date_of(&now, self.twelve, tr, locale());
        let date_y = area.bottom() - font::CELL_H as i32;
        painter.text(
            area.x + (area.w - font::text_width(&date)) / 2,
            date_y,
            &date,
            theme::TEXT_MUTED,
        );
        if self.dial {
            let radius = ((area.w).min(date_y - 12 - area.y) / 2).max(20);
            let centre = (area.x + area.w / 2, area.y + radius);
            disc(painter, centre, radius, theme::ACCENT_MARK);
            disc(painter, centre, radius - 5, theme::SURFACE);
            marks(painter, centre, radius - 14);
            let minutes = i32::from(now.hour % 12) * 60 + i32::from(now.minute);
            hand(
                painter,
                centre,
                (0, radius * 5 / 10),
                minutes * 5 / 6,
                8,
                theme::TEXT,
            );
            hand(
                painter,
                centre,
                (0, radius * 7 / 10),
                i32::from(now.minute) * 10 + i32::from(now.second) / 6,
                5,
                theme::TEXT,
            );
            if self.seconds {
                hand(
                    painter,
                    centre,
                    (0, radius * 8 / 10),
                    i32::from(now.second) * 10,
                    2,
                    theme::DANGER,
                );
            }
            disc(painter, centre, 5, theme::TEXT);
            return;
        }
        let main = hours_and_minutes(&now, self.twelve);
        let seconds = format!(":{:02}", now.second);
        let room = area.w - if self.seconds { 8 } else { 0 };
        let whole = if self.seconds {
            format!("{main}{seconds}")
        } else {
            main.clone()
        };
        // The seconds are smaller: their room is counted at the same size.
        let height = digits_height(&whole, room, 100);
        let small = height * 45 / 100;
        let width = digits_width(&main, height)
            + if self.seconds {
                8 + digits_width(&seconds, small)
            } else {
                0
            };
        let x = area.x + (area.w - width) / 2;
        let y = area.y + (date_y - 16 - area.y - height) / 2;
        paint_digits(painter, &main, x, y, height, theme::TEXT);
        if self.seconds {
            paint_digits(
                painter,
                &seconds,
                x + digits_width(&main, height) + 8,
                y + height - small,
                small,
                theme::TEXT_MUTED,
            );
        }
    }

    fn paint_alarms(&self, painter: &mut Painter<'_, '_>) {
        let content = self.content();
        let Some(draft) = &self.draft else {
            if self.alarms.is_empty() {
                painter.text(
                    content.x,
                    content.y + 4,
                    tr("No alarm yet. \"New alarm\" makes one."),
                    theme::TEXT_MUTED,
                );
            }
            if self.alarms.len() >= MAX_ALARMS {
                painter.text(
                    content.x,
                    text_y(Rect::new(0, self.bottom(), 0, theme::CONTROL_HEIGHT)),
                    tr("Six alarms at most."),
                    theme::TEXT_MUTED,
                );
            }
            return;
        };
        let (hours, minutes, rest) = self.draft_columns();
        let height = 44;
        let digits_y = content.y + 32;
        let two = digits_width("00", height);
        paint_digits(
            painter,
            &format!("{:02}", draft.hour),
            hours + (72 - two) / 2,
            digits_y,
            height,
            theme::TEXT,
        );
        paint_digits(painter, ":", hours + 72 + 2, digits_y, height, theme::TEXT);
        paint_digits(
            painter,
            &format!("{:02}", draft.minute),
            minutes + (72 - two) / 2,
            digits_y,
            height,
            theme::TEXT,
        );
        painter.text(rest, content.y, tr("Name"), theme::TEXT_MUTED);
        painter.text(rest, content.y + 54, tr("Repeat on"), theme::TEXT_MUTED);
        painter.text(rest, content.y + 108, tr("Snooze for"), theme::TEXT_MUTED);
        painter.text(
            rest,
            content.y + 160,
            &days_words(&draft.days, tr, locale()),
            theme::TEXT_MUTED,
        );
        if !self.refusal.is_empty() {
            let y = self.bottom() - 12 - font::CELL_H as i32;
            painter.text_fitted(
                content.x,
                y,
                tr(self.refusal),
                content.w,
                theme::DANGER,
                Weight::Regular,
            );
        }
    }

    fn paint_timer(&self, painter: &mut Painter<'_, '_>) {
        let content = self.content();
        let side = self.round_side();
        let centre = (content.x + side / 2, content.y + side / 2);
        let radius = side / 2 - 6;
        let set = self.timer.set.max(1);
        let lit = if self.timer.set == 0 {
            0
        } else {
            (self.timer.left * 60).div_ceil(set) as i32
        };
        for step in 0..60 {
            let color = if step < lit {
                theme::ACCENT_MARK
            } else {
                theme::BORDER
            };
            disc(painter, point(centre, radius, step * 10), 3, color);
        }
        let text = timer_text(self.timer.left);
        let height = digits_height(&text, radius * 3 / 2, side / 6);
        paint_digits(
            painter,
            &text,
            centre.0 - digits_width(&text, height) / 2,
            centre.1 - height / 2 - 6,
            height,
            theme::TEXT,
        );
        let words = match self.timer.end {
            Some(end) => {
                let ends = time::now().map(|now| {
                    let left = (end.saturating_sub(time::uptime_ms()) / 1000) as u32;
                    let seconds = u32::from(now.hour) * 3600
                        + u32::from(now.minute) * 60
                        + u32::from(now.second)
                        + left;
                    let time = format!("{:02}:{:02}", seconds / 3600 % 24, seconds / 60 % 60);
                    tf!("ends at {time}", time = time)
                });
                ends.unwrap_or_else(|| String::from(tr("runs|timer")))
            }
            None if self.timer_setting() => String::from(tr("set|timer")),
            None => String::from(tr("paused|timer")),
        };
        painter.text(
            centre.0 - font::text_width(&words) / 2,
            centre.1 + height / 2 + 4,
            &words,
            theme::TEXT_MUTED,
        );
        let x = content.x + side + 24;
        if self.timer_setting() {
            let seconds = self.timer.set / 1000;
            let values = [seconds / 3600, seconds / 60 % 60, seconds % 60];
            for (unit, value) in values.into_iter().enumerate() {
                let column = x + unit as i32 * 60;
                let text = format!("{value:02}");
                paint_digits(
                    painter,
                    &text,
                    column + (52 - digits_width(&text, 28)) / 2,
                    content.y + 35,
                    28,
                    theme::TEXT,
                );
                let name = tr(UNIT_NAMES[unit]);
                painter.text(
                    column + (52 - font::text_width(name)) / 2,
                    content.y + 98,
                    name,
                    theme::TEXT_MUTED,
                );
            }
            painter.text(x, content.y + 122, tr("Quick"), theme::TEXT_MUTED);
        } else {
            let room = ((content.right() - x) / font::CELL_W as i32).max(8) as usize;
            let words = tr(
                "A timer goes on while you work in other windows. When it is over it rings, and the window comes to the front.",
            );
            for (line, text) in widgets::wrap(words, room).iter().enumerate() {
                painter.text(x, content.y + 8 + line as i32 * 18, text, theme::TEXT_MUTED);
            }
        }
    }

    fn paint_stopwatch(&self, painter: &mut Painter<'_, '_>) {
        let content = self.content();
        let elapsed = self.watch.elapsed(time::uptime_ms());
        let side = self.round_side();
        let radius = side / 2 - 2;
        let centre = (content.x + side / 2, content.y + side / 2);
        disc(painter, centre, radius, theme::TEXT);
        disc(painter, centre, radius - 3, theme::SURFACE);
        marks(painter, centre, radius - 10);
        // The small dial counts 30 minutes.
        let small = (centre.0, centre.1 - radius / 3);
        let small_radius = radius / 4;
        disc(painter, small, small_radius, theme::BORDER);
        disc(painter, small, small_radius - 2, theme::SURFACE);
        let seconds = (elapsed / 1000) as i32;
        hand(
            painter,
            small,
            (0, small_radius - 4),
            seconds / 60 % 30 * 20 + seconds % 60 / 3,
            3,
            theme::ACCENT_MARK,
        );
        hand(
            painter,
            centre,
            (0, radius - 14),
            (elapsed / 100 % 600) as i32,
            3,
            theme::DANGER,
        );
        disc(painter, centre, 5, theme::DANGER);

        let x = content.x + side + 20;
        let room = content.right() - x;
        let text = watch_text(elapsed);
        let height = digits_height("00:00.00", room, 40);
        paint_digits(painter, &text, x, content.y + 4, height, theme::TEXT);
        let laps = &self.watch.laps;
        let line = match laps.last() {
            Some(last) => tf!(
                "Lap {number}: {time}",
                number = laps.len() + 1,
                time = watch_text(elapsed - last)
            ),
            None => String::from(tr(
                "Lap splits the time: each lap keeps its own and the total.",
            )),
        };
        // The sentence takes two lines. The table stays where it is when the first lap takes its
        // place.
        let columns = (room / font::CELL_W as i32).max(8) as usize;
        for (row, text) in widgets::wrap(&line, columns).iter().take(2).enumerate() {
            painter.text(x, content.y + height + 12 + row as i32 * 18, text, theme::TEXT_MUTED);
        }
        let table_y = content.y + height + 54;
        painter.fill(Rect::new(x, table_y, room, 1), theme::DIVIDER);
        let total_right = x + room;
        // The number of a lap has three digits at most (MAX_LAPS).
        let lap_x = x + 28;
        painter.text(x, table_y + 6, "#", theme::TEXT_MUTED);
        painter.text(lap_x, table_y + 6, tr("Lap"), theme::TEXT_MUTED);
        let total = tr("Total");
        painter.text(
            total_right - font::text_width(total),
            table_y + 6,
            total,
            theme::TEXT_MUTED,
        );
        let times: Vec<u64> = laps
            .iter()
            .enumerate()
            .map(|(index, total)| total - if index == 0 { 0 } else { laps[index - 1] })
            .collect();
        let fastest = times.iter().min().copied();
        let slowest = times.iter().max().copied();
        let rows = ((self.bottom() - 12 - table_y - 26) / 20).max(0) as usize;
        for (row, index) in (0..laps.len()).rev().take(rows).enumerate() {
            let y = table_y + 26 + row as i32 * 20;
            let lap = times[index];
            let (mark, color) = match (times.len() > 2, Some(lap) == fastest, Some(lap) == slowest)
            {
                (true, true, _) => (tr("fastest"), theme::GOOD),
                (true, _, true) => (tr("slowest"), theme::DANGER),
                _ => ("", theme::TEXT),
            };
            painter.text(x, y, &format!("{}", index + 1), theme::TEXT);
            let after = painter.text(lap_x, y, &watch_text(lap), color);
            painter.text(after + 8, y, mark, color);
            let total = watch_text(laps[index]);
            painter.text(
                total_right - font::text_width(&total),
                y,
                &total,
                theme::TEXT_MUTED,
            );
        }
    }

    /// The panel in front of the page, without its buttons.
    fn paint_panel(&self, painter: &mut Painter<'_, '_>) {
        let panel = self.panel_rect();
        painter.tint(Rect::new(0, 0, self.size.0, self.size.1), theme::SHADE, 90);
        painter.shadow(panel, theme::RADIUS_PANEL, theme::SHADOW_FOCUSED);
        painter.panel(panel, theme::RADIUS_PANEL, theme::SURFACE, theme::BORDER);
        match self.rings.first() {
            Some(ringing) => self.paint_ring(painter, panel, ringing),
            None => self.paint_question(painter, panel),
        }
    }

    fn paint_ring(&self, painter: &mut Painter<'_, '_>, panel: Rect, ringing: &Ringing) {
        // Whoever hears nothing is to see it.
        if self.is_loud() && (time::uptime_ms() / BLINK_MS).is_multiple_of(2) {
            painter.stroke(panel, theme::RADIUS_PANEL, theme::ACCENT_MARK);
            painter.stroke(panel.inset(1), theme::RADIUS_PANEL - 1, theme::ACCENT_MARK);
            painter.stroke(panel.inset(2), theme::RADIUS_PANEL - 2, theme::ACCENT_MARK);
        }
        let ring = &ringing.ring;
        let picture = self.pictures[if *ring == Ring::Timer { 2 } else { 1 }];
        let side = icons::LARGE as i32;
        painter.icon(
            picture,
            icons::LARGE,
            panel.x + (panel.w - side) / 2,
            panel.y + 16,
            theme::ACCENT_MARK,
        );
        let (big, words) = match ring {
            Ring::Alarm { time, name, .. } => (time.as_str(), called(name, tr)),
            Ring::Timer => ("00:00", tr("The timer is over.")),
        };
        paint_digits(
            painter,
            big,
            panel.x + (panel.w - digits_width(big, 44)) / 2,
            panel.y + 46,
            44,
            theme::TEXT,
        );
        let line = |painter: &mut Painter<'_, '_>, y: i32, words: &str, color: Color| {
            painter.text(panel.x + (panel.w - font::text_width(words)) / 2, panel.y + y, words, color);
        };
        line(painter, 104, words, theme::TEXT);
        // Why it is quiet, and how many are to be answered after this one.
        if ringing.is_over {
            line(painter, 126, tr("Nobody has answered, so it is quiet now."), theme::TEXT_MUTED);
        } else if let Some(silence) = self.silence {
            let words = match silence {
                Silence::NoDevice => tr("There is no device to hear it with."),
                Silence::TurnedOff => tr("The sound is turned off."),
            };
            line(painter, 126, words, theme::DANGER);
        }
        let more = self.rings.len() - 1;
        if more > 0 {
            line(painter, 146, &tf!("After this one: {count} more", count = more), theme::TEXT_MUTED);
        }
    }

    /// Asks whether the window is to be closed though something would not ring then.
    fn paint_question(&self, painter: &mut Painter<'_, '_>, panel: Rect) {
        let left = panel.x + 20;
        painter.bold(left, panel.y + 20, tr("Close Clock?"), theme::TEXT);
        // Nothing waits any more if the timer has ended meanwhile.
        let what = self.waits_for().unwrap_or_default();
        let hint = tr("The window can be put away instead, with the button for that on its title bar.");
        let columns = ((panel.w - 40) / font::CELL_W as i32).max(8) as usize;
        let mut y = panel.y + 48;
        for (text, color) in [(what.as_str(), theme::TEXT), (hint, theme::TEXT_MUTED)] {
            for line in widgets::wrap(text, columns) {
                painter.text(left, y, &line, color);
                y += 18;
            }
            y += 6;
        }
    }

    /// The line below the title of a page: what the page is for, or, where something is to ring,
    /// that nobody would hear it.
    fn about(&self) -> (&'static str, Color) {
        let rings = matches!(self.page, Page::Alarms | Page::Timer);
        match self.silence.filter(|_| rings) {
            Some(Silence::NoDevice) => (tr("No sound device: alarms and the timer only blink."), theme::DANGER),
            Some(Silence::TurnedOff) => (tr("The sound is off: alarms and the timer only blink."), theme::DANGER),
            None => (self.page.about(), theme::TEXT_MUTED),
        }
    }

    /// The alarm that rings next, and in how many minutes.
    fn next_alarm(&self) -> Option<(i64, &Alarm)> {
        let now = minute_of(&time::now()?);
        let waits = self.alarms.iter().filter_map(|alarm| alarm.minutes_until(now).map(|wait| (wait, alarm)));
        waits.min_by_key(|(wait, _)| *wait)
    }

    /// The line at the bottom: when the next alarm rings, and what counts.
    fn status_words(&self) -> String {
        let next = self.next_alarm().zip(time::now()).map(|((wait, alarm), now)| {
            tf!(
                "Next alarm: {day} {time}, in {wait}",
                day = locale().short_day_name(minute_of(&now).after(wait).weekday()),
                time = alarm.time(),
                wait = minutes_words(wait)
            )
        });
        let mut words = next.unwrap_or_else(|| String::from(tr("No alarm is on")));
        if self.timer.end.is_some() {
            words.push_str("   ");
            words.push_str(&tf!("Timer: {time}", time = timer_text(self.timer.left)));
        }
        if self.watch.since.is_some() {
            words.push_str("   ");
            words.push_str(tr("The stopwatch runs"));
        }
        words
    }

    fn paint(&self, canvas: &mut Canvas<'_>) {
        canvas.clear(theme::SURFACE.to_native());
        let mut painter = Painter::new(canvas);
        let (width, height) = self.size;

        painter.fill(Rect::new(0, 0, SIDEBAR, height - STATUS), theme::CHROME);
        painter.fill(Rect::new(SIDEBAR, 0, 1, height - STATUS), theme::DIVIDER);
        for (index, page) in PAGES.into_iter().enumerate() {
            let row = self.page_rect(page);
            if page == self.page {
                painter.round(row, theme::RADIUS_CONTROL, theme::SELECTION);
                if self.focused && self.focus == Focus::Pages {
                    painter.stroke(row, theme::RADIUS_CONTROL, theme::ACCENT_MARK);
                }
            } else if self.hover == Part::Page(page) {
                painter.round(row, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
            }
            let side = icons::SMALL as i32;
            painter.icon(
                self.pictures[index],
                icons::SMALL,
                row.x + 10,
                row.y + (row.h - side) / 2,
                theme::TEXT,
            );
            painter.text(
                row.x + 10 + side + 10,
                text_y(row),
                tr(page.title()),
                theme::TEXT,
            );
        }
        painter.text_fitted(
            8,
            height - STATUS - 26,
            tr("Ctrl+1 to Ctrl+4"),
            SIDEBAR - 16,
            theme::TEXT_MUTED,
            Weight::Regular,
        );

        let left = SIDEBAR + 1 + MARGIN;
        let title = match (&self.draft, self.page) {
            (Some(draft), Page::Alarms) => {
                if draft.index.is_some() {
                    tr("Change alarm")
                } else {
                    tr("New alarm")
                }
            }
            _ => tr(self.page.title()),
        };
        painter.bold(left, 22, title, theme::TEXT);
        let (about, color) = self.about();
        painter.text_fitted(left, 46, about, width - left - MARGIN, color, Weight::Regular);
        match self.page {
            Page::Clock => self.paint_clock(&mut painter),
            Page::Alarms => self.paint_alarms(&mut painter),
            Page::Timer => self.paint_timer(&mut painter),
            Page::Stopwatch => self.paint_stopwatch(&mut painter),
        }
        if !self.has_panel() {
            self.paint_controls(&mut painter);
        }

        let status = Rect::new(0, height - STATUS, width, STATUS);
        painter.fill(status, theme::CHROME);
        painter.fill(Rect::new(0, status.y, width, 1), theme::DIVIDER);
        painter.text_fitted(
            10,
            text_y(status),
            &self.status_words(),
            width - 20,
            theme::TEXT_MUTED,
            Weight::Regular,
        );

        if self.has_panel() {
            self.paint_panel(&mut painter);
            self.paint_controls(&mut painter);
        }
    }

    /// What the page holds, in words, for the tests: what stays the same
    /// from one look to the next.
    fn page_words(&self) -> String {
        if let Some(Ringing { ring, is_over, .. }) = self.rings.first() {
            let quiet = if *is_over { ", quiet" } else { "" };
            let more = match self.rings.len() {
                1 => String::new(),
                count => format!(", {} more", count - 1),
            };
            return format!("ringing: {}{quiet}{more}", ring.words());
        }
        if self.is_closing {
            return String::from("asks whether to close");
        }
        match self.page {
            Page::Clock => format!(
                "{} hours, seconds {}, dial {}",
                if self.twelve { 12 } else { 24 },
                if self.seconds { "yes" } else { "no" },
                if self.dial { "yes" } else { "no" }
            ),
            Page::Alarms => match &self.draft {
                Some(draft) => {
                    let refusal = if self.refusal.is_empty() {
                        String::new()
                    } else {
                        format!("; refused: {}", self.refusal)
                    };
                    format!(
                        "editing {} {:02}:{:02}, name \"{}\", {}, snooze {} min{refusal}",
                        if draft.index.is_some() {
                            "an alarm"
                        } else {
                            "a new alarm"
                        },
                        draft.hour,
                        draft.minute,
                        self.name.text(),
                        days_words(&draft.days, english, &ENGLISH),
                        draft.snooze
                    )
                }
                None if self.alarms.is_empty() => String::from("alarms: none"),
                None => {
                    let alarms: Vec<String> = self
                        .alarms
                        .iter()
                        .map(|alarm| {
                            format!(
                                "{} {} ({}, {})",
                                alarm.time(),
                                called(&alarm.name, english),
                                days_words(&alarm.days, english, &ENGLISH),
                                if alarm.on { "on" } else { "off" }
                            )
                        })
                        .collect();
                    format!("alarms: {}", alarms.join(", "))
                }
            },
            Page::Timer => match self.timer.end {
                Some(_) => format!("timer runs from {}", timer_text(self.timer.set)),
                None if self.timer_setting() => {
                    format!("timer set to {}", timer_text(self.timer.set))
                }
                None => String::from("timer paused"),
            },
            Page::Stopwatch => {
                let state = match (self.watch.since, self.watch.total) {
                    (Some(_), _) => "runs",
                    (None, 0) => "at nought",
                    (None, _) => "stopped",
                };
                match self.watch.laps.len() {
                    1 => format!("stopwatch {state}, 1 lap"),
                    count => format!("stopwatch {state}, {count} laps"),
                }
            }
        }
    }

    fn refresh(&mut self) {
        if !self.stale {
            return;
        }
        self.stale = false;
        self.arrange();
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
        if env::is_test() {
            let focus = match self.focus {
                Focus::Pages => String::from("Pages"),
                Focus::On(ctl) => format!("{ctl:?}"),
            };
            let told = format!(
                "page {}; {}; keyboard on {focus}",
                self.page.title(),
                self.page_words()
            );
            if told != self.told {
                test_line!("clock", "{told}");
                self.told = told;
            }
        }
    }

    // --- Keyboard and mouse -------------------------------------------------

    fn stops(&self) -> Vec<Focus> {
        let mut stops = Vec::new();
        if !self.has_panel() {
            stops.push(Focus::Pages);
        }
        stops.extend(
            self.controls()
                .into_iter()
                .filter(|(ctl, _)| self.usable(*ctl))
                .map(|(ctl, _)| Focus::On(ctl)),
        );
        stops
    }

    fn step_focus(&mut self, forward: bool) {
        let stops = self.stops();
        if stops.is_empty() {
            return;
        }
        let at = stops.iter().position(|stop| *stop == self.focus);
        let next = match (at, forward) {
            (Some(at), true) => (at + 1) % stops.len(),
            (Some(at), false) => (at + stops.len() - 1) % stops.len(),
            (None, _) => 0,
        };
        self.focus = stops[next];
        if self.focus == Focus::On(Ctl::Name) {
            self.name.select_all();
        }
        self.stale = true;
    }

    fn key(&mut self, key: KeyEvent) -> Flow {
        self.stale = true;
        self.typed = Some(time::uptime_ms());
        if self.is_not_meant() {
            return Flow::Go;
        }
        if key.key == Key::Tab {
            self.step_focus(!key.modifiers.shift);
            return Flow::Go;
        }
        if !self.has_panel() {
            for (index, page) in PAGES.into_iter().enumerate() {
                if key.is_ctrl(char::from(b'1' + index as u8)) {
                    self.go_to_page(page);
                    self.focus = Focus::Pages;
                    return Flow::Go;
                }
            }
        }
        if key.key == Key::Escape {
            if !self.rings.is_empty() {
                self.answer_ring(false);
            } else if self.is_closing {
                self.keep_open();
            } else if self.draft.is_some() {
                self.close_draft();
            } else {
                return self.close();
            }
            return Flow::Go;
        }
        let activate = matches!(key.key, Key::Enter | Key::Character(' '));
        match self.focus {
            Focus::On(Ctl::Name) => match key.key {
                Key::Enter => self.save_draft(),
                _ => {
                    if self.name.key(&key) == Edited::Text {
                        self.refusal = "";
                    }
                }
            },
            Focus::Pages => {
                let at = PAGES
                    .iter()
                    .position(|page| *page == self.page)
                    .unwrap_or(0);
                match key.key {
                    Key::Up => self.go_to_page(PAGES[at.saturating_sub(1)]),
                    Key::Down => self.go_to_page(PAGES[(at + 1).min(PAGES.len() - 1)]),
                    Key::Character('h') | Key::Character('H') => self.change_hours(),
                    Key::Enter | Key::Right => self.step_focus(true),
                    _ => {}
                }
            }
            Focus::On(ctl) => match (ctl, key.key) {
                (
                    Ctl::HourUp | Ctl::HourDown | Ctl::MinuteUp | Ctl::MinuteDown,
                    Key::Up | Key::Down,
                ) => {
                    let forward =
                        matches!(ctl, Ctl::HourUp | Ctl::MinuteUp) == (key.key == Key::Up);
                    self.step_draft(ctl, forward);
                }
                (Ctl::Up(unit) | Ctl::Down(unit), Key::Up | Key::Down) => {
                    let forward = matches!(ctl, Ctl::Up(_)) == (key.key == Key::Up);
                    self.step_timer(ctl, unit, forward);
                }
                (Ctl::Alarm(index) | Ctl::AlarmOn(index), Key::Up) if index > 0 => {
                    self.focus = Focus::On(Ctl::Alarm(index - 1))
                }
                (Ctl::Alarm(index) | Ctl::AlarmOn(index), Key::Down)
                    if index + 1 < self.alarms.len() =>
                {
                    self.focus = Focus::On(Ctl::Alarm(index + 1));
                }
                (_, Key::Character('h') | Key::Character('H')) if self.draft.is_none() && !self.has_panel() => {
                    self.change_hours()
                }
                _ if activate && self.usable(ctl) => return self.activate(ctl),
                _ => {}
            },
        }
        Flow::Go
    }

    fn mouse_down(&mut self, x: i32, y: i32, clicks: u8, shift: bool) {
        let part = self.part_at(x, y);
        self.pressed = part;
        self.stale = true;
        match part {
            Part::Page(page) => {
                self.go_to_page(page);
                self.focus = Focus::Pages;
            }
            Part::Ctl(Ctl::Name) => {
                self.focus = Focus::On(Ctl::Name);
                self.name.set_focused(true);
                self.name.press(x, clicks, shift);
            }
            Part::Ctl(ctl) if self.usable(ctl) => self.focus = Focus::On(ctl),
            _ => {}
        }
    }

    fn mouse_up(&mut self, x: i32, y: i32) -> Flow {
        let pressed = core::mem::replace(&mut self.pressed, Part::Nothing);
        self.name.release();
        self.stale = true;
        if let (Part::Ctl(ctl), Part::Ctl(over)) = (pressed, self.part_at(x, y))
            && ctl == over
            && ctl != Ctl::Name
            && self.usable(ctl)
        {
            return self.activate(ctl);
        }
        Flow::Go
    }

    /// A key for music comes here while the bell is what was played last: the one for silence is
    /// the first that somebody finds in the dark.
    fn media(&mut self, media: Media) {
        if matches!(media, Media::PlayPause | Media::Stop) && self.is_loud() && !self.is_not_meant() {
            self.answer_ring(false);
        }
    }

    fn mouse_move(&mut self, x: i32, y: i32) {
        if self.name.is_selecting() {
            self.name.drag(x);
            self.stale = true;
            return;
        }
        let part = self.part_at(x, y);
        if part != self.hover {
            self.hover = part;
            self.stale = true;
        }
    }

    fn handle(&mut self, event: WindowEvent) -> Flow {
        match event {
            // The system shuts down, or the user signs out: nobody is asked.
            WindowEvent::Close => return Flow::End,
            // Alt+F4 as well: it was another window that was to be closed.
            WindowEvent::CloseRequest if self.is_not_meant() => self.window.close_declined(),
            WindowEvent::CloseRequest => return self.close(),
            WindowEvent::Media(media) => self.media(media),
            WindowEvent::Resized => {
                let (width, height) = self.window.size();
                self.size = (width as i32, height as i32);
                // Also when things are to look otherwise, or to say something
                // in another language: what the field says while it is empty
                // was given to it in the one before.
                self.name.set_hint(tr(NO_NAME));
                self.stale = true;
            }
            WindowEvent::Focus(focused) => {
                self.focused = focused;
                self.stale = true;
            }
            WindowEvent::Again => {
                if let Some(page) = self.window.asked().as_deref().and_then(Page::named) {
                    test_line!("clock", "is asked for the page {}", page.title());
                    self.go_to_page(page);
                }
            }
            WindowEvent::Key(key) if key.pressed => return self.key(key),
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Left,
                clicks,
                modifiers,
            } if !self.is_not_meant() => self.mouse_down(x, y, clicks, modifiers.shift),
            WindowEvent::MouseMove { x, y } => self.mouse_move(x, y),
            WindowEvent::MouseUp {
                x,
                y,
                button: MouseButton::Left,
            } => return self.mouse_up(x, y),
            WindowEvent::MouseLeave if self.hover != Part::Nothing => {
                self.hover = Part::Nothing;
                self.stale = true;
            }
            _ => {}
        }
        Flow::Go
    }

    /// How long to wait for something to happen before the time is looked
    /// at again.
    fn wait_ms(&self) -> u64 {
        if self.watch.since.is_some() && self.page == Page::Stopwatch && !self.has_panel() {
            FAST_MS
        } else {
            TICK_MS
        }
    }
}

/// Where the program begins.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!(
            "{}",
            tf!(
                "Clock {version} shows the time in a window, and the system has given it none.",
                version = VERSION
            )
        );
        return 1;
    };
    let mut app = App::new(window);
    if let Some(page) = env::arguments().next().and_then(Page::named) {
        app.page = page;
    }
    test_line!(
        "clock",
        "Clock {VERSION} shows hours{}, and counts {} of them",
        if SECONDS {
            ", minutes and seconds"
        } else {
            " and minutes"
        },
        if app.twelve { 12 } else { 24 }
    );
    loop {
        app.tick();
        app.refresh();
        let Some(mut event) = app.window.next_event_timeout(app.wait_ms()) else {
            continue;
        };
        // Everything that has piled up, before the window is drawn again.
        loop {
            if app.handle(event) == Flow::End {
                app.keep_seen();
                return 0;
            }
            match app.window.poll_event() {
                Some(next) => event = next,
                None => break,
            }
        }
    }
}
