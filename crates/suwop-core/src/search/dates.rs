use super::{Phrase, after};
use chrono::{Datelike, Days, Months, NaiveDate};
use suwop_repository::search::Term;

const ERAS: [(&str, i32); 4] = [
    ("令和", 2018),
    ("平成", 1988),
    ("昭和", 1925),
    ("大正", 1911),
];
const RECENT_DAYS: u64 = 30;

pub(super) fn read(word: &str, today: Option<NaiveDate>) -> Option<(Phrase, &str)> {
    dated(word)
        .or_else(|| today.and_then(|today| relative(word, today)))
        .or_else(|| month_of_any_year(word))
        .or_else(|| separated(word))
        .or_else(|| compact(word))
}

fn typed<'a>(word: &'a str, rest: &str) -> &'a str {
    &word[..word.len() - rest.len()]
}

fn days(from: i32, to: i32) -> Phrase {
    Phrase::condition(Term {
        days: vec![(from, to)],
        ..Term::default()
    })
}

fn yearly(from: i32, to: i32) -> Phrase {
    Phrase::condition(Term {
        yearly: vec![(from, to)],
        ..Term::default()
    })
}

fn number(date: NaiveDate) -> i32 {
    date.year() * 10000 + (date.month() * 100 + date.day()).cast_signed()
}

fn digits(word: &str) -> Option<(i32, &str)> {
    let end = word
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(word.len());
    if !(1..=4).contains(&end) {
        return None;
    }
    Some((word[..end].parse().ok()?, &word[end..]))
}

pub(super) fn small_number(word: &str) -> Option<(i32, &str)> {
    if let Some(found) = digits(word) {
        return Some(found);
    }
    let digit = |character| {
        "一二三四五六七八九"
            .chars()
            .zip(1..)
            .find_map(|(numeral, value)| (numeral == character).then_some(value))
    };
    let mut total = 0;
    let mut last = None;
    let mut end = 0;
    for (at, character) in word.char_indices() {
        if character == '十' && total < 10 {
            total = 10 * last.take().unwrap_or(1);
        } else if last.is_none()
            && let Some(value) = digit(character)
        {
            last = Some(value);
        } else {
            break;
        }
        end = at + character.len_utf8();
    }
    let value = total + last.unwrap_or(0);
    (value > 0).then_some((value, &word[end..]))
}

fn unit(word: &str, name: char, limit: i32) -> Option<(i32, &str)> {
    let (value, rest) = small_number(word)?;
    let rest = rest.strip_prefix(name)?;
    (1..=limit).contains(&value).then_some((value, rest))
}

fn year(word: &str) -> Option<(i32, &str)> {
    for (era, before) in ERAS {
        if let Some(rest) = word.strip_prefix(era) {
            let (value, rest) = rest
                .strip_prefix('元')
                .map(|rest| (1, rest))
                .or_else(|| digits(rest))?;
            return Some((before + value, rest.strip_prefix('年')?));
        }
    }
    let (value, rest) = digits(word)?;
    let rest = rest.strip_prefix('年')?;
    (1800..=2200).contains(&value).then_some((value, rest))
}

fn dated(word: &str) -> Option<(Phrase, &str)> {
    let (phrase, rest) = decade(word).or_else(|| dated_from_year(word))?;
    Some((phrase.or_written(typed(word, rest)), rest))
}

fn dated_from_year(word: &str) -> Option<(Phrase, &str)> {
    let (year, rest) = year(word)?;
    let from = year * 10000;
    let Some((month, rest)) = unit(rest, '月', 12) else {
        return Some((days(from + 101, from + 1231), rest));
    };
    let from = from + month * 100;
    Some(match unit(rest, '日', 31) {
        Some((day, rest)) => (days(from + day, from + day), rest),
        None => (days(from + 1, from + 31), rest),
    })
}

