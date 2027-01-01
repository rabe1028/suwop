use super::*;

const TOKYO: Point = (35.68, 139.76);
const OSAKA: Point = (34.69, 135.50);
const SAPPORO: Point = (43.06, 141.35);
const YOKOHAMA: Point = (35.44, 139.64);

fn date(year: i32, day: u32) -> NaiveDate {
    NaiveDate::from_yo_opt(year, day).unwrap_or_default()
}

fn on(year: i32, day: u32, (latitude, longitude): Point, photos: u32) -> DayPlace {
    DayPlace {
        day: date(year, day),
        latitude,
        longitude,
        photos,
    }
}

fn at_home(year: i32, days: std::ops::RangeInclusive<u32>) -> Vec<DayPlace> {
    days.map(|day| on(year, day, TOKYO, 1)).collect()
}

fn periods(places: &[DayPlace]) -> Vec<(NaiveDate, NaiveDate)> {
    trips(places)
        .iter()
        .map(|trip| (trip.first, trip.last))
        .collect()
}

#[test]
fn days_far_from_the_usual_place_are_a_trip() {
    let mut places = at_home(2025, 1..=30);
    places.extend([on(2025, 40, OSAKA, 80), on(2025, 41, OSAKA, 90)]);
    places.extend([on(2025, 60, SAPPORO, 1), on(2025, 61, SAPPORO, 1)]);
    let found = trips(&places);
    assert_eq!(
        periods(&places),
        [
            (date(2025, 60), date(2025, 61)),
            (date(2025, 40), date(2025, 41))
        ]
    );
    assert_eq!((found[1].latitude, found[1].longitude), OSAKA);
}

#[test]
fn home_is_where_photos_are_from_the_most_days_not_the_most_photos() {
    let mut places = at_home(2025, 1..=20);
    places.extend((40..=44).map(|day| on(2025, day, OSAKA, 5000)));
    assert_eq!(periods(&places), [(date(2025, 40), date(2025, 44))]);
}

#[test]
fn a_day_at_home_ends_a_trip_and_an_unknown_day_does_not() {
    let mut places = at_home(2025, 1..=20);
    places.extend([40, 41, 43, 45].map(|day| on(2025, day, OSAKA, 2)));
    assert_eq!(periods(&places), [(date(2025, 40), date(2025, 45))]);
    places.push(on(2025, 42, TOKYO, 2));
    assert_eq!(
        periods(&places),
        [
            (date(2025, 43), date(2025, 45)),
            (date(2025, 40), date(2025, 41))
        ]
    );
}

#[test]
fn two_unknown_days_end_a_trip() {
    let mut places = at_home(2025, 1..=20);
    places.extend([40, 41, 44, 45].map(|day| on(2025, day, OSAKA, 2)));
    assert_eq!(periods(&places).len(), 2);
}

#[test]
fn one_day_or_a_place_nearby_is_not_a_trip() {
    let mut places = at_home(2025, 1..=20);
    places.push(on(2025, 40, OSAKA, 2));
    places.extend([50, 51, 52].map(|day| on(2025, day, YOKOHAMA, 2)));
    assert_eq!(trips(&places), []);
}

#[test]
fn most_photos_of_a_day_decide_and_a_tie_stays_home() {
    let mut places = at_home(2025, 1..=20);
    places.extend([
        on(2025, 40, TOKYO, 2),
        on(2025, 40, OSAKA, 3),
        on(2025, 41, OSAKA, 3),
        on(2025, 42, OSAKA, 3),
        on(2025, 42, TOKYO, 3),
    ]);
    assert_eq!(periods(&places), [(date(2025, 40), date(2025, 41))]);
}

#[test]
fn a_new_home_begins_with_its_year() {
    let mut places = at_home(2024, 1..=200);
    places.extend((1..=100).map(|day| on(2025, day, SAPPORO, 1)));
    places.extend([150, 151].map(|day| on(2025, day, TOKYO, 1)));
    assert_eq!(periods(&places), [(date(2025, 150), date(2025, 151))]);
}

#[test]
fn a_year_with_only_a_holiday_keeps_the_usual_home() {
    let mut places = at_home(2024, 1..=30);
    places.extend([10, 11, 12].map(|day| on(2025, day, OSAKA, 9)));
    assert_eq!(periods(&places), [(date(2025, 10), date(2025, 12))]);
}

#[test]
fn a_trip_may_cross_the_new_year_but_not_last_for_months() {
    let mut places = at_home(2024, 1..=30);
    places.extend([on(2024, 366, OSAKA, 1), on(2025, 1, OSAKA, 1)]);
    assert_eq!(periods(&places), [(date(2024, 366), date(2025, 1))]);
    let mut moved = at_home(2025, 1..=120);
    moved.extend((130..=190).map(|day| on(2025, day, SAPPORO, 1)));
    assert_eq!(trips(&moved), []);
    moved.pop();
    assert_eq!(trips(&moved).len(), 1);
}

#[test]
fn locations_on_both_sides_of_the_date_line_are_close() {
    assert!(kilometers((0., 179.99), (0., -179.99)) < 5.);
    assert!((kilometers(TOKYO, OSAKA) - 400.).abs() < 10.);
}

#[test]
fn the_order_of_the_photos_changes_nothing() {
    let mut places = at_home(2025, 1..=3);
    places.extend([10, 11, 12].map(|day| on(2025, day, OSAKA, 1)));
    let found = trips(&places);
    places.reverse();
    assert_eq!(trips(&places), found);
    assert_eq!(trips(&[]), []);
}
