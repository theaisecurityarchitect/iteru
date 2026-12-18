//! Dates and times without a time zone, counted in milliseconds from the
//! start of 1970. Nothing here asks the computer what time it is.

/// Milliseconds in a second.
pub const SECOND: i64 = 1000;
/// Milliseconds in a minute.
pub const MINUTE: i64 = 60 * SECOND;
/// Milliseconds in an hour.
pub const HOUR: i64 = 60 * MINUTE;
/// Milliseconds in a day.
pub const DAY: i64 = 24 * HOUR;
/// Milliseconds in a week.
pub const WEEK: i64 = 7 * DAY;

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

/// The days of the week, Sunday first.
pub const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// A moment as the calendar and the clock show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Civil {
    /// The year, from 1 to 9999.
    pub year: i64,
    /// The month, from 1.
    pub month: i64,
    /// The day of the month, from 1.
    pub day: i64,
    /// The hour, from 0 to 23.
    pub hour: i64,
    /// The minute.
    pub minute: i64,
    /// The second.
    pub second: i64,
    /// The thousandth of a second.
    pub milli: i64,
}

impl Civil {
    /// Midnight at the start of a day.
    pub fn day(year: i64, month: i64, day: i64) -> Self {
        Self {
            year,
            month,
            day,
            hour: 0,
            minute: 0,
            second: 0,
            milli: 0,
        }
    }
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// The number of days in a month.
pub fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if is_leap(year) => 29,
        _ => 28,
    }
}

/// Days from the start of 1970 to a day of the calendar.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The day of the calendar a number of days after the start of 1970.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// The first moment that can be named: the start of the year 1.
pub fn earliest() -> i64 {
    days_from_civil(1, 1, 1) * DAY
}

/// The last moment that can be named: the end of the year 9999.
pub fn latest() -> i64 {
    days_from_civil(10_000, 1, 1) * DAY - 1
}

/// Whether a moment is one that can be named.
pub fn in_range(t: i64) -> bool {
    (earliest()..=latest()).contains(&t)
}

/// The moment of a date and time, if there is such a day and such a time.
pub fn to_millis(c: &Civil) -> Option<i64> {
    let ok = (1..=9999).contains(&c.year)
        && (1..=12).contains(&c.month)
        && (1..=days_in_month(c.year, c.month)).contains(&c.day)
        && (0..24).contains(&c.hour)
        && (0..60).contains(&c.minute)
        && (0..60).contains(&c.second)
        && (0..1000).contains(&c.milli);
    ok.then(|| {
        days_from_civil(c.year, c.month, c.day) * DAY
            + c.hour * HOUR
            + c.minute * MINUTE
            + c.second * SECOND
            + c.milli
    })
}

/// The date and time of a moment. Moments that cannot be named are moved to
/// the nearest one that can.
pub fn from_millis(t: i64) -> Civil {
    let t = t.clamp(earliest(), latest());
    let days = t.div_euclid(DAY);
    let rest = t.rem_euclid(DAY);
    let (year, month, day) = civil_from_days(days);
    Civil {
        year,
        month,
        day,
        hour: rest / HOUR,
        minute: rest % HOUR / MINUTE,
        second: rest % MINUTE / SECOND,
        milli: rest % SECOND,
    }
}

/// The day of the week of a moment: 0 is Sunday.
pub fn weekday(t: i64) -> usize {
    // The first day of 1970 was a Thursday.
    (t.div_euclid(DAY) + 4).rem_euclid(7) as usize
}

/// The start of the day a moment is in.
pub fn start_of_day(t: i64) -> i64 {
    t.div_euclid(DAY) * DAY
}

/// The day of the year of a moment, from 1.
fn day_of_year(c: &Civil) -> i64 {
    days_from_civil(c.year, c.month, c.day) - days_from_civil(c.year, 1, 1) + 1
}

