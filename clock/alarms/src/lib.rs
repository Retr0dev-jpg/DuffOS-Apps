//! When an alarm of Clock rings: everything about it that needs no window, so that it can be
//! tested on the build machine.
//!
//! An [`Alarm`] rings when the clock of the computer shows its time. The clock does not go
//! evenly, though: summer time begins and leaves an hour out, or ends and shows one twice;
//! somebody sets it, or a time server does; and the computer can be off, asleep or too busy
//! for a minute. So nobody asks whether it is seven now. A [`Keeper`] knows what the clock
//! has shown before and answers what it has gone past since ([`Keeper::look`]):
//!
//! * What was due up to [`LATEST`] minutes ago rings, late: an alarm for half past two rings
//!   at three in the night in which the clock goes from two to three.
//! * What was due longer ago is [`What::Missed`]. The user is told that it did not ring, and
//!   when it should have.
//! * An alarm rings once for a minute of a day, also if the clock shows that minute again
//!   because summer time ends, or because a time server has corrected it by a little.
//! * Whoever sets the clock back wants what comes then, also a minute in which an alarm has rung
//!   already: he may only have tried whether it does. And a clock that was wrong for a while and
//!   is put right has not gone past anything ([`Keeper::look`]).
//! * Nothing rings when Clock is opened, but for what is due in this very minute: the user is
//!   there, and is told what he has missed ([`Keeper::open`]).

#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// The longest name of an alarm, in characters.
pub const MAX_NAME: usize = 32;
/// How long "Snooze" can put an alarm off, in minutes.
pub const SNOOZES: [u8; 3] = [5, 10, 15];
/// An alarm rings this many minutes after its time at the latest. It is what the clock leaves
/// out at most when summer time begins.
pub const LATEST: i64 = 60;
/// A time server corrects the clock by so many minutes at most. More is somebody who sets it, or
/// a computer whose clock had stopped.
const CORRECTION: i64 = 5;

const HOUR: i64 = 60;
const DAY: i64 = 24 * HOUR;
/// This was written in 2026. A clock that shows less has no battery, and nobody has set it yet: what
/// it shows says nothing about the alarms.
const WRITTEN: Minute = Minute(day_number(2026, 1, 1) * DAY);

/// A minute of a day, as the clock of the computer shows it: how many there were since the
/// beginning of 1970, if no hour had ever been left out or shown twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Minute(i64);

/// The number of a day since the beginning of 1970. The year is counted from March on, so that
/// the odd day of a leap year is its last one.
const fn day_number(year: i64, month: i64, day: i64) -> i64 {
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let leaps = year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
    year * 365 + leaps + (month * 153 + 2) / 5 + day - 1 - 719_468
}

impl Minute {
    pub fn new(year: u16, month: u8, day: u8, hour: u8, minute: u8) -> Self {
        let day = day_number(year.into(), month.into(), day.into());
        Self(day * DAY + i64::from(hour) * HOUR + i64::from(minute))
    }

    /// So many minutes later.
    pub fn after(self, minutes: i64) -> Self {
        Self(self.0 + minutes)
    }

    /// The minute of the day.
    fn of_day(self) -> i64 {
        self.0.rem_euclid(DAY)
    }

    /// The day of the week, from Monday.
    pub fn weekday(self) -> usize {
        // The first day of 1970 was a Thursday.
        (self.0.div_euclid(DAY) + 3).rem_euclid(7) as usize
    }

    /// Reads what [`Minute`] writes. `None` for anything else.
    pub fn parse(text: &str) -> Option<Self> {
        let (date, time) = text.trim().split_once(' ')?;
        let mut date = date.splitn(3, '-');
        let (year, month) = (date.next()?.parse::<u16>().ok()?, date.next()?.parse::<u8>().ok()?);
        let day = date.next()?.parse::<u8>().ok()?;
        let (hour, minute) = time_of(time)?;
        let read = Self::new(year, month, day, hour, minute);
        // A day there is not, such as the 31st of June, is another one when it is written again.
        (format!("{read}") == text.trim()).then_some(read)
    }
}

