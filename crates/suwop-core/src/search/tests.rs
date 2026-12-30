use super::{Phrase, content, day, fold, interpret, same_kana, titles};
use suwop_repository::{
    metadata::{EDITED, MediaKind, rated},
    model::Provider,
    search::Term,
};

const WEDNESDAY: i32 = 20_261_223;
const SUNDAY: i32 = 20_261_227;

fn terms_on(query: &str, today: i32) -> Vec<Term> {
    interpret(query, day(today))
        .into_iter()
        .map(Phrase::into_term)
        .collect()
}

fn terms(query: &str) -> Vec<Term> {
    terms_on(query, WEDNESDAY)
}

fn is_text(term: &Term, text: &str) -> bool {
    *term
        == Term {
            text: Some(same_kana(text)),
            contents: true,
            ..Term::default()
        }
}

#[test]
fn dates_with_a_year_are_exact_days_or_written_so() {
    for (query, from, to) in [
        ("2025年", 20_250_101, 20_251_231),
        ("２０２５年", 20_250_101, 20_251_231),
        ("2025年7月", 20_250_701, 20_250_731),
        ("2025年7月10日", 20_250_710, 20_250_710),
        ("2025年七月", 20_250_701, 20_250_731),
        ("令和7年", 20_250_101, 20_251_231),
        ("令和元年", 20_190_101, 20_191_231),
        ("平成30年8月", 20_180_801, 20_180_831),
        ("昭和60年", 19_850_101, 19_851_231),
        ("大正15年", 19_260_101, 19_261_231),
        ("2010年代", 20_100_101, 20_191_231),
        ("90年代", 19_900_101, 19_991_231),
        ("00年代", 20_000_101, 20_091_231),
    ] {
        let found = terms(query);
        assert_eq!(found.len(), 1, "{query}");
        assert_eq!(found[0].days, [(from, to)], "{query}");
        assert_eq!(found[0].text, Some(fold(query)));
        assert!(found[0].whole_numbers, "{query}");
    }
}

#[test]
fn a_number_like_a_date_is_also_a_word() {
    for (query, from, to) in [
        ("2025", 20_250_101, 20_251_231),
        ("202507", 20_250_701, 20_250_731),
        ("20250710", 20_250_710, 20_250_710),
    ] {
        let found = interpret(query, None);
        assert_eq!(found.len(), 1, "{query}");
        assert_eq!(found[0].album_words(), Some(query));
        assert_eq!(found[0].term.days, [(from, to)], "{query}");
        assert_eq!(found[0].term.text.as_deref(), Some(query));
        assert!(!found[0].term.whole_numbers, "{query}");
    }
    for query in ["1234", "202513", "20250732", "2025071", "20250710_1.jpg"] {
        assert!(is_text(&terms(query)[0], query), "{query}");
    }
    assert_eq!(terms("2025の夏").len(), 2);
}

#[test]
fn separated_dates_also_match_names() {
    for (query, from, to) in [
        ("2025/7", 20_250_701, 20_250_731),
        ("2025-07-10", 20_250_710, 20_250_710),
        ("2025.7.10", 20_250_710, 20_250_710),
    ] {
        let found = terms(query);
        assert_eq!(found.len(), 1, "{query}");
        assert_eq!(found[0].days, [(from, to)], "{query}");
        assert_eq!(found[0].text.as_deref(), Some(query));
    }
}

#[test]
fn months_without_a_year_match_every_year() {
    for (query, from, to) in [
        ("7月", 701, 731),
        ("十二月", 1201, 1231),
        ("7月10日", 710, 710),
        ("7/10", 710, 710),
    ] {
        let found = terms(query);
        assert_eq!(found.len(), 1, "{query}");
        assert_eq!(found[0].yearly, [(from, to)], "{query}");
        assert_eq!(found[0].text.as_deref(), Some(query));
    }
}

#[test]
fn impossible_dates_stay_text() {
    for query in [
        "13月",
        "2025年13月40日",
        "7月32日",
        "13/40",
        "3日",
        "95年代",
    ] {
        let found = terms(query);
        assert_eq!(found.len(), 1, "{query}");
        assert!(is_text(&found[0], query), "{query}");
    }
}