fn digits(s: &str, min: usize, max: usize) -> Option<(i64, &str)> {
    let n = s.bytes().take(max).take_while(u8::is_ascii_digit).count();
    if n < min {
        return None;
    }
    Some((s[..n].parse().ok()?, &s[n..]))
}

/// Reads a date as JSON holds it: `2024-03-01`, or with a time after `T` or
/// a space: `2024-03-01T14:30`, `2024-03-01 14:30:05`, `2024-03-01T14:30:05.250`.
pub fn parse_iso(s: &str) -> Option<i64> {
    let (year, s) = digits(s, 4, 4)?;
    let s = s.strip_prefix('-')?;
    let (month, s) = digits(s, 2, 2)?;
    let s = s.strip_prefix('-')?;
    let (day, s) = digits(s, 2, 2)?;
    let mut c = Civil::day(year, month, day);
    if !s.is_empty() {
        let s = s.strip_prefix('T').or_else(|| s.strip_prefix(' '))?;
        let (hour, s) = digits(s, 2, 2)?;
        let s = s.strip_prefix(':')?;
        let (minute, mut s) = digits(s, 2, 2)?;
        c.hour = hour;
        c.minute = minute;
        if let Some(rest) = s.strip_prefix(':') {
            let (second, rest) = digits(rest, 2, 2)?;
            c.second = second;
            s = rest;
            if let Some(rest) = s.strip_prefix('.') {
                let (milli, rest) = digits(rest, 3, 3)?;
                c.milli = milli;
                s = rest;
            }
        }
        if !s.is_empty() {
            return None;
        }
    }
    to_millis(&c)
}

/// Writes a moment as JSON holds it, as short as it can be.
pub fn to_iso(t: i64) -> String {
    let c = from_millis(t);
    let mut out = format!("{:04}-{:02}-{:02}", c.year, c.month, c.day);
    if c.hour != 0 || c.minute != 0 || c.second != 0 || c.milli != 0 {
        out.push_str(&format!("T{:02}:{:02}", c.hour, c.minute));
        if c.second != 0 || c.milli != 0 {
            out.push_str(&format!(":{:02}", c.second));
        }
        if c.milli != 0 {
            out.push_str(&format!(".{:03}", c.milli));
        }
    }
    out
}

/// The parts of a date format a text is read by, longest first.
const TOKENS: [&str; 27] = [
    "YYYY", "MMMM", "dddd", "MMM", "SSS", "ddd", "YY", "MM", "DD", "Do", "HH", "hh", "mm", "ss",
    "dd", "ZZ", "M", "D", "H", "h", "m", "s", "A", "a", "X", "x", "Z",
];

/// Skips the name of a day of the week, or its first `letters` letters.
fn skip_weekday(s: &str, letters: Option<usize>) -> Option<&str> {
    WEEKDAYS.iter().find_map(|name| {
        let name = match letters {
            Some(n) => &name[..n],
            None => name,
        };
        (s.len() >= name.len()
            && s.is_char_boundary(name.len())
            && s[..name.len()].eq_ignore_ascii_case(name))
        .then(|| &s[name.len()..])
    })
}

/// Skips a time zone: `Z`, `+02:00` or `+0200`. Dates have no time zone, so
/// what it says is not used.
fn skip_zone(s: &str) -> Option<&str> {
    if let Some(rest) = s.strip_prefix(['Z', 'z']) {
        return Some(rest);
    }
    let rest = s.strip_prefix(['+', '-'])?;
    let (_, rest) = digits(rest, 2, 2)?;
    let rest = rest.strip_prefix(':').unwrap_or(rest);
    let (_, rest) = digits(rest, 2, 2)?;
    Some(rest)
}

fn month_by_name(s: &str, short: bool) -> Option<(i64, &str)> {
    for (i, name) in MONTHS.iter().enumerate() {
        let name = if short { &name[..3] } else { name };
        if s.len() >= name.len()
            && s.is_char_boundary(name.len())
            && s[..name.len()].eq_ignore_ascii_case(name)
        {
            return Some((i as i64 + 1, &s[name.len()..]));
        }
    }
    None
}

