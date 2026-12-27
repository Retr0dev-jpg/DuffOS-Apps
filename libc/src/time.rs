//! `time.h`: the time, and dates.
//!
//! The days are counted here and not in the SDK, whose dates begin with 1970 and end long before those that C can
//! say: a program in C calculates with days before that, and with the 400th day of a year.

use core::ffi::{CStr, c_char, c_int};
use core::fmt;

use duffos_sdk::time::{TimeZone, Zone};

use crate::error::{self, EOVERFLOW};
use crate::only::{Place, only};
use crate::print::{Limited, Sink, text_at};
use crate::system;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// The years from which C counts, and from which `time_t` does.
const FIRST_YEAR: i64 = 1900;
/// Room for what a date is written as by `asctime`, also with the longest year, and with the end.
const WRITTEN_BYTES: usize = 64;
/// Room for the name of a zone, such as `+0530`, and its end.
const ZONE_BYTES: usize = 8;

const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
];
/// The days in front of each month, in a year without the 29th of February.
const DAYS_BEFORE: [i64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];

const UNIVERSAL: &CStr = c"UTC";

/// C's `struct tm`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    second: c_int,
    minute: c_int,
    hour: c_int,
    /// Of the month, from 1.
    day: c_int,
    /// From 0.
    month: c_int,
    /// Since 1900.
    year: c_int,
    /// From Sunday, which is 0.
    weekday: c_int,
    /// From 0.
    day_of_year: c_int,
    /// Whether it is summer time. A program that does not know says so with a number below 0.
    summer: c_int,
    /// Seconds that the clock is ahead of universal time.
    ahead: i64,
    /// What the zone is called.
    zone: *const c_char,
}

impl Date {
    pub const NONE: Self = Self {
        second: 0,
        minute: 0,
        hour: 0,
        day: 0,
        month: 0,
        year: 0,
        weekday: 0,
        day_of_year: 0,
        summer: 0,
        ahead: 0,
        zone: core::ptr::null(),
    };

    /// Year, month, day, hour, minute and second, as somebody has put them in.
    #[cfg(test)]
    pub fn of([year, month, day, hour, minute, second]: [c_int; 6]) -> Self {
        Self { second, minute, hour, day, month, year, ..Self::NONE }
    }

    /// Whether all of it is the same but for where the name of the zone is.
    #[cfg(test)]
    pub fn is_the_same(&self, other: &Self) -> bool {
        *self == Self { zone: self.zone, ..*other }
    }
}

only! {
    /// When the program has started, in milliseconds since the system has.
    static STARTED: u64 = 0;
    /// What `gmtime` and `localtime` point at: one for both, as C allows it.
    static DATE: Date = Date::NONE;
    /// What `asctime` points at.
    static WRITTEN: [u8; WRITTEN_BYTES] = [0; WRITTEN_BYTES];
    /// What the zone of the user is called, without summer time and with it: a date points at one of them.
    static ZONES: [[u8; ZONE_BYTES]; 2] = [[0; ZONE_BYTES]; 2];
}

/// Remembers when the program has started, for `clock`.
pub fn begin() {
    // SAFETY: nobody has a reference to it.
    unsafe { STARTED.place().write(system::uptime_ms()) };
}

const fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

/// The days from the first of January 1970 to the first of January of this year, also of one before that.
const fn days_before_year(year: i64) -> i64 {
    /// The days from the year 0 to 1970.
    const TO_1970: i64 = 719_528;
    // How many of these years there were before this one, with the year 0 in them.
    let before = year - 1;
    let leap = before.div_euclid(4) - before.div_euclid(100) + before.div_euclid(400) + 1;
    365 * year + leap - TO_1970
}

const fn days_before_month(year: i64, month: usize) -> i64 {
    DAYS_BEFORE[month] + if month > 1 && is_leap(year) { 1 } else { 0 }
}

/// What a clock goes by at some moment.
struct Rule {
    /// How many seconds it is ahead of universal time.
    ahead: i64,
    /// Whether that is summer time.
    is_summer: bool,
    /// What it is called.
    name: *const c_char,
}

/// The clock that is always right with universal time.
const UNIVERSAL_CLOCK: Rule = Rule { ahead: 0, is_summer: false, name: UNIVERSAL.as_ptr() };