#[test]
fn relative_days_count_from_the_day_of_the_search() {
    for (query, from, to) in [
        ("今日", 20_261_223, 20_261_223),
        ("昨日", 20_261_222, 20_261_222),
        ("きのう", 20_261_222, 20_261_222),
        ("一昨日", 20_261_221, 20_261_221),
        ("今週", 20_261_220, 20_261_227),
        ("先週", 20_261_213, 20_261_220),
        ("先々週", 20_261_206, 20_261_213),
        ("先週末", 20_261_219, 20_261_220),
        ("今月", 20_261_201, 20_261_231),
        ("先月", 20_261_101, 20_261_130),
        ("先々月", 20_261_001, 20_261_031),
        ("今年", 20_260_101, 20_261_231),
        ("去年", 20_250_101, 20_251_231),
        ("昨年", 20_250_101, 20_251_231),
        ("一昨年", 20_240_101, 20_241_231),
        ("最近", 20_261_123, 20_261_223),
        ("3日前", 20_261_220, 20_261_220),
        ("二週間前", 20_261_206, 20_261_213),
        ("3か月前", 20_260_901, 20_260_930),
        ("十ヶ月前", 20_260_201, 20_260_228),
        ("5年前", 20_210_101, 20_211_231),
    ] {
        let expected = Term {
            days: vec![(from, to)],
            ..Term::default()
        };
        assert_eq!(terms(query), [expected], "{query}");
    }
}

#[test]
fn the_same_time_of_another_year_is_one_period() {
    for (query, from, to) in [
        ("去年の今日", 20_251_223, 20_251_223),
        ("1年前の今日", 20_251_223, 20_251_223),
        ("3年前の今月", 20_231_201, 20_231_231),
        ("去年の今週", 20_251_221, 20_251_228),
        ("去年の今頃", 20_251_209, 20_260_106),
    ] {
        let expected = Term {
            days: vec![(from, to)],
            ..Term::default()
        };
        assert_eq!(terms(query), [expected], "{query}");
    }
    assert_eq!(
        terms_on("去年の今日", 20_240_229)[0].days,
        [(20_230_228, 20_230_228)]
    );
    let found = terms("去年の今日子");
    assert_eq!(found[0].days, [(20_250_101, 20_251_231)]);
    assert!(is_text(&found[1], "今日子"));
}

#[test]
fn a_week_includes_both_sunday_and_monday_starts() {
    for (query, from, to) in [
        ("今週", 20_261_221, 20_270_102),
        ("先週", 20_261_214, 20_261_226),
        ("先週末", 20_261_219, 20_261_220),
    ] {
        assert_eq!(terms_on(query, SUNDAY)[0].days, [(from, to)], "{query}");
    }
}

#[test]
fn relative_words_are_text_without_a_day() {
    let found = interpret("去年 2025年", None);
    assert_eq!(found.len(), 2);
    assert!(is_text(&found[0].term, "去年"));
    assert_eq!(found[1].term.days, [(20_250_101, 20_251_231)]);
}

#[test]
fn words_that_begin_like_a_condition_stay_whole() {
    for query in [
        "木の実",
        "夏祭り",
        "春日",
        "今日子",
        "今年度",
        "動画編集",
        "rawson",
        "の",
        "7月号",
        "海の動画集",
    ] {
        let found = terms(query);
        assert_eq!(found.len(), 1, "{query}");
        assert!(is_text(&found[0], query), "{query}");
    }
}

#[test]
fn a_sentence_splits_into_conditions_and_words() {
    let found = terms("去年の夏の海");
    assert_eq!(found.len(), 3);
    assert_eq!(found[0].days, [(20_250_101, 20_251_231)]);
    assert_eq!(found[1].yearly, [(601, 831)]);
    assert!(is_text(&found[2], "海"));

    let found = terms("2025年7月の動画");
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].days, [(20_250_701, 20_250_731)]);
    assert_eq!(found[1].flags, 2);

    let found = terms("海の動画");
    assert_eq!(found.len(), 2);
    assert!(is_text(&found[0], "海"));
    assert_eq!(found[1].flags, 2);

    let found = terms("昨日撮った写真");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].days, [(20_261_222, 20_261_222)]);

    let found = terms("去年 夏");
    assert_eq!(found, terms("去年夏"));
}