/// Reads a date written in a format of letters: `YYYY` and `YY` for the
/// year, `MM`, `M`, `MMM` and `MMMM` for the month, `DD`, `D` and `Do` for
/// the day, `HH`, `H`, `hh` and `h` for the hour, `A` and `a` for AM and PM,
/// `mm`, `m`, `ss`, `s` and `SSS` for the rest of the time, `X` and `x` for
/// seconds and milliseconds from the start of 1970. `dddd`, `ddd` and `dd`
/// stand for the name of the day of the week and `Z` and `ZZ` for a time
/// zone; both are read over and not used. Text in square brackets
/// and every other character stands for itself. The whole text must fit.
pub fn parse_with(format: &str, text: &str) -> Option<i64> {
    let mut c = Civil::day(1970, 1, 1);
    let mut pm: Option<bool> = None;
    let mut f = format;
    let mut s = text;
    while !f.is_empty() {
        if let Some(rest) = f.strip_prefix('[')
            && let Some(end) = rest.find(']')
        {
            s = s.strip_prefix(&rest[..end])?;
            f = &rest[end + 1..];
            continue;
        }
        let Some(token) = TOKENS.iter().find(|t| f.starts_with(**t)) else {
            let ch = f.chars().next()?;
            s = s.strip_prefix(ch)?;
            f = &f[ch.len_utf8()..];
            continue;
        };
        f = &f[token.len()..];
        let (value, rest) = match *token {
            "YYYY" => digits(s, 4, 4)?,
            "YY" => {
                let (v, rest) = digits(s, 2, 2)?;
                // Two digits mean the years from 1969 to 2068.
                (if v > 68 { 1900 + v } else { 2000 + v }, rest)
            }
            "MMMM" => month_by_name(s, false)?,
            "MMM" => month_by_name(s, true)?,
            "SSS" => digits(s, 3, 3)?,
            "MM" | "DD" | "HH" | "hh" | "mm" | "ss" => digits(s, 2, 2)?,
            "Do" => {
                let (v, rest) = digits(s, 1, 2)?;
                let rest = ["st", "nd", "rd", "th"]
                    .iter()
                    .find_map(|e| rest.strip_prefix(e))?;
                (v, rest)
            }
            "M" | "D" | "H" | "h" | "m" | "s" => digits(s, 1, 2)?,
            "dddd" => (0, skip_weekday(s, None)?),
            "ddd" => (0, skip_weekday(s, Some(3))?),
            "dd" => (0, skip_weekday(s, Some(2))?),
            "Z" | "ZZ" => (0, skip_zone(s)?),
            "A" | "a" => {
                let head = s.get(..2)?;
                let is_pm = if head.eq_ignore_ascii_case("pm") {
                    true
                } else if head.eq_ignore_ascii_case("am") {
                    false
                } else {
                    return None;
                };
                pm = Some(is_pm);
                (0, &s[2..])
            }
            _ => {
                // Seconds or milliseconds from the start of 1970.
                let (v, rest) = digits(s, 1, 15)?;
                let t = if *token == "X" {
                    v.checked_mul(SECOND)?
                } else {
                    v
                };
                if !rest.is_empty() || !f.is_empty() || !in_range(t) {
                    return None;
                }
                return Some(t);
            }
        };
        s = rest;
        match *token {
            "YYYY" | "YY" => c.year = value,
            "MMMM" | "MMM" | "MM" | "M" => c.month = value,
            "DD" | "D" | "Do" => c.day = value,
            "HH" | "H" | "hh" | "h" => c.hour = value,
            "mm" | "m" => c.minute = value,
            "ss" | "s" => c.second = value,
            "SSS" => c.milli = value,
            _ => {}
        }
    }
    if !s.is_empty() {
        return None;
    }
    if let Some(is_pm) = pm {
        if !(1..=12).contains(&c.hour) {
            return None;
        }
        c.hour = c.hour % 12 + if is_pm { 12 } else { 0 };
    }
    to_millis(&c)
}

