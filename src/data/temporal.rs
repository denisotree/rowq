//! Dates and datetimes: reading them from text, writing them as text, `date_format`
//! patterns, and the counts since the epoch Polars columns are built from.
//!
//! The types are jiff's civil ones. The text rules are not jiff's: Polars formats dates
//! with chrono on the vectorised path, so the row-by-row path keeps chrono's rules, and a
//! formula answers the same on both.

use jiff::civil::{Date, DateTime, Time};
use jiff::{SignedDuration, Timestamp};
use std::fmt::Write;

const DAY_SECONDS: i64 = 86_400;
const EPOCH: DateTime = DateTime::constant(1970, 1, 1, 0, 0, 0, 0);

/// Days since 1970-01-01, the representation of a Polars `Date`.
pub fn days(d: Date) -> i32 {
    (d.duration_since(EPOCH.date()).as_secs() / DAY_SECONDS) as i32
}

/// The date `n` days after `d`; `None` past the calendar's range.
pub fn add_days(d: Date, n: i64) -> Option<Date> {
    let secs = n.checked_mul(DAY_SECONDS)?;
    d.checked_add(SignedDuration::from_secs(secs)).ok()
}

/// The moment `secs` seconds after `dt`; `None` past the calendar's range.
pub fn add_seconds(dt: DateTime, secs: i64) -> Option<DateTime> {
    dt.checked_add(SignedDuration::from_secs(secs)).ok()
}

/// Seconds from `b` to `a`, with their fraction.
pub fn seconds_between(a: DateTime, b: DateTime) -> f64 {
    seconds_of(a.duration_since(b).as_nanos())
}

/// `ns` nanoseconds as seconds. Counted in microseconds when they hold it whole, for more
/// of those fit a float without rounding.
pub fn seconds_of(ns: i128) -> f64 {
    if ns % 1_000 == 0 {
        (ns / 1_000) as f64 / 1e6
    } else {
        ns as f64 / 1e9
    }
}

/// Nanoseconds since the epoch. An `i64` of them ends in 2262.
pub fn nanos(dt: DateTime) -> i128 {
    dt.duration_since(EPOCH).as_nanos()
}

/// Microseconds since the epoch, for `Datetime(Microseconds, None)`.
pub fn micros(dt: DateTime) -> i64 {
    nanos(dt).div_euclid(1_000) as i64
}

/// The moment `ns` nanoseconds from the epoch; `None` past the calendar's range.
pub fn from_nanos(ns: i128) -> Option<DateTime> {
    let secs = i64::try_from(ns.div_euclid(1_000_000_000)).ok()?;
    let sub = ns.rem_euclid(1_000_000_000) as i32;
    EPOCH.checked_add(SignedDuration::new(secs, sub)).ok()
}

/// The current moment in UTC, as every datetime column is held.
pub fn now() -> DateTime {
    from_nanos(Timestamp::now().as_nanosecond()).expect("the clock is within the calendar")
}

/// A file's time in the system's time zone, to the second. Empty for one the calendar
/// cannot place.
pub fn local_text(t: std::time::SystemTime) -> String {
    Timestamp::try_from(t)
        .ok()
        .and_then(|t| {
            let local = t.to_zoned(jiff::tz::TimeZone::system()).datetime();
            format("%Y-%m-%d %H:%M:%S", local.date(), Some(local.time()))
        })
        .unwrap_or_default()
}

/// `2026-01-15`.
pub fn date_text(d: Date) -> String {
    format("%Y-%m-%d", d, None).expect("a date has every part of the pattern")
}

/// `2026-01-15 10:30:00`, with 3, 6 or 9 digits of a fraction when there is one.
pub fn datetime_text(dt: DateTime) -> String {
    format("%Y-%m-%d %H:%M:%S%.f", dt.date(), Some(dt.time()))
        .expect("a datetime has every part of the pattern")
}

// ── Reading ──────────────────────────────────────────────────────────────────────

/// Up to `max` digits, at least one, and what follows them. Spaces before are skipped.
fn number(s: &str, max: usize) -> Option<(i64, &str)> {
    let s = s.trim_start();
    let len = s
        .bytes()
        .take(max)
        .take_while(|b| b.is_ascii_digit())
        .count();
    Some((s[..len].parse().ok()?, &s[len..]))
}