fn decade(word: &str) -> Option<(Phrase, &str)> {
    let (value, rest) = digits(word)?;
    let rest = rest.strip_prefix("年代")?;
    if value % 10 != 0 {
        return None;
    }
    let first = match value {
        1800..=2200 => value,
        50..=90 => 1900 + value,
        0..=40 => 2000 + value,
        _ => return None,
    };
    Some((days(first * 10000 + 101, (first + 9) * 10000 + 1231), rest))
}

fn month_of_any_year(word: &str) -> Option<(Phrase, &str)> {
    let (month, rest) = unit(word, '月', 12)?;
    let (phrase, rest) = match unit(rest, '日', 31) {
        Some((day, rest)) => (yearly(month * 100 + day, month * 100 + day), rest),
        None => (yearly(month * 100 + 1, month * 100 + 31), rest),
    };
    Some((phrase.or_written(typed(word, rest)), rest))
}

/// "2025/7", "2025-07-10" and "2025.7.10" are also common in file names.
fn separated(word: &str) -> Option<(Phrase, &str)> {
    let (first, rest) = digits(word)?;
    let mark = rest
        .chars()
        .next()
        .filter(|mark| matches!(mark, '-' | '/' | '.'))?;
    let part = |word, limit| {
        let (value, rest) = digits(word)?;
        (1..=limit).contains(&value).then_some((value, rest))
    };
    let (phrase, rest) = if (1800..=2200).contains(&first) {
        let (month, rest) = part(&rest[1..], 12)?;
        let from = first * 10000 + month * 100;
        match rest.strip_prefix(mark).and_then(|rest| part(rest, 31)) {
            Some((day, rest)) => (days(from + day, from + day), rest),
            None => (days(from + 1, from + 31), rest),
        }
    } else if mark == '/' && (1..=12).contains(&first) {
        let (day, rest) = part(&rest[1..], 31)?;
        (yearly(first * 100 + day, first * 100 + day), rest)
    } else {
        return None;
    };
    Some((phrase.or_written(typed(word, rest)), rest))
}

/// "2025", "202507" and "20250710" are words too, so they also find names and albums.
fn compact(word: &str) -> Option<(Phrase, &str)> {
    let end = word
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(word.len());
    let (number, rest) = word.split_at(end);
    let value: i32 = number.parse().ok()?;
    let (from, to) = match number.len() {
        4 => (value * 10000 + 101, value * 10000 + 1231),
        6 => (value * 100 + 1, value * 100 + 31),
        8 => (value, value),
        _ => return None,
    };
    let (year, month, day) = (from / 10000, from / 100 % 100, from % 100);
    if !(1800..=2200).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut phrase = Phrase::words(number);
    phrase.term.days = vec![(from, to)];
    Some((phrase, rest))
}

type Span = (NaiveDate, NaiveDate);
type SpanFrom = fn(NaiveDate) -> Option<Span>;

fn relative(word: &str, today: NaiveDate) -> Option<(Phrase, &str)> {
    const YEARS: [(&str, u32); 6] = [
        ("一昨年", 2),
        ("おととし", 2),
        ("昨年", 1),
        ("去年", 1),
        ("今年", 0),
        ("本年", 0),
    ];
    const NAMES: [(&str, SpanFrom); 15] = [
        ("一昨日", |today| day_before(today, 2)),
        ("おととい", |today| day_before(today, 2)),
        ("昨日", |today| day_before(today, 1)),
        ("きのう", |today| day_before(today, 1)),
        ("今日", |today| day_before(today, 0)),
        ("きょう", |today| day_before(today, 0)),
        ("本日", |today| day_before(today, 0)),
        ("先週末", last_weekend),
        ("先々週", |today| week_before(today, 2)),
        ("先週", |today| week_before(today, 1)),
        ("今週", |today| week_before(today, 0)),
        ("先々月", |today| month_before(today, 2)),
        ("先月", |today| month_before(today, 1)),
        ("今月", |today| month_before(today, 0)),
        ("最近", |today| {
            Some((today.checked_sub_days(Days::new(RECENT_DAYS))?, today))
        }),
    ];
    for (name, span) in NAMES {
        if let Some(rest) = after(word, name) {
            return Some((between(span(today)?), rest));
        }
    }
    for (name, count) in YEARS {
        if let Some(rest) = after(word, name) {
            return within_year_before(today, count, rest);
        }
    }
    let (count, rest) = small_number(word)?;
    let count = u32::try_from(count).ok()?;
    let (span, rest) = if let Some(rest) = rest.strip_prefix("日前") {
        (day_before(today, count), rest)
    } else if let Some(rest) = rest.strip_prefix("週間前") {
        (week_before(today, count), rest)
    } else if let Some(rest) = rest.strip_prefix("年前") {
        return within_year_before(today, count, rest);
    } else {
        let mut counted = rest.chars();
        counted
            .next()
            .filter(|counter| matches!(counter, 'か' | 'ヶ' | 'カ' | 'ヵ' | 'ケ' | '箇'))?;
        (
            month_before(today, count),
            counted.as_str().strip_prefix("月前")?,
        )
    };
    Some((between(span?), rest))
}