/// The number of the week of the year, with weeks that start on `first`
/// (0 is Sunday). The days before the first such day are in week 0.
fn week_of_year(c: &Civil, t: i64, first: usize) -> i64 {
    let since = (weekday(t) + 7 - first) % 7;
    (day_of_year(c) + 6 - since as i64) / 7
}

/// The year and the week of the ISO calendar: weeks start on Monday, and
/// the first week of a year is the one with its first Thursday.
fn iso_week(t: i64) -> (i64, i64) {
    let monday_based = (weekday(t) + 6) % 7;
    let thursday = start_of_day(t) + (3 - monday_based as i64) * DAY;
    let c = from_millis(thursday);
    (c.year, (day_of_year(&c) - 1) / 7 + 1)
}

/// Writes a moment in a format of `%` letters: `%Y` `%y` year, `%m` month,
/// `%b` `%B` its name, `%d` `%e` day, `%a` `%A` day of the week, `%u` `%w`
/// its number, `%j` day of the year, `%U` `%W` week of the year, `%V` week
/// and `%G` `%g` year of the ISO calendar, `%q` quarter, `%H` `%I` hour,
/// `%p` AM or PM, `%M` minute, `%S` second, `%L` thousandth, `%f`
/// millionth, `%s` seconds and `%Q` thousandths from the start of 1970,
/// `%x` the date as 3/1/2024, `%X` the time as 2:30:00 PM, `%c` both, `%%`
/// a percent sign. `%Z` writes nothing: dates have no time zone. Between
/// the percent sign and the letter, `-` leaves out the padding, `_` pads
/// with spaces and `0` with zeros. Everything else stands for itself.
pub fn format_with(format: &str, t: i64) -> String {
    let mut out = String::new();
    write_format(&mut out, format, t.clamp(earliest(), latest()), true);
    out
}

fn write_format(out: &mut String, format: &str, t: i64, whole: bool) {
    let c = from_millis(t);
    let mut chars = format.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        let flag = chars.next_if(|f| matches!(f, '-' | '_' | '0'));
        let Some(letter) = chars.next() else {
            out.push('%');
            out.extend(flag);
            break;
        };
        // A number with its width and what it is padded with.
        let number = |v: i64, width: usize, pad: char| {
            let pad = match flag {
                Some('-') => None,
                Some('_') => Some(' '),
                Some('0') => Some('0'),
                _ => Some(pad),
            };
            match pad {
                Some(' ') => format!("{v:width$}"),
                Some(_) => format!("{v:0width$}"),
                None => format!("{v}"),
            }
        };
        let text = match letter {
            'Y' => number(c.year, 4, '0'),
            'y' => number(c.year % 100, 2, '0'),
            'm' => number(c.month, 2, '0'),
            'b' => MONTHS[c.month as usize - 1][..3].to_string(),
            'B' => MONTHS[c.month as usize - 1].to_string(),
            'd' => number(c.day, 2, '0'),
            'e' => number(c.day, 2, ' '),
            'a' => WEEKDAYS[weekday(t)][..3].to_string(),
            'A' => WEEKDAYS[weekday(t)].to_string(),
            'u' => number((weekday(t) as i64 + 6) % 7 + 1, 1, '0'),
            'w' => number(weekday(t) as i64, 1, '0'),
            'j' => number(day_of_year(&c), 3, '0'),
            'U' => number(week_of_year(&c, t, 0), 2, '0'),
            'W' => number(week_of_year(&c, t, 1), 2, '0'),
            'V' => number(iso_week(t).1, 2, '0'),
            'G' => number(iso_week(t).0, 4, '0'),
            'g' => number(iso_week(t).0 % 100, 2, '0'),
            'q' => number((c.month - 1) / 3 + 1, 1, '0'),
            'H' => number(c.hour, 2, '0'),
            'I' => number((c.hour + 11) % 12 + 1, 2, '0'),
            'p' => (if c.hour < 12 { "AM" } else { "PM" }).to_string(),
            'M' => number(c.minute, 2, '0'),
            'S' => number(c.second, 2, '0'),
            'L' => number(c.milli, 3, '0'),
            'f' => number(c.milli * 1000, 6, '0'),
            's' => number(t.div_euclid(SECOND), 1, '0'),
            'Q' => number(t, 1, '0'),
            'Z' => String::new(),
            '%' => "%".to_string(),
            // The letters that stand for several others, once.
            'x' | 'X' | 'c' if whole => {
                let inner = match letter {
                    'x' => "%-m/%-d/%Y",
                    'X' => "%-I:%M:%S %p",
                    _ => "%-m/%-d/%Y, %-I:%M:%S %p",
                };
                write_format(out, inner, t, false);
                continue;
            }
            other => {
                out.push('%');
                out.extend(flag);
                out.push(other);
                continue;
            }
        };
        out.push_str(&text);
    }
}