/// Written as it is kept: `2026-07-01 10:20`.
impl fmt::Display for Minute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The way back from the number of a day, through the 400 years after which the calendar
        // comes again.
        let days = self.0.div_euclid(DAY) + 719_468;
        let of_era = days.rem_euclid(146_097);
        let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let from_march = (5 * of_year + 2) / 153;
        let day = of_year - (153 * from_march + 2) / 5 + 1;
        let month = if from_march < 10 { from_march + 3 } else { from_march - 9 };
        let year = days.div_euclid(146_097) * 400 + year_of_era + i64::from(month <= 2);
        let minute = self.of_day();
        write!(f, "{year:04}-{month:02}-{day:02} {:02}:{:02}", minute / HOUR, minute % HOUR)
    }
}

/// Reads a time of the day, `07:00`.
fn time_of(text: &str) -> Option<(u8, u8)> {
    let (hour, minute) = text.split_once(':')?;
    let (hour, minute) = (hour.parse::<u8>().ok()?, minute.parse::<u8>().ok()?);
    (hour < 24 && minute < 60).then_some((hour, minute))
}

/// An alarm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alarm {
    pub hour: u8,
    pub minute: u8,
    pub name: String,
    /// The days it rings on, from Monday; none: once.
    pub days: [bool; 7],
    /// How long "Snooze" puts it off, in minutes.
    pub snooze: u8,
    pub on: bool,
    /// The minute it was last due in, whether it rang then or was missed. It is not kept: a
    /// clock that shows an hour twice does so while Clock is open or before.
    was_due: Option<Minute>,
}

impl Alarm {
    /// An alarm that is on.
    pub fn new(hour: u8, minute: u8, name: String, days: [bool; 7], snooze: u8) -> Self {
        Self { hour, minute, name, days, snooze, on: true, was_due: None }
    }

    /// Turns it on or off. One that is turned on begins anew: if the clock shows a minute again
    /// in which it has rung already, it rings again.
    pub fn turn(&mut self, on: bool) {
        self.on = on;
        self.was_due = None;
    }

    /// Whether it rings once, and is off then.
    pub fn is_once(&self) -> bool {
        !self.days.contains(&true)
    }

    pub fn time(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    fn of_day(&self) -> i64 {
        i64::from(self.hour) * HOUR + i64::from(self.minute)
    }

    /// The alarm as an item of the list in the registry: `07:00 1111100 5 on Work`.
    pub fn item(&self) -> String {
        let days: String = self.days.iter().map(|day| if *day { '1' } else { '0' }).collect();
        let state = if self.on { "on" } else { "off" };
        String::from(format!("{} {days} {} {state} {}", self.time(), self.snooze, self.name).trim_end())
    }

    /// Reads an item of the list; `None` for one that is not an alarm.
    pub fn parse(item: &str) -> Option<Alarm> {
        let mut parts = item.trim().splitn(5, ' ');
        let (hour, minute) = time_of(parts.next()?)?;
        let days = parts.next()?;
        if days.len() != 7 || !days.bytes().all(|byte| byte == b'0' || byte == b'1') {
            return None;
        }
        let mut set = [false; 7];
        for (day, byte) in set.iter_mut().zip(days.bytes()) {
            *day = byte == b'1';
        }
        let snooze = parts.next()?.parse::<u8>().ok().filter(|snooze| SNOOZES.contains(snooze))?;
        let on = match parts.next()? {
            "on" => true,
            "off" => false,
            _ => return None,
        };
        let name: String = parts.next().unwrap_or("").trim().chars().take(MAX_NAME).collect();
        Some(Alarm { on, ..Alarm::new(hour, minute, name, set, snooze) })
    }

    /// In how many minutes the alarm rings next; `None` while it is off.
    pub fn minutes_until(&self, now: Minute) -> Option<i64> {
        if !self.on {
            return None;
        }
        (0..8).find_map(|ahead| {
            let wait = ahead * DAY + self.of_day() - now.of_day();
            (wait > 0 && self.is_on(now.after(wait).weekday())).then_some(wait)
        })
    }

    fn is_on(&self, weekday: usize) -> bool {
        self.is_once() || self.days[weekday]
    }

    /// When it was due after `from` and up to `to`: the last time of several, and the first one
    /// if it rings once, because it was off from then on.
    fn due_between(&self, from: Minute, to: Minute) -> Option<Minute> {
        let on = |day: i64| Minute(day * DAY + self.of_day());
        let (first, last) = (from.0.div_euclid(DAY), to.0.div_euclid(DAY));
        let is_due = |at: &Minute| *at > from && *at <= to && self.is_on(at.weekday());
        if self.is_once() {
            // On the day of `from`, or if that was over, on the next one.
            return [first, first + 1].into_iter().map(on).find(is_due);
        }
        // Whatever the days are, the last eight have one of them.
        (first.max(last - 7)..=last).rev().map(on).find(is_due)
    }
}

/// What became of an alarm that was due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// It rings now.
    Rings,
    /// It did not ring, and does not any more.
    Missed,
}