#[test]
fn words_about_when_a_photo_was_taken_add_nothing() {
    for (query, plain) in [
        ("2025年撮影の写真", "2025年"),
        ("2025年に撮影した写真", "2025年"),
        ("去年の夏ごろに撮った写真", "去年夏"),
        ("去年の夏ごろ撮った動画", "去年夏 動画"),
        ("夏の頃の海", "夏 海"),
        ("夏頃の海", "夏 海"),
        ("夏ごろ、海", "夏 海"),
        ("去年に海", "去年 海"),
    ] {
        assert_eq!(terms(query), terms(plain), "{query}");
    }
}

#[test]
fn only_one_connector_is_taken_from_a_word() {
    for (query, word) in [
        ("夏ののれん", "のれん"),
        ("冬にに", "に"),
        ("冬のコロッケ", "コロッケ"),
    ] {
        let found = terms(query);
        assert_eq!(found.len(), 2, "{query}");
        assert!(is_text(&found[1], word), "{query}");
    }
}

#[test]
fn a_condition_is_recognized_in_either_kana() {
    for (query, plain) in [
        ("くりすます", "クリスマス"),
        ("はろうぃんの海", "ハロウィンの海"),
        ("びでお", "ビデオ"),
        ("オ気ニ入リ", "お気に入り"),
        ("キノウ", "きのう"),
        ("オトトシ", "おととし"),
        ("去年ノ今日", "去年の今日"),
    ] {
        assert_eq!(terms(query), terms(plain), "{query}");
    }
    let content = content(interpret("くりすます", None));
    assert_eq!(content.text, "クリスマス");
}

#[test]
fn media_and_storage_names_are_conditions() {
    for (query, flags) in [
        ("お気に入り", 1),
        ("動画", 2),
        ("ビデオ", 2),
        ("Video", 2),
        ("Live Photos", 4),
        ("ライブフォト", 4),
        ("RAW", 8),
    ] {
        let found = terms(query);
        assert_eq!(found.len(), 1, "{query}");
        assert_eq!(found[0].flags, flags, "{query}");
    }
    for (query, provider) in [
        ("iCloud", Provider::Apple),
        ("Immich", Provider::Immich),
        ("amazon", Provider::Amazon),
    ] {
        assert_eq!(terms(query)[0].provider, Some(provider), "{query}");
    }
}

#[test]
fn kinds_are_conditions_that_a_name_can_also_meet() {
    for (query, kind) in [
        ("スクリーンショット", MediaKind::Screenshots),
        ("すくしょ", MediaKind::Screenshots),
        ("Screenshots", MediaKind::Screenshots),
        ("去年のスクリーンショット", MediaKind::Screenshots),
        ("海のパノラマ写真", MediaKind::Panoramas),
        ("ﾎﾟｰﾄﾚｰﾄ", MediaKind::Portraits),
        ("スローモーション", MediaKind::SlowMotion),
        ("slo-mo", MediaKind::SlowMotion),
        ("HDR", MediaKind::Hdr),
        ("GIF", MediaKind::Animated),
        ("自撮り", MediaKind::Selfies),
        ("画面収録", MediaKind::ScreenRecordings),
        ("ループ", MediaKind::Looping),
    ] {
        let found = interpret(query, day(WEDNESDAY));
        let last = &found[found.len() - 1];
        assert_eq!(last.term.flags, kind.flag(), "{query}");
        assert!(last.term.contents && last.album_words().is_some());
    }
    for query in ["screenshot_1", "gift", "自撮り棒", "loops1", "バースト10連"] {
        let found = terms(query);
        assert_eq!(found.len(), 1, "{query}");
        assert!(is_text(&found[0], query), "{query}");
    }
    let edited = &terms("編集済みの動画");
    assert_eq!((edited[0].flags, edited[1].flags), (EDITED, 2));
}

#[test]
fn only_what_a_picture_can_show_is_compared_with_pictures() {
    for (query, text, title) in [
        ("海 パノラマ", "海", "海"),
        ("去年のパノラマ", "パノラマ", "ぱのらま"),
        ("星4以上", "", "星4以上"),
        ("海 星4以上", "海", "海"),
        ("編集済み", "", "編集済み"),
        ("編集済みのパノラマ", "パノラマ", "ぱのらま"),
    ] {
        let phrases = interpret(query, day(WEDNESDAY));
        assert_eq!(titles(&phrases), [title], "{query}");
        assert_eq!(content(phrases).text, text, "{query}");
    }
}