/// A unit of time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// A thousandth of a second.
    Millisecond,
    /// A second.
    Second,
    /// A minute.
    Minute,
    /// An hour.
    Hour,
    /// A day.
    Day,
    /// Seven days.
    Week,
    /// A month of the calendar.
    Month,
    /// A year of the calendar.
    Year,
}

impl Unit {
    /// The length of the unit, for those that always have the same length.
    pub fn fixed(self) -> Option<i64> {
        match self {
            Self::Millisecond => Some(1),
            Self::Second => Some(SECOND),
            Self::Minute => Some(MINUTE),
            Self::Hour => Some(HOUR),
            Self::Day => Some(DAY),
            Self::Week => Some(WEEK),
            Self::Month | Self::Year => None,
        }
    }
}

/// Reads a length of time such as `3d`, `24h`, `1.5w` or `2M`: a number and
/// `ms`, `s`, `m`, `h`, `d`, `w`, `M` (months) or `y`.
pub fn parse_duration(s: &str) -> Option<(f64, Unit)> {
    let split = s.find(|ch: char| !(ch.is_ascii_digit() || ch == '.'))?;
    let (number, unit) = s.split_at(split);
    let plain = number.starts_with(|ch: char| ch.is_ascii_digit())
        && number.ends_with(|ch: char| ch.is_ascii_digit())
        && number.matches('.').count() <= 1;
    let amount = number
        .parse::<f64>()
        .ok()
        .filter(|v| plain && v.is_finite())?;
    let unit = match unit {
        "ms" => Unit::Millisecond,
        "s" => Unit::Second,
        "m" => Unit::Minute,
        "h" => Unit::Hour,
        "d" => Unit::Day,
        "w" => Unit::Week,
        "M" => Unit::Month,
        "y" => Unit::Year,
        _ => return None,
    };
    Some((amount, unit))
}

/// A moment a whole number of months later, on the same day of the month or
/// on the last day of a shorter month.
pub fn add_months(t: i64, months: i64) -> Option<i64> {
    let c = from_millis(t);
    let index = (c.year * 12 + c.month - 1).checked_add(months)?;
    let year = index.div_euclid(12);
    let month = index.rem_euclid(12) + 1;
    if !(1..=9999).contains(&year) {
        return None;
    }
    to_millis(&Civil {
        year,
        month,
        day: c.day.min(days_in_month(year, month)),
        ..c
    })
}