/// What the clock of the user, who lives in `zone`, goes by at a moment: in the summer that can be something else than in the
/// winter. The rules are those that hold today, in every year from 1970 on.
fn rule_at(zone: &TimeZone, moment: i64) -> Rule {
    let ahead = zone.zone_at(moment).unwrap_or(Zone::UTC);
    let is_summer = matches!(zone, TimeZone::Place(place) if ahead != place.standard);
    if ahead == Zone::UTC && !is_summer {
        return UNIVERSAL_CLOCK;
    }
    // SAFETY: the reference is gone when the function is left. What is written is the same each time as long as the user
    // does not change the zone.
    let room = unsafe { &mut (*ZONES.place())[usize::from(is_summer)] };
    let name = room.as_ptr().cast();
    let mut text = Limited::new(room);
    let _ = fmt::write(&mut text, format_args!("{}", Ahead { seconds: ahead.seconds(), is_short: true }));
    text.finish();
    Rule { ahead: ahead.seconds(), is_summer, name }
}

/// The moment at which the clock of the user, who lives in `zone`, shows a date. In autumn it shows one hour twice, and in spring
/// it leaves one out. So a date can say by `summer` which clock it means, and is believed on any day: noon without summer time
/// is one o'clock in July. If it does not know, that is found out here, and of the hour there is twice it is the first.
fn moment_in(zone: &TimeZone, date: &Date) -> i64 {
    let shown = moment_of(date);
    match zone {
        TimeZone::Place(place) => match date.summer {
            ..0 => place.utc_of(shown),
            0 => shown - place.standard.seconds(),
            _ => shown - place.in_summer().seconds(),
        },
        zone => shown - zone.zone_at(shown).unwrap_or(Zone::UTC).seconds(),
    }
}

/// `+0130`: how far a clock is ahead. In the short form without the minutes if there are none, which is what the tables
/// of zones have for those without a name.
struct Ahead {
    seconds: i64,
    is_short: bool,
}

impl fmt::Display for Ahead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.seconds < 0 { '-' } else { '+' };
        let minutes = self.seconds.unsigned_abs() / MINUTE as u64;
        write!(f, "{sign}{:02}", minutes / 60)?;
        if self.is_short && minutes.is_multiple_of(60) { Ok(()) } else { write!(f, "{:02}", minutes % 60) }
    }
}

/// The date of a moment for a clock that goes by this. Nothing if its year has no room in an `int`.
fn date_of(moment: i64, Rule { ahead, is_summer, name }: Rule) -> Option<Date> {
    let shown = moment.checked_add(ahead)?;
    let (days, seconds) = (shown.div_euclid(DAY), shown.rem_euclid(DAY));
    // Four centuries have a whole number of days, so this year is right, or it is the next one.
    const CENTURIES: i64 = 146_097;
    let guess = 1970 + days.div_euclid(CENTURIES) * 400 + days.rem_euclid(CENTURIES) / 366;
    let mut year = guess;
    while days_before_year(year + 1) <= days {
        year += 1;
    }
    let day_of_year = days - days_before_year(year);
    let month = (1..12).rev().find(|month| days_before_month(year, *month) <= day_of_year).unwrap_or(0);
    // The first day of 1970 was a Thursday.
    let weekday = (days + 4).rem_euclid(7);
    Some(Date {
        second: (seconds % MINUTE) as c_int,
        minute: (seconds % HOUR / MINUTE) as c_int,
        hour: (seconds / HOUR) as c_int,
        day: (day_of_year - days_before_month(year, month) + 1) as c_int,
        month: month as c_int,
        year: c_int::try_from(year - FIRST_YEAR).ok()?,
        weekday: weekday as c_int,
        day_of_year: day_of_year as c_int,
        summer: is_summer.into(),
        ahead,
        zone: name,
    })
}

/// The moment that a date stands for on a clock that is right with universal time. The month and all the others may be
/// more, or less, than there are: the day before the first is the last one of the month before. No sum of numbers of
/// an `int` is too large for this.
pub fn moment_of(date: &Date) -> i64 {
    let year = FIRST_YEAR + i64::from(date.year) + i64::from(date.month).div_euclid(12);
    let month = date.month.rem_euclid(12) as usize;
    let days = days_before_year(year) + days_before_month(year, month) + i64::from(date.day) - 1;
    days * DAY + i64::from(date.hour) * HOUR + i64::from(date.minute) * MINUTE + i64::from(date.second)
}