#[test]
fn stars_can_be_written_or_drawn() {
    for (query, accepted) in [
        ("星4以上", 4..=5),
        ("星４つ以上", 4..=5),
        ("四つ星以上", 4..=5),
        ("★4以上", 4..=5),
        ("★★★★以上", 4..=5),
        ("星3以下", 1..=3),
        ("★5", 5..=5),
        ("星5", 5..=5),
        ("★☆☆☆☆", 1..=1),
        ("★★★☆☆", 3..=3),
        ("3つ星", 3..=3),
        ("星一つ", 1..=1),
    ] {
        let found = terms(query);
        assert_eq!(found.len(), 1, "{query}");
        let flags = accepted.fold(0, |all, stars| all | rated(stars));
        assert_eq!(found[0].flags, flags, "{query}");
        assert_eq!(found[0].text, Some(same_kana(query)), "{query}");
    }
    let found = terms("去年の星4以上の写真");
    assert_eq!(found.len(), 2);
    assert_eq!(found[1].flags, rated(4) | rated(5));
    for query in [
        "星6",
        "星0",
        "星10",
        "星空",
        "★",
        "☆",
        "三つ星レストラン",
        "★★★★★★",
        "4つ",
    ] {
        let found = terms(query);
        assert_eq!(found.len(), 1, "{query}");
        assert!(is_text(&found[0], query), "{query}");
    }
}

#[test]
fn live_alone_is_a_word() {
    let found = terms("live concert");
    assert_eq!(found.len(), 2);
    assert!(is_text(&found[0], "live"));
}

#[test]
fn photo_words_add_nothing_beside_other_words() {
    assert_eq!(terms("海の写真"), terms("海"));
    assert_eq!(terms("夏の写真"), terms("夏"));
    assert!(is_text(&terms("写真")[0], "写真"));
}

#[test]
fn widths_and_marks_fold_to_one_spelling() {
    for (typed, folded) in [
        ("ＩＭＧ＿１", "img_1"),
        ("ｶﾞｯｺｳ", "ガッコウ"),
        ("ﾊﾟﾝ", "パン"),
        ("か\u{3099}っき", "がっき"),
        ("ハ\u{309A}ン", "パン"),
        ("ウ\u{3099}", "ヴ"),
        ("Straße", "straße"),
    ] {
        assert_eq!(fold(typed), folded);
    }
    assert_eq!(same_kana("サクラ"), same_kana("さくら"));
}

#[test]
fn a_word_is_looked_up_in_one_spelling() {
    for query in [
        "がっき",
        "ガッキ",
        "ｶﾞｯｷ",
        "か\u{3099}っき",
        "カ\u{3099}ッキ",
    ] {
        assert!(is_text(&terms(query)[0], "がっき"), "{query:?}");
    }
}

#[test]
fn an_album_is_named_after_the_subject() {
    for (query, expected) in [
        ("去年の夏の海", vec!["海"]),
        ("海 2025", vec!["海", "2025"]),
        ("お正月", vec!["お正月"]),
        ("夏休み 2025年", vec!["夏休み"]),
        ("ハロウィン 動画", vec!["はろうぃん"]),
        ("動画", vec![]),
        ("2025年", vec![]),
        ("", vec![]),
    ] {
        assert_eq!(
            titles(&interpret(query, day(WEDNESDAY))),
            expected,
            "{query}"
        );
    }
}

#[test]
fn only_describing_words_are_compared_with_pictures() {
    for (query, text, conditions) in [
        ("去年の夏の海", "海", 2),
        ("去年の夏", "夏", 1),
        ("海 夕焼け", "海 夕焼け", 0),
        ("赤い車 動画", "赤い車", 1),
        ("apple", "apple", 0),
        ("immich", "", 1),
        ("amazon", "", 1),
        ("IMG_0001", "", 1),
        ("a", "", 1),
        ("2025年", "", 1),
        ("動画", "", 1),
        ("", "", 0),
    ] {
        let content = content(interpret(query, day(WEDNESDAY)));
        assert_eq!(content.text, text, "{query}");
        assert_eq!(content.terms.len(), conditions, "{query}");
    }
}

#[test]
fn very_long_words_are_one_text() {
    let query = "夏".repeat(65);
    let found = terms(&query);
    assert_eq!(found.len(), 1);
    assert!(is_text(&found[0], &query));
}

#[test]
fn days_reject_impossible_calendar_values() {
    assert!(day(20_260_229).is_none());
    assert!(day(-1).is_none());
    assert!(day(20_240_229).is_some());
}
