//! Finds trips from the days and locations of photos.
//!
//! A day begins at midnight in the zone of the timeline, so that a trip covers the days
//! that the library shows, even where the photos were taken in another zone. Photos without
//! a date or a location decide nothing. A trip still shows them when they are from its days.
//!
//! Home is the square of 0.1 degrees with photos on the most days of a year. A year with
//! photos on few days takes the home of the whole library, or its only holiday would be home.
//! A day is away if most of its located photos are more than 50 km from home.
//! A trip is at least two days away, with at most one undecided day between two of them.
//! Longer than two months is living there.
use chrono::{Datelike, NaiveDate};
use std::{cmp::Reverse, collections::BTreeMap};

const AWAY_KILOMETERS: f64 = 50.;
const DAYS_TO_KNOW_HOME: usize = 14;
const SHORTEST_DAYS: i64 = 2;
const LONGEST_DAYS: i64 = 60;
const LARGEST_STEP: i64 = 2;

#[derive(Debug, Clone, Copy)]
pub(crate) struct DayPlace {
    pub(crate) day: NaiveDate,
    pub(crate) latitude: f64,
    pub(crate) longitude: f64,
    pub(crate) photos: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Trip {
    pub(crate) first: NaiveDate,
    pub(crate) last: NaiveDate,
    /// The location with the most photos.
    pub(crate) latitude: f64,
    pub(crate) longitude: f64,
}

type Days<'a> = BTreeMap<NaiveDate, Vec<&'a DayPlace>>;
type Point = (f64, f64);

/// The latest trip is first.
pub(crate) fn trips(places: &[DayPlace]) -> Vec<Trip> {
    let mut days = Days::new();
    for place in places.iter().filter(|place| place.photos > 0) {
        days.entry(place.day).or_default().push(place);
    }
    let Some(usual) = home(&days, None) else {
        return vec![];
    };
    let mut homes = BTreeMap::new();
    let mut runs: Vec<Vec<NaiveDate>> = vec![];
    let mut returned = true;
    for (&day, places) in &days {
        let home = *homes
            .entry(day.year())
            .or_insert_with(|| home(&days, Some(day.year())).unwrap_or(usual));
        if !is_away(places, home) {
            returned = true;
            continue;
        }
        match runs.last_mut() {
            Some(run) if !returned && follows(run, day) => run.push(day),
            _ => runs.push(vec![day]),
        }
        returned = false;
    }
    runs.iter()
        .rev()
        .filter_map(|run| trip(run, &days))
        .collect()
}

fn follows(run: &[NaiveDate], day: NaiveDate) -> bool {
    run.last()
        .is_some_and(|last| (day - *last).num_days() <= LARGEST_STEP)
}

#[allow(clippy::cast_possible_truncation)]
fn square(place: &DayPlace) -> (i32, i32) {
    let index = |degrees: f64| (degrees * 10.).floor() as i32;
    (index(place.latitude), index(place.longitude))
}

/// None for a year with photos on too few days.
fn home(days: &Days<'_>, year: Option<i32>) -> Option<Point> {
    let mut squares: BTreeMap<(i32, i32), BTreeMap<NaiveDate, u32>> = BTreeMap::new();
    let mut count = 0;
    for (&day, places) in days {
        if year.is_some_and(|year| year != day.year()) {
            continue;
        }
        count += 1;
        for place in places {
            *squares
                .entry(square(place))
                .or_default()
                .entry(day)
                .or_default() += place.photos;
        }
    }
    if year.is_some() && count < DAYS_TO_KNOW_HOME {
        return None;
    }
    let (square, _) = squares
        .iter()
        .max_by_key(|(square, days)| (days.len(), days.values().sum::<u32>(), Reverse(**square)))?;
    let center = |index: i32| (f64::from(index) + 0.5) / 10.;
    Some((center(square.0), center(square.1)))
}

fn is_away(places: &[&DayPlace], home: Point) -> bool {
    let total: u32 = places.iter().map(|place| place.photos).sum();
    let away: u32 = places
        .iter()
        .filter(|place| kilometers((place.latitude, place.longitude), home) > AWAY_KILOMETERS)
        .map(|place| place.photos)
        .sum();
    away * 2 > total
}

fn kilometers(a: Point, b: Point) -> f64 {
    let (from, to) = (a.0.to_radians(), b.0.to_radians());
    let north = ((to - from) / 2.).sin();
    let east = ((b.1 - a.1).to_radians() / 2.).sin();
    let chord = north * north + from.cos() * to.cos() * east * east;
    2. * 6371. * chord.sqrt().min(1.).asin()
}

fn trip(run: &[NaiveDate], days: &Days<'_>) -> Option<Trip> {
    let (first, last) = (*run.first()?, *run.last()?);
    if !(SHORTEST_DAYS..=LONGEST_DAYS).contains(&((last - first).num_days() + 1)) {
        return None;
    }
    let mut squares: BTreeMap<(i32, i32), (u32, &DayPlace)> = BTreeMap::new();
    for place in run.iter().filter_map(|day| days.get(day)).flatten() {
        let most = squares.entry(square(place)).or_insert((0, place));
        most.0 += place.photos;
        if place.photos > most.1.photos {
            most.1 = place;
        }
    }
    let (_, (_, place)) = squares
        .iter()
        .max_by_key(|(square, (photos, _))| (*photos, Reverse(**square)))?;
    Some(Trip {
        first,
        last,
        latitude: place.latitude,
        longitude: place.longitude,
    })
}

#[cfg(test)]
mod tests;