/// An alarm that was due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Due {
    /// Its place in the list.
    pub index: usize,
    /// When that was.
    pub at: Minute,
    pub what: What,
}

/// What the clock of the computer shows, and universal time with it. That one goes on evenly when
/// summer time begins or ends, and does not when somebody sets the clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub shows: Minute,
    pub universal: Minute,
}

/// Goes along with the clock of the computer, and says which alarms are due.
#[derive(Clone, Copy, Debug)]
pub struct Keeper {
    /// What the clock showed when it was last looked at.
    seen: Reading,
    /// What it had shown before it was set back, until it has come there again: the alarms were
    /// looked after until then.
    left: Option<Minute>,
}

impl Keeper {
    /// Clock was opened. `seen` is what an earlier run has kept of [`Keeper::seen`], if there was
    /// one: what was due since then, while Clock was closed, was missed.
    pub fn open(now: Reading, seen: Option<Minute>, alarms: &mut [Alarm]) -> (Self, Vec<Due>) {
        let seen = seen.filter(|seen| *seen >= WRITTEN);
        // An earlier run can have seen a later time: the clock was wrong then, or is now.
        let from = seen.filter(|seen| *seen <= now.shows).unwrap_or(now.shows.after(-1));
        let left = seen.filter(|seen| *seen > now.shows);
        (Self { seen: now, left }, due(from, now.shows, alarms, 0))
    }

    /// What is due now that was not before. An alarm that rings once is off afterwards.
    pub fn look(&mut self, now: Reading, alarms: &mut [Alarm]) -> Vec<Due> {
        let before = core::mem::replace(&mut self.seen, now);
        let gone = now.shows.0 - before.shows.0;
        if gone == 0 {
            return Vec::new();
        }
        if gone < 0 {
            let is_the_hour_again = -gone <= LATEST && now.universal.0 + CORRECTION >= before.universal.0;
            if -gone > CORRECTION && !is_the_hour_again {
                self.left = Some(before.shows);
                for alarm in &mut *alarms {
                    alarm.was_due = None;
                }
            }
            // Only this minute is new.
            return due(now.shows.after(-1), now.shows, alarms, LATEST);
        }
        let left = self.left.filter(|left| *left <= now.shows);
        let from = match left {
            // A clock that goes back to where it was, or past that, has shown a wrong time in between.
            Some(left) if gone > CORRECTION => left,
            // One that is right for the first time has gone past nothing anybody knows of.
            _ if before.shows < WRITTEN && now.shows >= WRITTEN => now.shows.after(-1),
            _ => before.shows,
        };
        if left.is_some() {
            self.left = None;
        }
        due(from, now.shows, alarms, LATEST)
    }