/// A separator. `loose` skips spaces before it.
fn separator(s: &str, sep: char, loose: bool) -> Option<&str> {
    let s = if loose { s.trim_start() } else { s };
    s.strip_prefix(sep)
}

/// `YYYY-MM-DD` at the start of `s`, and what follows it.
fn read_date(s: &str, loose: bool) -> Option<(Date, &str)> {
    let s = s.trim_start();
    // More than four digits of a year only after a sign.
    let (year, s) = if let Some(rest) = s.strip_prefix('-') {
        signed_digits(rest).map(|(y, s)| (-y, s))?
    } else if let Some(rest) = s.strip_prefix('+') {
        signed_digits(rest)?
    } else {
        number(s, 4)?
    };
    let (month, s) = number(separator(s, '-', loose)?, 2)?;
    let (day, s) = number(separator(s, '-', loose)?, 2)?;
    let date = Date::new(year.try_into().ok()?, month as i8, day as i8).ok()?;
    Some((date, s))
}

/// The digits right after a year's sign.
fn signed_digits(s: &str) -> Option<(i64, &str)> {
    s.starts_with(|c: char| c.is_ascii_digit())
        .then(|| number(s, usize::MAX))?
}

/// `HH:MM:SS[.fraction]` after `date`, and what follows it. With `to_minute`, `HH:MM`.
///
/// A second of 60 is the first moment of the next minute: the calendar holds no leap
/// seconds.
fn read_time(date: Date, s: &str, loose: bool, to_minute: bool) -> Option<(DateTime, &str)> {
    let (hour, s) = number(s, 2)?;
    let (minute, s) = number(separator(s, ':', loose)?, 2)?;
    let (second, s) = if to_minute {
        (0, s)
    } else {
        number(separator(s, ':', loose)?, 2)?
    };
    let (nano, s) = match s.strip_prefix('.') {
        Some(rest) if !to_minute => {
            let len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
            // Digits past the ninth are finer than a nanosecond.
            let kept = &rest[..len.min(9)];
            let value: i32 = kept.parse().ok()?;
            (value * 10i32.pow(9 - kept.len() as u32), &rest[len..])
        }
        _ => (0, s),
    };
    let leap = second == 60;
    let second = if leap { 59 } else { second };
    let time = Time::new(hour as i8, minute as i8, second as i8, nano).ok()?;
    let dt = date.to_datetime(time);
    Some((if leap { add_seconds(dt, 1)? } else { dt }, s))
}

/// A date, `T` or spaces, and a time.
fn read_datetime(s: &str, to_minute: bool) -> Option<(DateTime, &str)> {
    let (date, s) = read_date(s, false)?;
    read_time(date, s.strip_prefix('T').unwrap_or(s), false, to_minute)
}

/// An offset from UTC in seconds: `Z`, `+03`, `+0300` or `+03:00`, to the end of `s`.
fn read_offset(s: &str) -> Option<i64> {
    let s = s.trim_start();
    if matches!(s, "Z" | "z") {
        return Some(0);
    }
    let (sign, s) = match s.chars().next()? {
        '+' => (1, &s[1..]),
        '-' => (-1, &s[1..]),
        minus @ '\u{2212}' => (-1, &s[minus.len_utf8()..]),
        _ => return None,
    };
    let two = |s: &str| -> Option<i64> {
        (s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse().ok())
            .flatten()
    };
    let hours = two(s.get(..2)?)?;
    let rest = s[2..].trim_start_matches(|c: char| c == ':' || c.is_whitespace());
    let minutes = if rest.is_empty() { 0 } else { two(rest)? };
    (hours < 24 && minutes < 60).then_some(sign * (hours * 3600 + minutes * 60))
}

/// `YYYY-MM-DD` and nothing else.
pub fn parse_date(s: &str) -> Option<Date> {
    read_date(s, false)
        .filter(|(_, rest)| rest.is_empty())
        .map(|(d, _)| d)
}

/// `YYYY-MM-DD HH:MM:SS`, with a `T` for the space and a fraction if there is one.
pub fn parse_datetime(s: &str) -> Option<DateTime> {
    read_datetime(s, false)
        .filter(|(_, rest)| rest.is_empty())
        .map(|(dt, _)| dt)
}