fn between((from, to): Span) -> Phrase {
    days(number(from), number(to))
}

/// "去年の今日" is one day, although no day is in both "去年" and "今日".
fn within_year_before(today: NaiveDate, count: u32, rest: &str) -> Option<(Phrase, &str)> {
    const SAME: [(&str, SpanFrom); 9] = [
        ("今日", |then| day_before(then, 0)),
        ("きょう", |then| day_before(then, 0)),
        ("同じ日", |then| day_before(then, 0)),
        ("今週", |then| week_before(then, 0)),
        ("今月", |then| month_before(then, 0)),
        ("同じ月", |then| month_before(then, 0)),
        ("今頃", around),
        ("今ごろ", around),
        ("いまごろ", around),
    ];
    let then = today.checked_sub_months(Months::new(count.checked_mul(12)?))?;
    let day = after(rest, "の").unwrap_or(rest);
    let same = SAME.iter().find_map(|(name, span)| {
        let rest = after(day, name)?;
        super::after_boundary(rest, Some(today))?;
        Some((between(span(then)?), rest))
    });
    same.or_else(|| Some((between(year_before(today, count)?), rest)))
}

fn around(day: NaiveDate) -> Option<Span> {
    let reach = Days::new(14);
    Some((day.checked_sub_days(reach)?, day.checked_add_days(reach)?))
}

fn day_before(today: NaiveDate, count: u32) -> Option<Span> {
    let day = today.checked_sub_days(Days::new(u64::from(count)))?;
    Some((day, day))
}

/// Calendars start a week on Sunday or on Monday. Include both readings.
fn week_before(today: NaiveDate, count: u32) -> Option<Span> {
    let since_sunday = today.weekday().num_days_from_sunday();
    let since_monday = today.weekday().num_days_from_monday();
    let same_day = today.checked_sub_days(Days::new(7 * u64::from(count)))?;
    Some((
        same_day.checked_sub_days(Days::new(since_sunday.max(since_monday).into()))?,
        same_day.checked_add_days(Days::new((6 - since_sunday.min(since_monday)).into()))?,
    ))
}

fn last_weekend(today: NaiveDate) -> Option<Span> {
    let since_monday = u64::from(today.weekday().num_days_from_monday());
    Some((
        today.checked_sub_days(Days::new(since_monday + 2))?,
        today.checked_sub_days(Days::new(since_monday + 1))?,
    ))
}

fn month_before(today: NaiveDate, count: u32) -> Option<Span> {
    let first = today.with_day(1)?.checked_sub_months(Months::new(count))?;
    let last = first
        .checked_add_months(Months::new(1))?
        .checked_sub_days(Days::new(1))?;
    Some((first, last))
}

fn year_before(today: NaiveDate, count: u32) -> Option<Span> {
    let year = today.year().checked_sub(i32::try_from(count).ok()?)?;
    Some((
        NaiveDate::from_ymd_opt(year, 1, 1)?,
        NaiveDate::from_ymd_opt(year, 12, 31)?,
    ))
}