    /// Until when the alarms were looked after, for the next run ([`Keeper::open`]): what the clock
    /// showed when it was last looked at, or before it lost its time.
    pub fn seen(&self) -> Minute {
        let shows = self.seen.shows;
        if shows < WRITTEN { self.left.unwrap_or(shows) } else { shows }
    }
}

/// The alarms that were due after `from` and up to `now`. One that was due more than `latest`
/// minutes ago was missed.
fn due(from: Minute, now: Minute, alarms: &mut [Alarm], latest: i64) -> Vec<Due> {
    let mut found = Vec::new();
    for (index, alarm) in alarms.iter_mut().enumerate().filter(|(_, alarm)| alarm.on) {
        let Some(at) = alarm.due_between(from, now).filter(|at| alarm.was_due != Some(*at)) else {
            continue;
        };
        alarm.was_due = Some(at);
        if alarm.is_once() {
            alarm.on = false;
        }
        let what = if now.0 - at.0 <= latest { What::Rings } else { What::Missed };
        found.push(Due { index, at, what });
    }
    found
}

/// How loud it rings after so many milliseconds, 0 to 100: it begins softly, and is as loud as
/// it gets after half a minute.
pub fn loudness(ms: u64) -> u8 {
    const SOFT: u64 = 30;
    const RISES_MS: u64 = 30_000;
    (SOFT + (100 - SOFT) * ms.min(RISES_MS) / RISES_MS) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAILY: [bool; 7] = [true; 7];
    const ONCE: [bool; 7] = [false; 7];
    /// Monday to Friday.
    const WORK: [bool; 7] = [true, true, true, true, true, false, false];

    fn at(text: &str) -> Minute {
        Minute::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    /// A clock that shows this, `ahead` minutes ahead of universal time.
    fn reading(shows: Minute, ahead: i64) -> Reading {
        Reading { shows, universal: shows.after(-ahead) }
    }

    /// The same where it goes by universal time.
    fn now(text: &str) -> Reading {
        reading(at(text), 0)
    }

    fn alarm(time: &str, days: [bool; 7]) -> Alarm {
        let (hour, minute) = time_of(time).unwrap();
        Alarm::new(hour, minute, String::from("Tea"), days, 5)
    }

    /// What is due, in words: "02:30 rings".
    fn words(due: &[Due]) -> Vec<String> {
        due.iter()
            .map(|due| match due.what {
                What::Rings => format!("{} rings", due.at),
                What::Missed => format!("{} missed", due.at),
            })
            .collect()
    }

    /// Goes along with a clock that shows these times one after the other.
    fn along(keeper: &mut Keeper, times: impl IntoIterator<Item = Reading>, alarms: &mut [Alarm]) -> Vec<String> {
        times.into_iter().flat_map(|now| words(&keeper.look(now, alarms))).collect()
    }

    fn every_minute(from: &str, to: &str) -> impl Iterator<Item = Reading> + use<> {
        every_minute_ahead(0, from, to)
    }

    fn every_minute_ahead(ahead: i64, from: &str, to: &str) -> impl Iterator<Item = Reading> + use<> {
        (at(from).0..=at(to).0).map(move |minute| reading(Minute(minute), ahead))
    }

    #[test]
    fn a_minute_is_written_and_read() {
        for (text, number, weekday) in [
            ("1970-01-01 00:00", 0, 3),
            ("1969-12-31 23:59", -1, 2),
            ("2000-02-29 12:00", 15_863_760, 1),
            ("2026-07-01 10:20", 29_715_020, 2),
            ("2027-03-28 02:30", 30_103_350, 6),
        ] {
            assert_eq!((at(text).0, at(text).weekday()), (number, weekday), "{text}");
            assert_eq!(format!("{}", Minute(number)), text);
        }
        // Every day of 400 years follows the one before.
        let first = day_number(1899, 12, 31);
        for day in 0..146_097 {
            let text = format!("{}", Minute((first + day) * DAY));
            assert_eq!(at(&text).0, (first + day) * DAY, "{text}");
        }
        for wrong in ["", "2026-07-01", "2026-06-31 10:20", "2026-07-01 24:00", "2026-7-1 10:20", "2026-07-01 10:20:30", "tea 1 2"] {
            assert_eq!(Minute::parse(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn an_alarm_is_kept_as_one_line() {
        for item in ["07:00 1111100 5 on Work", "23:30 0000000 15 off", "08:15 1011010 10 on Medicine before lunch"] {
            assert_eq!(Alarm::parse(item).unwrap().item(), item);
        }
        for wrong in [
            "",
            "07:00",
            "24:00 1111100 5 on",
            "07:60 1111100 5 on",
            "07:00 111110 5 on",
            "07:00 1111102 5 on",
            "07:00 1111100 7 on",
            "07:00 1111100 5 perhaps",
        ] {
            assert_eq!(Alarm::parse(wrong), None, "{wrong:?}");
        }
        let long = format!("07:00 0000000 5 on {}", "x".repeat(50));
        assert_eq!(Alarm::parse(&long).unwrap().name.len(), MAX_NAME);
    }

    #[test]
    fn how_long_it_is_until_an_alarm() {
        let wednesday = at("2026-07-01 10:20");
        assert_eq!(alarm("10:21", ONCE).minutes_until(wednesday), Some(1));
        // The minute it is now is over for an alarm.
        assert_eq!(alarm("10:20", ONCE).minutes_until(wednesday), Some(DAY));
        assert_eq!(alarm("10:19", DAILY).minutes_until(wednesday), Some(DAY - 1));
        let saturday = at("2026-07-04 10:20");
        assert_eq!(alarm("10:00", WORK).minutes_until(saturday), Some(2 * DAY - 20));
        let mut sunday = [false; 7];
        sunday[6] = true;
        assert_eq!(alarm("10:20", sunday).minutes_until(at("2026-07-05 10:20")), Some(7 * DAY));
        let mut off = alarm("10:21", ONCE);
        off.turn(false);
        assert_eq!(off.minutes_until(wednesday), None);
    }

    #[test]
    fn an_alarm_rings_in_its_minute_on_its_days() {
        // From Wednesday to the Wednesday after.
        let mut alarms = [alarm("07:00", WORK), alarm("12:00", ONCE), alarm("07:00", DAILY)];
        let (mut keeper, due) = Keeper::open(now("2026-07-01 08:00"), None, &mut alarms);
        assert_eq!(words(&due), [""; 0]);
        let rung = along(&mut keeper, every_minute("2026-07-01 08:00", "2026-07-08 07:00"), &mut alarms[..2]);
        assert_eq!(
            rung,
            [
                "2026-07-01 12:00 rings",
                "2026-07-02 07:00 rings",
                "2026-07-03 07:00 rings",
                "2026-07-06 07:00 rings",
                "2026-07-07 07:00 rings",
                "2026-07-08 07:00 rings"
            ]
        );
        assert!(alarms[0].on && !alarms[1].on);
    }

    #[test]
    fn two_at_once_are_both_due() {
        let mut alarms = [alarm("07:00", DAILY), alarm("07:00", ONCE), alarm("07:01", ONCE)];
        let (mut keeper, _) = Keeper::open(now("2026-07-01 06:59"), None, &mut alarms);
        let due = keeper.look(now("2026-07-01 07:00"), &mut alarms);
        assert_eq!(due.iter().map(|due| due.index).collect::<Vec<_>>(), [0, 1]);
        // The same minute again is nothing new.
        assert_eq!(keeper.look(now("2026-07-01 07:00"), &mut alarms), []);
    }

    #[test]
    fn an_hour_that_is_left_out_takes_no_alarm_with_it() {
        // Summer time begins: 01:59, then 03:00.
        let mut alarms = [alarm("02:00", DAILY), alarm("02:30", ONCE), alarm("03:00", DAILY), alarm("03:01", DAILY)];
        let (mut keeper, _) = Keeper::open(reading(at("2027-03-28 01:50"), 60), None, &mut alarms);
        let night = every_minute_ahead(60, "2027-03-28 01:50", "2027-03-28 01:59")
            .chain(every_minute_ahead(120, "2027-03-28 03:00", "2027-03-29 02:00"));
        assert_eq!(
            along(&mut keeper, night, &mut alarms),
            [
                "2027-03-28 02:00 rings",
                "2027-03-28 02:30 rings",
                "2027-03-28 03:00 rings",
                "2027-03-28 03:01 rings",
                "2027-03-29 02:00 rings"
            ]
        );
    }

    #[test]
    fn an_hour_that_comes_twice_rings_once() {
        // Summer time ends: 02:59, then 02:00 again.
        let mut alarms = [alarm("02:00", DAILY), alarm("02:30", DAILY), alarm("03:00", ONCE)];
        let (mut keeper, _) = Keeper::open(reading(at("2027-10-31 01:50"), 120), None, &mut alarms);
        let twice = |ahead| every_minute_ahead(ahead, "2027-10-31 02:00", "2027-10-31 02:59");
        assert_eq!(along(&mut keeper, twice(120), &mut alarms), ["2027-10-31 02:00 rings", "2027-10-31 02:30 rings"]);
        // One that is made in the hour in between rings in it.
        let mut alarms = alarms.to_vec();
        alarms.push(alarm("02:45", ONCE));
        assert_eq!(along(&mut keeper, twice(60), &mut alarms), ["2027-10-31 02:45 rings"]);
        let morning = every_minute_ahead(60, "2027-10-31 03:00", "2027-11-01 02:30");
        assert_eq!(
            along(&mut keeper, morning, &mut alarms),
            ["2027-10-31 03:00 rings", "2027-11-01 02:00 rings", "2027-11-01 02:30 rings"]
        );
    }

    #[test]
    fn a_clock_that_is_set_rings_what_is_an_hour_old_and_tells_of_the_rest() {
        let mut alarms = [alarm("07:00", DAILY), alarm("09:00", ONCE), alarm("10:20", ONCE)];
        let (mut keeper, _) = Keeper::open(now("2026-07-01 06:00"), None, &mut alarms);
        let due = keeper.look(now("2026-07-01 10:00"), &mut alarms);
        assert_eq!(words(&due), ["2026-07-01 07:00 missed", "2026-07-01 09:00 rings"]);
        // Set by years: the last time each was due, and not all of them.
        let due = keeper.look(now("2029-07-01 07:30"), &mut alarms);
        assert_eq!(words(&due), ["2029-07-01 07:00 rings", "2026-07-01 10:20 missed"]);
        // Set back: nothing of what lies in between, but the minute that it is.
        let mut alarms = [alarm("07:00", DAILY), alarm("08:00", DAILY), alarm("06:00", DAILY)];
        assert_eq!(words(&keeper.look(now("2026-07-01 06:00"), &mut alarms)), ["2026-07-01 06:00 rings"]);
        assert_eq!(
            along(&mut keeper, every_minute("2026-07-01 06:01", "2026-07-01 08:00"), &mut alarms),
            ["2026-07-01 07:00 rings", "2026-07-01 08:00 rings"]
        );
        // After a small correction only one that was turned off and on again rings for the same minute.
        let mut alarms = [alarm("08:01", DAILY), alarm("08:01", DAILY)];
        let last = || every_minute("2026-07-01 07:59", "2026-07-01 08:02");
        assert_eq!(along(&mut keeper, last(), &mut alarms), ["2026-07-01 08:01 rings"; 2]);
        alarms[0].turn(false);
        alarms[0].turn(true);
        assert_eq!(along(&mut keeper, last(), &mut alarms), ["2026-07-01 08:01 rings"]);
    }

    #[test]
    fn whoever_has_tried_an_alarm_with_the_clock_is_rung_for_all_the_same() {
        // In the evening the clock is set to the next morning, and back when the alarm has rung.
        let mut alarms = [alarm("07:00", DAILY)];
        let (mut keeper, _) = Keeper::open(now("2026-07-01 22:00"), None, &mut alarms);
        let mut tried = every_minute("2026-07-02 06:59", "2026-07-02 07:01");
        assert_eq!(along(&mut keeper, &mut tried, &mut alarms), ["2026-07-02 07:00 rings"]);
        let mut night = every_minute("2026-07-01 22:03", "2026-07-02 07:01");
        assert_eq!(along(&mut keeper, &mut night, &mut alarms), ["2026-07-02 07:00 rings"]);
        // And half an hour before, which is less than an hour, and not the end of summer time.
        assert_eq!(along(&mut keeper, every_minute("2026-07-02 06:31", "2026-07-02 07:00"), &mut alarms), ["2026-07-02 07:00 rings"]);
        // A time server that corrects it by a little does not have it ring twice.
        assert_eq!(along(&mut keeper, every_minute("2026-07-02 06:58", "2026-07-02 07:05"), &mut alarms), [""; 0]);
    }

    #[test]
    fn a_clock_that_was_wrong_for_a_while_has_gone_past_nothing() {
        // A year is mistyped, and put right a minute later. The alarm is for the next morning.
        let mut alarms = [alarm("07:00", ONCE), alarm("21:55", DAILY)];
        let (mut keeper, _) = Keeper::open(now("2026-07-01 21:50"), None, &mut alarms);
        assert_eq!(along(&mut keeper, every_minute("2026-07-01 21:51", "2026-07-01 22:00"), &mut alarms), ["2026-07-01 21:55 rings"]);
        assert_eq!(along(&mut keeper, every_minute("2025-07-01 22:00", "2025-07-01 22:01"), &mut alarms), [""; 0]);
        let mut night = every_minute("2026-07-01 22:02", "2026-07-02 07:00");
        assert_eq!(along(&mut keeper, &mut night, &mut alarms), ["2026-07-02 07:00 rings"]);

        // A computer without a battery for its clock, until a time server has answered: Clock was
        // closed in the evening, and what was due since then is told, and nothing else.
        let mut alarms = [alarm("07:00", ONCE), alarm("23:00", DAILY)];
        let (mut keeper, due) = Keeper::open(now("2000-01-01 00:01"), Some(at("2026-07-01 22:00")), &mut alarms);
        assert_eq!(words(&due), [""; 0]);
        assert_eq!(words(&keeper.look(now("2026-07-02 06:30"), &mut alarms)), ["2026-07-01 23:00 missed"]);
        assert_eq!(words(&keeper.look(now("2026-07-02 07:00"), &mut alarms)), ["2026-07-02 07:00 rings"]);

        // It is closed again before that, and kept is until when the alarms were looked after.
        let mut alarms = [alarm("07:00", ONCE), alarm("23:00", DAILY)];
        let evening = at("2026-07-01 22:00");
        let (mut keeper, _) = Keeper::open(now("2000-01-01 00:01"), Some(evening), &mut alarms);
        assert_eq!(along(&mut keeper, every_minute("2000-01-01 00:02", "2000-01-01 00:09"), &mut alarms), [""; 0]);
        assert_eq!(keeper.seen(), evening);
        // And one that has shown nothing else yet: an alarm that is made then, or that an earlier
        // Clock has left, is for the time to come, in this run and in the next one.
        for seen in [None, Some(at("2000-01-01 00:05"))] {
            let mut alarms = [alarm("07:00", ONCE), alarm("23:00", DAILY)];
            let (mut keeper, due) = Keeper::open(now("2000-01-01 00:09"), seen, &mut alarms);
            assert_eq!(words(&due), [""; 0]);
            assert_eq!(words(&keeper.look(now("2026-07-02 06:30"), &mut alarms)), [""; 0]);
            assert_eq!(keeper.seen(), at("2026-07-02 06:30"));
            assert_eq!(words(&keeper.look(now("2026-07-02 07:00"), &mut alarms)), ["2026-07-02 07:00 rings"]);
            let mut alarms = [alarm("07:00", ONCE)];
            let (_, due) = Keeper::open(now("2026-07-02 06:30"), seen, &mut alarms);
            assert_eq!((words(&due), alarms[0].on), (Vec::new(), true));
        }

        // One that was ahead for years and is right now has nothing to say about what comes: a
        // computer that has slept tells of what was due meanwhile.
        let mut alarms = [alarm("07:00", DAILY)];
        let (mut keeper, _) = Keeper::open(now("2031-01-01 12:00"), None, &mut alarms);
        assert_eq!(words(&keeper.look(now("2026-07-01 22:00"), &mut alarms)), [""; 0]);
        assert_eq!(words(&keeper.look(now("2026-07-02 09:00"), &mut alarms)), ["2026-07-02 07:00 missed"]);
    }

    #[test]
    fn what_was_due_while_clock_was_closed_is_told_and_does_not_ring() {
        let list = || [alarm("07:00", WORK), alarm("23:00", ONCE), alarm("08:30", ONCE), alarm("09:00", DAILY)];
        let mut alarms = list();
        // Closed on Friday evening, opened on Monday.
        let (keeper, due) = Keeper::open(now("2026-07-06 08:30"), Some(at("2026-07-03 22:00")), &mut alarms);
        assert_eq!(
            words(&due),
            ["2026-07-06 07:00 missed", "2026-07-03 23:00 missed", "2026-07-04 08:30 missed", "2026-07-05 09:00 missed"]
        );
        assert_eq!(alarms.each_ref().map(|alarm| alarm.on), [true, false, false, true]);
        assert_eq!(keeper.seen(), at("2026-07-06 08:30"));
        // Opened in the very minute: that one rings.
        let mut alarms = list();
        let (_, due) = Keeper::open(now("2026-07-06 08:30"), Some(at("2026-07-06 08:29")), &mut alarms);
        assert_eq!(words(&due), ["2026-07-06 08:30 rings"]);
        // Nothing was kept, or it is of a time that has not come yet.
        for seen in [None, Some(at("2031-01-01 00:00")), Some(at("2026-07-06 08:31"))] {
            let mut alarms = list();
            let (_, due) = Keeper::open(now("2026-07-06 08:31"), seen, &mut alarms);
            assert_eq!(words(&due), [""; 0], "{seen:?}");
        }
        // Closed and opened again in the minute in which it rang.
        let mut alarms = list();
        let (_, due) = Keeper::open(now("2026-07-06 09:00"), Some(at("2026-07-06 09:00")), &mut alarms);
        assert_eq!(words(&due), [""; 0]);
    }

    #[test]
    fn an_alarm_that_is_off_is_never_due() {
        let mut alarms = [alarm("07:00", DAILY)];
        alarms[0].turn(false);
        let (mut keeper, due) = Keeper::open(now("2026-07-06 08:30"), Some(at("2026-07-01 00:00")), &mut alarms);
        assert_eq!(words(&due), [""; 0]);
        assert_eq!(along(&mut keeper, every_minute("2026-07-07 06:00", "2026-07-07 08:00"), &mut alarms), [""; 0]);
    }

    #[test]
    fn it_begins_softly() {
        assert_eq!([0, 15_000, 30_000, 600_000].map(loudness), [30, 65, 100, 100]);
        assert!((0..40).map(|second| loudness(second * 1000)).is_sorted());
    }
}