/// `YYYY-MM-DD HH:MM`, with a `T` for the space.
pub fn parse_datetime_to_minute(s: &str) -> Option<DateTime> {
    read_datetime(s, true)
        .filter(|(_, rest)| rest.is_empty())
        .map(|(dt, _)| dt)
}

/// A datetime with an offset, as the instant in UTC.
pub fn parse_offset_datetime(s: &str) -> Option<DateTime> {
    let (local, rest) = read_datetime(s, false)?;
    add_seconds(local, -read_offset(rest)?)
}

/// The date of a text that is a date or a datetime.
pub fn parse_date_part(s: &str) -> Option<Date> {
    parse_date(s).or_else(|| parse_datetime(s).map(DateTime::date))
}

/// The moment of a text that is a datetime, or a date at midnight.
pub fn parse_moment(s: &str) -> Option<DateTime> {
    parse_datetime(s).or_else(|| parse_date(s).map(|d| d.to_datetime(Time::midnight())))
}

/// An ISO 8601 cell of a spreadsheet: `YYYY-MM-DDTHH:MM:SS[.fraction]`, the `T` required,
/// spaces around the parts allowed.
pub fn parse_iso_cell(s: &str) -> Option<DateTime> {
    let (date, s) = read_date(s, true)?;
    let (dt, rest) = read_time(date, separator(s, 'T', true)?, true, false)?;
    rest.trim_start().is_empty().then_some(dt)
}

// ── Patterns ─────────────────────────────────────────────────────────────────────

/// How a number is filled up to its width.
#[derive(Clone, Copy, PartialEq)]
enum Pad {
    Zero,
    Space,
    None,
}