/// A moment a length of time later. A part of a month counts as that part
/// of 30 days, a part of a year as that part of 365 days.
pub fn add(t: i64, amount: f64, unit: Unit) -> Option<i64> {
    if !amount.is_finite() || !(0.0..=1e12).contains(&amount) {
        return None;
    }
    let out = match unit.fixed() {
        Some(len) => {
            let ms = amount * len as f64;
            if ms > 4e14 {
                return None;
            }
            t.checked_add(ms.round() as i64)?
        }
        None => {
            let per = if unit == Unit::Year { 12 } else { 1 };
            let part = if unit == Unit::Year { 365 } else { 30 };
            let whole = amount.floor();
            if whole > 120_000.0 {
                return None;
            }
            let base = add_months(t, whole as i64 * per)?;
            base.checked_add(((amount - whole) * (part * DAY) as f64).round() as i64)?
        }
    };
    in_range(out).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_dates_agree() {
        assert_eq!(to_millis(&Civil::day(1970, 1, 1)), Some(0));
        assert_eq!(to_millis(&Civil::day(2000, 3, 1)), Some(11_017 * DAY));
        assert_eq!(parse_iso("2024-02-29"), Some(19_782 * DAY));
        assert_eq!(parse_iso("2023-02-29"), None);
        assert_eq!(parse_iso("2024-13-01"), None);
        assert_eq!(parse_iso("0000-01-01"), None);
        // Every day of four hundred years comes back as it went in.
        let mut t = parse_iso("1899-12-25").unwrap();
        let end = parse_iso("2301-01-05").unwrap();
        let mut last = from_millis(t - DAY);
        while t < end {
            let c = from_millis(t);
            assert_eq!(to_millis(&c), Some(t));
            let next_day = c.day == last.day + 1 && c.month == last.month;
            let next_month = c.day == 1
                && last.day == days_in_month(last.year, last.month)
                && (c.month == last.month + 1 || (c.month == 1 && last.month == 12));
            assert!(next_day || next_month, "{last:?} then {c:?}");
            last = c;
            t += DAY;
        }
        assert_eq!(weekday(parse_iso("2024-03-01").unwrap()), 5);
        assert_eq!(weekday(parse_iso("1969-12-28").unwrap()), 0);
        assert_eq!(weekday(parse_iso("0001-01-01").unwrap()), 1);
        assert!(in_range(parse_iso("9999-12-31T23:59:59.999").unwrap()));
        assert_eq!(from_millis(i64::MAX).year, 9999);
        assert_eq!(from_millis(i64::MIN).year, 1);
    }

    #[test]
    fn iso_dates_are_read_and_written() {
        for text in [
            "2024-03-01",
            "2024-03-01T14:30",
            "2024-03-01T14:30:05",
            "2024-03-01T14:30:05.250",
            "0001-01-01",
            "9999-12-31T23:59:59.999",
        ] {
            assert_eq!(to_iso(parse_iso(text).unwrap()), text);
        }
        assert_eq!(parse_iso("2024-03-01 14:30"), parse_iso("2024-03-01T14:30"));
        for bad in [
            "",
            "2024",
            "2024-3-1",
            "2024-03-01T",
            "2024-03-01T25:00",
            "2024-03-01T10:61",
            "2024-03-01T10:00:00.5",
            "2024-03-01x",
            "2024-03-01T10:00Z",
            "２０２４-03-01",
        ] {
            assert_eq!(parse_iso(bad), None, "{bad}");
        }
    }

    #[test]
    fn dates_are_read_by_a_format() {
        let day = parse_iso("2014-01-06");
        assert_eq!(parse_with("YYYY-MM-DD", "2014-01-06"), day);
        assert_eq!(parse_with("DD.MM.YYYY", "06.01.2014"), day);
        assert_eq!(parse_with("D/M/YY", "6/1/14"), day);
        assert_eq!(parse_with("MMMM Do, YYYY", "January 6th, 2014"), day);
        assert_eq!(parse_with("D MMM YYYY", "6 jan 2014"), day);
        assert_eq!(
            parse_with("YYYY-MM-DD [at] HH:mm", "2014-01-06 at 17:45"),
            parse_iso("2014-01-06T17:45")
        );
        assert_eq!(
            parse_with("YYYY-MM-DD h:mm a", "2014-01-06 5:45 pm"),
            parse_iso("2014-01-06T17:45")
        );
        assert_eq!(parse_with("YYYY-MM-DD hh A", "2014-01-06 12 AM"), day);
        assert_eq!(
            parse_with("HH:mm:ss.SSS", "17:45:01.250"),
            Some(17 * HOUR + 45 * MINUTE + SECOND + 250)
        );
        assert_eq!(parse_with("X", "86400"), Some(DAY));
        assert_eq!(parse_with("x", "86400000"), Some(DAY));
        assert_eq!(
            parse_with("YY", "69").map(|t| from_millis(t).year),
            Some(1969)
        );
        for (format, text) in [
            ("YYYY-MM-DD", "2014-01-06 "),
            ("YYYY-MM-DD", "2014-01"),
            ("YYYY-MM-DD", "2014-02-30"),
            ("YYYY-MM-DD", "14-01-06"),
            ("YYYY-MM-DD", "3d"),
            ("YYYY-MM-DD hh a", "2014-01-06 13 pm"),
            ("MMMM", "Smarch"),
            ("X", "99999999999999999"),
            ("YYYY-MM-DD", "２０１４-01-06"),
        ] {
            assert_eq!(parse_with(format, text), None, "{format} {text}");
        }
        // A format of other letters stands for itself.
        assert_eq!(parse_with("[open", "[open"), Some(0));
        assert_eq!(parse_with("é", "é"), Some(0));
    }

    #[test]
    fn names_of_days_and_time_zones_are_read_over() {
        let want = parse_iso("2024-01-01T14:30");
        assert_eq!(
            parse_with("dddd DD MMM YYYY HH:mm", "Monday 01 Jan 2024 14:30"),
            want
        );
        assert_eq!(
            parse_with("ddd, D MMM YYYY HH:mm", "mon, 1 Jan 2024 14:30"),
            want
        );
        assert_eq!(parse_with("dd D.M.YYYY H:mm", "Mo 1.1.2024 14:30"), want);
        assert_eq!(
            parse_with("YYYY-MM-DDTHH:mmZ", "2024-01-01T14:30+02:00"),
            want
        );
        assert_eq!(
            parse_with("YYYY-MM-DDTHH:mmZZ", "2024-01-01T14:30-0530"),
            want
        );
        assert_eq!(parse_with("YYYY-MM-DDTHH:mmZ", "2024-01-01T14:30Z"), want);
        // The name must be one, whichever day it is; a zone must be whole.
        assert_eq!(
            parse_with("dddd DD MMM YYYY", "Friday 01 Jan 2024"),
            parse_iso("2024-01-01")
        );
        assert_eq!(parse_with("dddd DD MMM YYYY", "Someday 01 Jan 2024"), None);
        assert_eq!(parse_with("YYYY-MM-DDZ", "2024-01-01+2"), None);
        // Seconds and thousandths from 1970 stand alone.
        assert_eq!(parse_with("X", "86400"), Some(DAY));
        assert_eq!(parse_with("x", "86400000"), Some(DAY));
        assert_eq!(parse_with("X YYYY", "86400 2024"), None);
        // After other parts they say everything, so those are not used.
        assert_eq!(parse_with("YYYY X", "2024 86400"), Some(DAY));
    }

    #[test]
    fn dates_are_written_by_a_format() {
        let t = parse_iso("2014-01-06T17:05:09.042").unwrap();
        assert_eq!(format_with("%Y-%m-%d", t), "2014-01-06");
        assert_eq!(
            format_with("%a %e %b %y, %A in %B", t),
            "Mon  6 Jan 14, Monday in January"
        );
        assert_eq!(format_with("%H:%M:%S.%L %I %p", t), "17:05:09.042 05 PM");
        assert_eq!(format_with("%j %U %W %u %w", t), "006 01 01 1 1");
        assert_eq!(format_with("100%% %k %-k %", t), "100% %k %-k %");
        // More letters, and what stands between the percent sign and the
        // letter.
        assert_eq!(
            format_with("%-d.%-m. %_d %0e %-H %-j", t),
            "6.1.  6 06 17 6"
        );
        assert_eq!(format_with("%q %f %Q", t), "1 042000 1389027909042");
        assert_eq!(
            format_with("%x | %X | %c", t),
            "1/6/2014 | 5:05:09 PM | 1/6/2014, 5:05:09 PM"
        );
        assert_eq!(format_with("[%Z]", t), "[]");
        // The weeks of the ISO calendar at the turn of a year.
        let iso = |s: &str| format_with("%G-W%V-%u %g", parse_iso(s).unwrap());
        assert_eq!(iso("2024-12-29"), "2024-W52-7 24");
        assert_eq!(iso("2024-12-30"), "2025-W01-1 25");
        assert_eq!(iso("2021-01-03"), "2020-W53-7 20");
        assert_eq!(iso("2021-01-04"), "2021-W01-1 21");
        assert_eq!(iso("0001-01-01"), "0001-W01-1 01");
        assert_eq!(iso("9999-12-31"), "9999-W52-5 99");
        // The weeks counted from Sunday and from Monday, and the day of the
        // year, at the ends of years.
        let weeks = |s: &str| format_with("%j %U %W", parse_iso(s).unwrap());
        assert_eq!(weeks("2024-01-01"), "001 00 01");
        assert_eq!(weeks("2024-12-31"), "366 52 53");
        assert_eq!(weeks("2023-01-01"), "001 01 00");
        assert_eq!(weeks("2023-12-31"), "365 53 52");
        assert_eq!(format_with("%s", DAY), "86400");
        assert_eq!(
            format_with("%I %p", parse_iso("2014-01-06T00:30").unwrap()),
            "12 AM"
        );
        assert_eq!(
            format_with("%U %W", parse_iso("2023-01-01").unwrap()),
            "01 00"
        );
        assert_eq!(format_with("%Y", i64::MAX), "9999");
    }

    #[test]
    fn lengths_of_time() {
        assert_eq!(parse_duration("3d"), Some((3.0, Unit::Day)));
        assert_eq!(parse_duration("1.5w"), Some((1.5, Unit::Week)));
        assert_eq!(parse_duration("24h"), Some((24.0, Unit::Hour)));
        assert_eq!(parse_duration("90m"), Some((90.0, Unit::Minute)));
        assert_eq!(parse_duration("2M"), Some((2.0, Unit::Month)));
        assert_eq!(parse_duration("250ms"), Some((250.0, Unit::Millisecond)));
        for bad in [
            "", "d", "3", "3 d", "-3d", "3days", ".5d", "3.d", "1.2.3d", "1e3d", "infd",
        ] {
            assert_eq!(parse_duration(bad), None, "{bad}");
        }
        let t = parse_iso("2024-01-31").unwrap();
        assert_eq!(add(t, 1.0, Unit::Month), parse_iso("2024-02-29"));
        assert_eq!(add(t, 1.0, Unit::Year), parse_iso("2025-01-31"));
        assert_eq!(add(t, 13.0, Unit::Month), parse_iso("2025-02-28"));
        assert_eq!(add(t, 1.5, Unit::Day), parse_iso("2024-02-01T12:00"));
        assert_eq!(add(t, 0.5, Unit::Month), parse_iso("2024-02-15"));
        assert_eq!(add(t, 2.0, Unit::Week), parse_iso("2024-02-14"));
        assert_eq!(add(t, 0.0, Unit::Day), Some(t));
        assert_eq!(add(t, 1e9, Unit::Year), None);
        assert_eq!(add(t, 9000.0, Unit::Year), None);
        assert_eq!(add(t, 1e300, Unit::Millisecond), None);
        assert_eq!(add(t, f64::NAN, Unit::Day), None);
        assert_eq!(add(t, -1.0, Unit::Day), None);
        assert_eq!(add_months(t, i64::MAX), None);
    }
}
