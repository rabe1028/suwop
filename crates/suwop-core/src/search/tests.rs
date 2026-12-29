use super::{Phrase, fold, interpret, same_kana};
use suwop_catalog::{model::Provider, search::Term};

fn terms(query: &str) -> Vec<Term> {
    interpret(query)
        .into_iter()
        .map(Phrase::into_term)
        .collect()
}

fn is_text(term: &Term, text: &str) -> bool {
    *term
        == Term {
            text: Some(same_kana(text)),
            ..Term::default()
        }
}

#[test]
fn words_that_begin_like_a_condition_stay_whole() {
    for query in ["木の実", "動画編集", "rawson", "の", "海の動画集"] {
        let found = terms(query);
        assert_eq!(found.len(), 1, "{query}");
        assert!(is_text(&found[0], query), "{query}");
    }
}

#[test]
fn a_sentence_splits_into_conditions_and_words() {
    let found = terms("海の動画");
    assert_eq!(found.len(), 2);
    assert!(is_text(&found[0], "海"));
    assert_eq!(found[1].flags, 2);

    let found = terms("お気に入り 動画");
    assert_eq!(found, terms("お気に入り動画"));
}

#[test]
fn only_one_connector_is_taken_from_a_word() {
    for (query, word) in [
        ("動画ののれん", "のれん"),
        ("動画にに", "に"),
        ("動画のコロッケ", "コロッケ"),
    ] {
        let found = terms(query);
        assert_eq!(found.len(), 2, "{query}");
        assert!(is_text(&found[1], word), "{query}");
    }
}

#[test]
fn a_condition_is_recognized_in_either_kana() {
    for (query, plain) in [("びでお", "ビデオ"), ("オ気ニ入リ", "お気に入り")] {
        assert_eq!(terms(query), terms(plain), "{query}");
    }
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
fn live_alone_is_a_word() {
    let found = terms("live concert");
    assert_eq!(found.len(), 2);
    assert!(is_text(&found[0], "live"));
}

#[test]
fn photo_words_add_nothing_beside_other_words() {
    assert_eq!(terms("海の写真"), terms("海"));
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
fn very_long_words_are_one_text() {
    let query = "夏".repeat(65);
    let found = terms(&query);
    assert_eq!(found.len(), 1);
    assert!(is_text(&found[0], &query));
}
