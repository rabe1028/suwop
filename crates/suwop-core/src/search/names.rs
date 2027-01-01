use suwop_repository::metadata::MediaKind;

/// The first name is the one to show.
pub(crate) const KINDS: [(MediaKind, &[&str]); 18] = [
    (MediaKind::Photos, &["写真", "photo"]),
    (
        MediaKind::Videos,
        &["ビデオ", "動画", "ムービー", "video", "movie"],
    ),
    (
        MediaKind::Live,
        &["ライブフォト", "ライブ写真", "live photo", "livephoto"],
    ),
    (MediaKind::Raw, &["RAW"]),
    (
        MediaKind::Screenshots,
        &["スクリーンショット", "スクショ", "screenshot"],
    ),
    (MediaKind::Panoramas, &["パノラマ", "panorama"]),
    (MediaKind::Portraits, &["ポートレート", "portrait"]),
    (MediaKind::Hdr, &["HDR"]),
    (MediaKind::Animated, &["アニメーション", "gif", "animation"]),
    (MediaKind::Spatial, &["空間写真", "空間ビデオ", "spatial"]),
    (
        MediaKind::SlowMotion,
        &["スローモーション", "slo-mo", "slomo", "slow motion"],
    ),
    (
        MediaKind::TimeLapse,
        &["タイムラプス", "time-lapse", "timelapse"],
    ),
    (
        MediaKind::ScreenRecordings,
        &["画面収録", "画面録画", "screen recording"],
    ),
    (MediaKind::Cinematic, &["シネマティック", "cinematic"]),
    (MediaKind::Selfies, &["セルフィー", "自撮り", "selfie"]),
    (MediaKind::Bursts, &["バースト", "連写", "burst"]),
    (MediaKind::LongExposure, &["長時間露光", "long exposure"]),
    (MediaKind::Looping, &["ループ", "loop"]),
];