/// Puts a date where `gmtime` and `localtime` have it.
fn show(date: Option<Date>) -> *mut Date {
    let Some(date) = date else {
        error::set(EOVERFLOW);
        return core::ptr::null_mut();
    };
    // SAFETY: nobody has a reference to it.
    unsafe { DATE.place().write(date) };
    DATE.place()
}

/// The part of a name that is shown for this number, and a question mark for one that has no name.
fn name(names: &[&'static str], number: c_int, letters: usize) -> &'static str {
    let name = usize::try_from(number).ok().and_then(|number| names.get(number)).copied().unwrap_or("?");
    name.get(..letters).unwrap_or(name)
}

/// The number of the week by ISO 8601 and the year it belongs to, which can be the one before or the next: the first week is the one
/// that has the first Thursday in it.
fn week_of(date: &Date) -> (i64, i64) {
    let year = FIRST_YEAR + i64::from(date.year);
    // From Monday, which is 0 here.
    let weekday = i64::from(date.weekday).wrapping_add(6).rem_euclid(7);
    let day = i64::from(date.day_of_year);
    // The Thursday of this week, as a day of this year.
    let thursday = day - weekday + 3;
    let days_of = |year| 365 + i64::from(is_leap(year));
    match () {
        () if thursday < 0 => (year - 1, (thursday + days_of(year - 1)) / 7 + 1),
        () if thursday >= days_of(year) => (year + 1, 1),
        () => (year, thursday / 7 + 1),
    }
}

/// Writes one part of a date. `false` for a letter that stands for nothing.
fn show_part(to: &mut Limited<'_>, date: &Date, letter: u8) -> Result<bool, fmt::Error> {
    use fmt::Write;
    let year = FIRST_YEAR + i64::from(date.year);
    let hour_of_twelve = match i64::from(date.hour).rem_euclid(12) {
        0 => 12,
        hour => hour,
    };
    // Which week of the year this is if the first one begins with the first of these days.
    let week_from = |first: i64| {
        let since = (i64::from(date.weekday) - first).rem_euclid(7);
        (i64::from(date.day_of_year) + 7 - since) / 7
    };
    match letter {
        b'a' => to.write_str(name(&WEEKDAYS, date.weekday, 3))?,
        b'A' => to.write_str(name(&WEEKDAYS, date.weekday, usize::MAX))?,
        b'b' | b'h' => to.write_str(name(&MONTHS, date.month, 3))?,
        b'B' => to.write_str(name(&MONTHS, date.month, usize::MAX))?,
        b'c' => parts(to, date, b"%a %b %e %H:%M:%S %Y")?,
        b'C' => write!(to, "{:02}", year.div_euclid(100))?,
        b'd' => write!(to, "{:02}", date.day)?,
        b'D' | b'x' => parts(to, date, b"%m/%d/%y")?,
        b'e' => write!(to, "{:2}", date.day)?,
        b'F' => parts(to, date, b"%Y-%m-%d")?,
        b'g' => write!(to, "{:02}", week_of(date).0.rem_euclid(100))?,
        b'G' => write!(to, "{}", week_of(date).0)?,
        b'H' => write!(to, "{:02}", date.hour)?,
        b'I' => write!(to, "{hour_of_twelve:02}")?,
        b'j' => write!(to, "{:03}", i64::from(date.day_of_year) + 1)?,
        b'm' => write!(to, "{:02}", i64::from(date.month) + 1)?,
        b'M' => write!(to, "{:02}", date.minute)?,
        b'n' => to.write_str("\n")?,
        b'p' => to.write_str(if date.hour >= 12 { "PM" } else { "AM" })?,
        b'r' => parts(to, date, b"%I:%M:%S %p")?,
        b'R' => parts(to, date, b"%H:%M")?,
        b's' => write!(to, "{}", moment_in(&system::zone(), date))?,
        b'S' => write!(to, "{:02}", date.second)?,
        b't' => to.write_str("\t")?,
        b'T' | b'X' => parts(to, date, b"%H:%M:%S")?,
        b'u' => write!(to, "{}", if date.weekday == 0 { 7 } else { date.weekday })?,
        b'U' => write!(to, "{:02}", week_from(0))?,
        b'V' => write!(to, "{:02}", week_of(date).1)?,
        b'w' => write!(to, "{}", date.weekday)?,
        b'W' => write!(to, "{:02}", week_from(1))?,
        b'y' => write!(to, "{:02}", year.rem_euclid(100))?,
        b'Y' => write!(to, "{year}")?,
        // A date that the program has made itself need not say of any zone.
        b'z' if date.summer >= 0 => write!(to, "{}", Ahead { seconds: date.ahead, is_short: false })?,
        b'Z' if !date.zone.is_null() => {
            // SAFETY: the zone of a date is a text, or nothing.
            to.put(unsafe { text_at(date.zone) });
        }
        b'z' | b'Z' => {}
        b'%' => to.write_str("%")?,
        _ => return Ok(false),
    }
    Ok(true)
}

/// Writes a date as `pattern` says it. The names are those of the locale "C", the only one there is.
fn parts(to: &mut Limited<'_>, date: &Date, pattern: &[u8]) -> fmt::Result {
    let mut rest = pattern;
    while let Some(at) = rest.iter().position(|byte| *byte == b'%') {
        to.put(&rest[..at]);
        rest = &rest[at..];
        // `E` and `O` ask for the years and the digits of other peoples, which this locale has not.
        let skipped = if matches!(rest.get(1), Some(b'E' | b'O')) { 2 } else { 1 };
        let Some(letter) = rest.get(skipped) else { break };
        if !show_part(to, date, *letter)? {
            // What stands for nothing stays as it is.
            to.put(&rest[..=skipped]);
        }
        rest = &rest[skipped + 1..];
    }
    to.put(rest);
    Ok(())
}

exported! {
    /// How long the program has run, in millionths of a second, by the clock on the wall: DuffOS does not tell a program how
    /// much of the processor it had.
    fn clock() -> i64 {
        // SAFETY: nobody has a reference to it.
        let started = unsafe { STARTED.place().read() };
        (system::uptime_ms() - started) as i64 * 1000
    }

    /// The seconds since the start of 1970, or -1 on a computer that does not know the time.
    fn time(result: *mut i64) -> i64 {
        let now = system::utc().map_or(-1, |seconds| seconds as i64);
        if !result.is_null() {
            // SAFETY: the caller has a number there.
            unsafe { result.write(now) };
        }
        now
    }

    fn difftime(end: i64, start: i64) -> f64 {
        end.wrapping_sub(start) as f64
    }

    /// The moment of a date by the clock of the user, which is put in order on the way: the 32nd of January becomes the first
    /// of February, and `tm_isdst` says whether there is summer time then ([`moment_in`]).
    fn mktime(date: *mut Date) -> i64 {
        // SAFETY: the caller's promise.
        let date = unsafe { &mut *date };
        let zone = system::zone();
        let moment = moment_in(&zone, date);
        match date_of(moment, rule_at(&zone, moment)) {
            Some(right) => {
                *date = right;
                moment
            }
            None => {
                error::set(EOVERFLOW);
                -1
            }
        }
    }

    /// The date of a moment in universal time.
    fn gmtime(moment: *const i64) -> *mut Date {
        // SAFETY: the caller's promise.
        show(date_of(unsafe { moment.read() }, UNIVERSAL_CLOCK))
    }

    /// The date of a moment by the clock of the user.
    fn localtime(moment: *const i64) -> *mut Date {
        // SAFETY: the caller's promise.
        let moment = unsafe { moment.read() };
        show(date_of(moment, rule_at(&system::zone(), moment)))
    }

    /// A date as a line: `Sat Dec 26 23:14:00 2026`.
    fn asctime(date: *const Date) -> *mut c_char {
        // SAFETY: the caller's promise, and nobody has a reference to the room.
        let (date, room) = unsafe { (&*date, &mut *WRITTEN.place()) };
        let mut text = Limited::new(room);
        // Nothing here can fail but the text, which takes everything.
        let _ = parts(&mut text, date, b"%a %b %e %H:%M:%S %Y\n");
        text.finish();
        WRITTEN.place().cast()
    }

    fn ctime(moment: *const i64) -> *mut c_char {
        // SAFETY: the caller's promise.
        unsafe {
            let date = localtime(moment);
            if date.is_null() { core::ptr::null_mut() } else { asctime(date) }
        }
    }

    /// Writes a date as the program wants it. Answers how many bytes that are, or 0 if there is no room for all of them.
    fn strftime(to: *mut c_char, bytes: usize, pattern: *const c_char, date: *const Date) -> usize {
        if bytes == 0 {
            return 0;
        }
        // As with `snprintf`: some programs say that there is as much room as anybody can count.
        let bytes = bytes.min(c_int::MAX as usize + 1);
        // SAFETY: the caller's promise.
        let (room, pattern, date) = unsafe { (core::slice::from_raw_parts_mut(to.cast::<u8>(), bytes), text_at(pattern), &*date) };
        let mut text = Limited::new(room);
        let _ = parts(&mut text, date, pattern);
        let is_all = text.holds_all();
        let length = text.finish();
        if is_all { length } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::with;

    fn shown(pattern: &CStr, date: &Date) -> String {
        let mut room = [0u8; 100];
        // SAFETY: room of that size, a pattern and a date.
        let count = unsafe { strftime(room.as_mut_ptr().cast(), room.len(), pattern.as_ptr(), date) };
        String::from_utf8(room[..count].to_vec()).unwrap()
    }

    #[test]
    fn a_moment_is_a_date_and_the_other_way_round() {
        // SAFETY: here and below, numbers and dates go in, and dates and texts of the library come out.
        unsafe {
            let moment = 1_798_326_840;
            let date = *gmtime(&raw const moment);
            assert_eq!(shown(c"%F %T %a %j %V %Z %z", &date), "2026-12-26 23:14:00 Sat 360 52 UTC +0000");
            assert_eq!(CStr::from_ptr(asctime(&raw const date)), c"Sat Dec 26 23:14:00 2026\n");
            assert_eq!(CStr::from_ptr(ctime(&raw const moment)), c"Sat Dec 26 23:14:00 2026\n");
            // The 60th of January at 25 o'clock.
            let mut other = Date::of([124, 0, 60, 25, 0, 0]);
            assert_eq!(mktime(&raw mut other), 1_709_254_800);
            assert_eq!(shown(c"%F %R, %A", &other), "2024-03-01 01:00, Friday");
            assert_eq!(difftime(10, 13), -3.0);
            // A year for which there is no room.
            let last = i64::MAX;
            assert_eq!((gmtime(&raw const last), error::get()), (core::ptr::null_mut(), EOVERFLOW));
        }
    }

    #[test]
    fn the_clock_of_the_user_can_be_ahead_or_behind() {
        let moment = 1_709_254_800;
        for (ahead, wanted) in [(60, "02:00 +01 +0100"), (-570, "15:30 -0930 -0930"), (345, "06:45 +0545 +0545"), (0, "01:00 UTC +0000")] {
            with(|system| system.zone = TimeZone::Fixed(Zone(ahead)));
            // SAFETY: as above.
            unsafe {
                let mut date = *localtime(&raw const moment);
                assert_eq!(shown(c"%R %Z %z", &date), wanted);
                assert_eq!(mktime(&raw mut date), moment);
                assert_eq!(shown(c"%R %Z %z %s", &date), format!("{wanted} {moment}"));
            }
        }
    }

    /// The date that the clock of the user shows at a moment, as one of a program's own.
    fn local(moment: i64) -> Date {
        // SAFETY: as above.
        unsafe { *localtime(&raw const moment) }
    }

    /// The moment of a date, of which the program says by `summer` whether it means summer time, and the date as it is then.
    fn made(parts: [c_int; 6], summer: c_int) -> (i64, String) {
        let mut date = Date { summer, ..Date::of(parts) };
        // SAFETY: as above.
        let moment = unsafe { mktime(&raw mut date) };
        assert!(local(moment).is_the_same(&date));
        (moment, format!("{} {}", shown(c"%F %T %Z", &date), date.summer))
    }

    /// In Rome the clocks go from two to three o'clock on the 29th of March 2026, and from three back to two on the 25th of October.
    #[test]
    fn the_clock_of_the_user_has_summer_time_by_the_moment_and_not_by_today() {
        with(|system| system.zone = TimeZone::parse("Rome").unwrap());
        const SPRING: i64 = 1_774_746_000;
        const AUTUMN: i64 = 1_792_890_000;
        for (moment, wanted) in [
            (SPRING - 1, "2026-03-29 01:59:59 +01 +0100 0"),
            (SPRING, "2026-03-29 03:00:00 +02 +0200 1"),
            (AUTUMN - 1, "2026-10-25 02:59:59 +02 +0200 1"),
            (AUTUMN, "2026-10-25 02:00:00 +01 +0100 0"),
        ] {
            let mut date = local(moment);
            assert_eq!(format!("{} {}", shown(c"%F %T %Z %z", &date), date.summer), wanted);
            // What `localtime` says `mktime` takes back, also in the hour there is twice.
            assert_eq!(shown(c"%s", &date), moment.to_string());
            // SAFETY: as above.
            assert_eq!(unsafe { mktime(&raw mut date) }, moment);
        }
        // A date from the winter keeps the name of its zone when somebody asks for one from the summer.
        let winter = local(SPRING - 1);
        assert_eq!((shown(c"%Z", &local(SPRING)), shown(c"%Z", &winter)), ("+02".into(), "+01".into()));

        // Whoever does not know whether it is summer hears it, in winter as in summer.
        assert_eq!(made([126, 0, 15, 12, 0, 0], -1), (1_768_474_800, "2026-01-15 12:00:00 +01 0".into()));
        assert_eq!(made([126, 6, 1, 12, 0, 0], -1), (1_782_900_000, "2026-07-01 12:00:00 +02 1".into()));
        // Whoever says something that is not so means the same moment by the other clock.
        assert_eq!(made([126, 6, 1, 12, 0, 0], 0), (1_782_903_600, "2026-07-01 13:00:00 +02 1".into()));
        assert_eq!(made([126, 0, 15, 12, 0, 0], 1), (1_768_471_200, "2026-01-15 11:00:00 +01 0".into()));
        // The hour there is twice: the first one, unless somebody means the second one.
        assert_eq!(made([126, 9, 25, 2, 30, 0], -1), (AUTUMN - 1800, "2026-10-25 02:30:00 +02 1".into()));
        assert_eq!(made([126, 9, 25, 2, 30, 0], 1), (AUTUMN - 1800, "2026-10-25 02:30:00 +02 1".into()));
        assert_eq!(made([126, 9, 25, 2, 30, 0], 0), (AUTUMN + 1800, "2026-10-25 02:30:00 +01 0".into()));
        // The hour there is not: the one in its place.
        assert_eq!(made([126, 2, 29, 2, 30, 0], -1), (SPRING + 1800, "2026-03-29 03:30:00 +02 1".into()));
        // A day later by the calendar is an hour less on the day on which the clocks go forward.
        assert_eq!(made([126, 2, 29, 12, 0, 0], -1).0 - made([126, 2, 28, 12, 0, 0], -1).0, DAY - HOUR);

        // London has universal time in winter only, and Phoenix never has another one.
        with(|system| system.zone = TimeZone::parse("London").unwrap());
        assert_eq!([local(AUTUMN - 1), local(AUTUMN)].map(|date| shown(c"%R %Z %z", &date)), ["01:59 +01 +0100", "01:00 UTC +0000"]);
        with(|system| system.zone = TimeZone::parse("Phoenix").unwrap());
        assert_eq!(made([126, 6, 1, 12, 0, 0], 1), (1_782_932_400, "2026-07-01 12:00:00 -07 0".into()));
    }

    #[test]
    fn numbers_without_a_name_and_letters_without_a_meaning_do_no_harm() {
        let mut date = Date::of([99, 12, 31, 12, 0, 0]);
        date.weekday = -1;
        assert_eq!(shown(c"%a %B %q %Oq %E", &date), "? ? %q %Oq %E");
        assert_eq!(shown(c"%Z|%", &date), "|%");
        // SAFETY: no room at all, or not enough of it.
        unsafe {
            let mut room = [1u8; 4];
            assert_eq!(strftime(room.as_mut_ptr().cast(), 4, c"%Y".as_ptr(), &raw const date), 0);
            assert_eq!(strftime(core::ptr::null_mut(), 0, c"%Y".as_ptr(), &raw const date), 0);
            // And as much as can be said.
            assert_eq!((strftime(room.as_mut_ptr().cast(), usize::MAX, c"%d".as_ptr(), &raw const date), &room[..3]), (2, b"31\0".as_slice()));
        }
    }

    #[test]
    fn the_clock_counts_from_the_start_of_the_program() {
        with(|system| system.now_ms = 5000);
        begin();
        with(|system| system.now_ms = 7500);
        let mut now = 0;
        // SAFETY: a place for a number, or none.
        unsafe {
            assert_eq!(clock(), 2_500_000);
            assert_eq!((time(&raw mut now), time(core::ptr::null_mut())), (1_000_000_007, 1_000_000_007));
        }
        assert_eq!(now, 1_000_000_007);
    }
}