/// One piece of a pattern.
enum Item<'a> {
    Text(&'a str),
    /// A number directive and its padding.
    Number(char, Pad),
    /// A name, AM/PM or `%.f`.
    Word(char),
    /// Fraction digits: how many, and whether a dot goes first.
    Fraction(usize, bool),
    /// A directive that stands for several.
    Group(&'static str),
    /// An offset or a zone, which no value here has.
    Zone,
}

/// The first piece of a pattern that is not empty, and the rest; `None` for a directive
/// that is not one.
fn next_item(pattern: &str) -> Option<(Item<'_>, &str)> {
    let Some(spec) = pattern.strip_prefix('%') else {
        let end = pattern.find('%').unwrap_or(pattern.len());
        return Some((Item::Text(&pattern[..end]), &pattern[end..]));
    };
    for (zone, len) in [(":::z", 4), ("::z", 3), (":z", 2), ("#z", 2)] {
        if spec.starts_with(zone) {
            return Some((Item::Zone, &spec[len..]));
        }
    }
    for (fraction, digits, dot) in [
        (".3f", 3, true),
        (".6f", 6, true),
        (".9f", 9, true),
        ("3f", 3, false),
        ("6f", 6, false),
        ("9f", 9, false),
    ] {
        if let Some(rest) = spec.strip_prefix(fraction) {
            return Some((Item::Fraction(digits, dot), rest));
        }
    }
    if let Some(rest) = spec.strip_prefix(".f") {
        return Some((Item::Word('.'), rest));
    }

    let mut chars = spec.chars();
    let mut directive = chars.next()?;
    let pad = match directive {
        '-' => Some(Pad::None),
        '0' => Some(Pad::Zero),
        '_' => Some(Pad::Space),
        _ => None,
    };
    if pad.is_some() {
        directive = chars.next()?;
    }
    let item = match directive {
        'e' => Item::Number('d', pad.unwrap_or(Pad::Space)),
        'k' => Item::Number('H', pad.unwrap_or(Pad::Space)),
        'l' => Item::Number('I', pad.unwrap_or(Pad::Space)),
        's' => Item::Number('s', pad.unwrap_or(Pad::None)),
        'Y' | 'C' | 'y' | 'G' | 'g' | 'q' | 'm' | 'd' | 'U' | 'W' | 'V' | 'w' | 'u' | 'j' | 'H'
        | 'I' | 'M' | 'S' | 'f' => Item::Number(directive, pad.unwrap_or(Pad::Zero)),
        // Only a number is padded.
        _ if pad.is_some() => return None,
        'a' | 'A' | 'b' | 'B' | 'p' | 'P' => Item::Word(directive),
        'h' => Item::Word('b'),
        'D' | 'x' => Item::Group("%m/%d/%y"),
        'F' => Item::Group("%Y-%m-%d"),
        'v' => Item::Group("%e-%b-%Y"),
        'R' => Item::Group("%H:%M"),
        'T' | 'X' => Item::Group("%H:%M:%S"),
        'r' => Item::Group("%I:%M:%S %p"),
        'c' => Item::Group("%a %b %e %H:%M:%S %Y"),
        'z' | 'Z' | '+' => Item::Zone,
        't' => Item::Text("\t"),
        'n' => Item::Text("\n"),
        '%' => Item::Text("%"),
        _ => return None,
    };
    Some((item, chars.as_str()))
}

/// Whether every directive of a `date_format` pattern is one.
pub fn is_pattern(mut pattern: &str) -> bool {
    while !pattern.is_empty() {
        match next_item(pattern) {
            Some((_, rest)) => pattern = rest,
            None => return false,
        }
    }
    true
}

/// `date`, or the moment `date` and `time` make, by a strftime pattern. `None` for a
/// pattern that is not one, or that asks for what the value lacks: a date's time of day,
/// any value's offset.
pub fn format(pattern: &str, date: Date, time: Option<Time>) -> Option<String> {
    let mut out = String::new();
    write_pattern(&mut out, pattern, date, time)?;
    Some(out)
}

fn write_pattern(
    out: &mut String,
    mut pattern: &str,
    date: Date,
    time: Option<Time>,
) -> Option<()> {
    while !pattern.is_empty() {
        let (item, rest) = next_item(pattern)?;
        pattern = rest;
        match item {
            Item::Text(text) => out.push_str(text),
            Item::Number(directive, pad) => write_number(out, directive, pad, date, time)?,
            Item::Word(directive) => write_word(out, directive, date, time)?,
            Item::Fraction(digits, dot) => {
                let nano = time?.subsec_nanosecond();
                if dot {
                    out.push('.');
                }
                let shown = nano / 10i32.pow(9 - digits as u32);
                write!(out, "{shown:0digits$}").ok()?;
            }
            Item::Group(parts) => write_pattern(out, parts, date, time)?,
            Item::Zone => return None,
        }
    }
    Some(())
}

fn write_number(
    out: &mut String,
    directive: char,
    pad: Pad,
    date: Date,
    time: Option<Time>,
) -> Option<()> {
    let weekday = date.weekday();
    // The week of the year, the first starting on the year's first such weekday.
    let week = |days_since: i8| (i64::from(date.day_of_year()) - i64::from(days_since) + 6) / 7;
    let year = |y: i16| (i64::from(y), 4);
    let (value, width) = match directive {
        'Y' => year(date.year()),
        'G' => year(date.iso_week_date().year()),
        'C' => (i64::from(date.year()).div_euclid(100), 2),
        'y' => (i64::from(date.year()).rem_euclid(100), 2),
        'g' => (i64::from(date.iso_week_date().year()).rem_euclid(100), 2),
        'q' => ((i64::from(date.month()) + 2) / 3, 1),
        'm' => (date.month().into(), 2),
        'd' => (date.day().into(), 2),
        'U' => (week(weekday.to_sunday_zero_offset()), 2),
        'W' => (week(weekday.to_monday_zero_offset()), 2),
        'V' => (date.iso_week_date().week().into(), 2),
        'w' => (weekday.to_sunday_zero_offset().into(), 1),
        'u' => (weekday.to_monday_one_offset().into(), 1),
        'j' => (date.day_of_year().into(), 3),
        'H' => (time?.hour().into(), 2),
        'I' => ((i64::from(time?.hour()) + 11) % 12 + 1, 2),
        'M' => (time?.minute().into(), 2),
        'S' => (time?.second().into(), 2),
        'f' => (time?.subsec_nanosecond().into(), 9),
        's' => {
            let ns = nanos(date.to_datetime(time?));
            (ns.div_euclid(1_000_000_000) as i64, 9)
        }
        _ => return None,
    };
    // A year of other than four digits carries its sign.
    let signed = matches!(directive, 'Y' | 'G') && !(0..10_000).contains(&value);
    let wide = width + 1;
    match (pad, signed) {
        (Pad::None, false) => write!(out, "{value}"),
        (Pad::Zero, false) => write!(out, "{value:0width$}"),
        (Pad::Space, false) => write!(out, "{value:width$}"),
        (Pad::None, true) => write!(out, "{value:+}"),
        (Pad::Zero, true) => write!(out, "{value:+0wide$}"),
        (Pad::Space, true) => write!(out, "{value:+wide$}"),
    }
    .ok()
}

fn write_word(out: &mut String, directive: char, date: Date, time: Option<Time>) -> Option<()> {
    const WEEKDAYS: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let weekday = WEEKDAYS[date.weekday().to_sunday_zero_offset() as usize];
    let month = MONTHS[date.month() as usize - 1];
    match directive {
        'A' => out.push_str(weekday),
        'a' => out.push_str(&weekday[..3]),
        'B' => out.push_str(month),
        'b' => out.push_str(&month[..3]),
        'p' => out.push_str(if time?.hour() < 12 { "AM" } else { "PM" }),
        'P' => out.push_str(if time?.hour() < 12 { "am" } else { "pm" }),
        // `%.f`: as few of 3, 6 or 9 digits as hold the fraction, nothing for none.
        '.' => match time?.subsec_nanosecond() {
            0 => {}
            n if n % 1_000_000 == 0 => write!(out, ".{:03}", n / 1_000_000).ok()?,
            n if n % 1_000 == 0 => write!(out, ".{:06}", n / 1_000).ok()?,
            n => write!(out, ".{n:09}").ok()?,
        },
        _ => return None,
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::{date, datetime};

    #[test]
    fn dates_are_read_as_written_by_hand_too() {
        for (text, want) in [
            ("2026-01-15", Some(date(2026, 1, 15))),
            ("2026-1-5", Some(date(2026, 1, 5))),
            (" 2026- 1- 5", Some(date(2026, 1, 5))),
            ("+2026-01-15", Some(date(2026, 1, 15))),
            ("-0044-03-15", Some(date(-44, 3, 15))),
            ("2024-02-29", Some(date(2024, 2, 29))),
            ("2026-02-29", None),
            ("2026-13-01", None),
            ("2026-01-15 ", None),
            ("2026 -01-15", None),
            ("20260-01-15", None),
            ("+ 2026-01-15", None),
            ("2026-01", None),
            ("", None),
            // jiff's calendar ends with 9999.
            ("9999-12-31", Some(date(9999, 12, 31))),
            ("+10000-01-01", None),
            ("+99999999999999999999-01-01", None),
        ] {
            assert_eq!(parse_date(text), want, "{text:?}");
        }
    }

    #[test]
    fn datetimes_are_read_in_every_form() {
        let at = |h, m, s, n| Some(datetime(2026, 1, 15, h, m, s, n));
        for (text, want) in [
            ("2026-01-15 10:30:00", at(10, 30, 0, 0)),
            ("2026-01-15T10:30:00", at(10, 30, 0, 0)),
            ("2026-01-15   9:5:7", at(9, 5, 7, 0)),
            ("2026-01-15 10:30:00.5", at(10, 30, 0, 500_000_000)),
            (
                "2026-01-15 10:30:00.1234567891234",
                at(10, 30, 0, 123_456_789),
            ),
            ("2026-01-15 10:30:00.", None),
            ("2026-01-15 24:00:00", None),
            ("2026-01-15 10:60:00", None),
            ("2026-01-15 10:30:61", None),
            ("2026-01-15 10:30", None),
            ("2026-01-15 T10:30:00", None),
            ("2026-01-15 10:30:00Z", None),
        ] {
            assert_eq!(parse_datetime(text), want, "{text:?}");
        }
        assert_eq!(
            parse_datetime_to_minute("2026-01-15T10:30"),
            at(10, 30, 0, 0)
        );
        assert_eq!(parse_datetime_to_minute("2026-01-15 10:30:00"), None);
    }

    /// The calendar holds no leap second: it is the moment the next minute starts.
    #[test]
    fn a_second_of_sixty_starts_the_next_minute() {
        let new_year = Some(datetime(2017, 1, 1, 0, 0, 0, 0));
        assert_eq!(parse_datetime("2016-12-31 23:59:60"), new_year);
        assert_eq!(parse_offset_datetime("2016-12-31 23:59:60Z"), new_year);
        assert_eq!(parse_datetime("9999-12-31 23:59:60"), None);
    }

    #[test]
    fn an_offset_moves_to_utc() {
        let want = Some(datetime(2024, 1, 1, 7, 0, 0, 0));
        for offset in ["+03:00", "+0300", "+03", " +03:00", "+03 00"] {
            let text = format!("2024-01-01 10:00:00{offset}");
            assert_eq!(parse_offset_datetime(&text), want, "{text}");
        }
        let utc = Some(datetime(2024, 1, 1, 10, 0, 0, 0));
        for offset in ["Z", "z", "-00:00"] {
            let text = format!("2024-01-01T10:00:00{offset}");
            assert_eq!(parse_offset_datetime(&text), utc, "{text}");
        }
        for offset in ["", "+3", "+24:00", "+03:60", "+03:00 ", "+03:0", "UTC"] {
            let text = format!("2024-01-01T10:00:00{offset}");
            assert_eq!(parse_offset_datetime(&text), None, "{text}");
        }
    }

    #[test]
    fn an_iso_cell_needs_its_t() {
        let want = Some(datetime(2026, 1, 29, 8, 5, 0, 0));
        assert_eq!(parse_iso_cell("2026-01-29T08:05:00"), want);
        assert_eq!(parse_iso_cell("2026 -01 -29 T08 :05 :00 "), want);
        assert_eq!(parse_iso_cell("2026-01-29 08:05:00"), None);
        assert_eq!(parse_iso_cell("2026-01-29"), None);
    }

    #[test]
    fn text_shows_a_fraction_only_when_there_is_one() {
        let at = |n| datetime_text(datetime(2026, 1, 15, 10, 30, 0, n));
        assert_eq!(at(0), "2026-01-15 10:30:00");
        assert_eq!(at(500_000_000), "2026-01-15 10:30:00.500");
        assert_eq!(at(500_000), "2026-01-15 10:30:00.000500");
        assert_eq!(at(5), "2026-01-15 10:30:00.000000005");
        assert_eq!(date_text(date(-44, 3, 15)), "-0044-03-15");
        assert_eq!(date_text(date(44, 3, 15)), "0044-03-15");
    }

    #[test]
    fn counts_since_the_epoch_go_both_ways() {
        for dt in [
            datetime(1970, 1, 1, 0, 0, 0, 0),
            datetime(1969, 12, 31, 23, 59, 59, 999_999_999),
            DateTime::MIN,
            DateTime::MAX,
        ] {
            assert_eq!(from_nanos(nanos(dt)), Some(dt));
        }
        assert_eq!(from_nanos(nanos(DateTime::MAX) + 1), None);
        assert_eq!(from_nanos(i128::MAX), None);
        assert_eq!(days(date(1969, 12, 31)), -1);
        assert_eq!(days(date(9999, 12, 31)), 2_932_896);
        assert_eq!(add_days(date(1970, 1, 1), 2_932_896), Some(Date::MAX));
        assert_eq!(add_days(Date::MAX, 1), None);
        assert_eq!(add_days(Date::MAX, i64::MAX), None);
        assert_eq!(add_seconds(DateTime::MAX, i64::MIN), None);
        assert_eq!(micros(datetime(1969, 12, 31, 23, 59, 59, 999_999_999)), -1);
    }

    #[test]
    fn a_pattern_that_is_not_one_is_told_from_one_that_does_not_apply() {
        for bad in [
            "%Q", "%", "%-", "%-a", "%_F", "%--d", "%.4f", "%5f", "%:", "%::", "%#d", "%-%",
            "%-3f", "%-.f", "%E", "%é",
        ] {
            assert!(!is_pattern(bad), "{bad}");
            assert_eq!(format(bad, date(2026, 1, 5), None), None, "{bad}");
        }
        for (fits_no_date, fits_no_datetime) in
            [("%H", false), ("%s", false), ("%z", true), ("%+", true)]
        {
            assert!(is_pattern(fits_no_date));
            assert_eq!(format(fits_no_date, date(2026, 1, 5), None), None);
            let at = Some(Time::midnight());
            assert_eq!(
                format(fits_no_date, date(2026, 1, 5), at).is_none(),
                fits_no_datetime
            );
        }
    }
}
