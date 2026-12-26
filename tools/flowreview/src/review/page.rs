use super::captions::{CachedCaption, cached, has_changed_pair};
use super::layout::{Layout, layout};
use super::regions::{ChangedArea, changed_area};
use super::repeats::{Pixels, Screen, repeats};
use super::run::Capture;
use super::thumbnail::{self, Compression};
use super::{Difference, Review, Run, Status};
use crate::base64;
use crate::caption::publish;
use crate::model::ContextId;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::io;
use std::path::Path;
use std::thread;

type Images = BTreeMap<String, String>;

#[derive(Debug, Serialize)]
struct ContextGraph<'a> {
    id: &'a ContextId,
    title: &'a str,
    planned: bool,
    differences: usize,
    inconclusive: usize,
    graph: Layout,
}

fn unplanned(difference: &Difference) -> bool {
    difference.status == Status::UnreachedInBoth && difference.base.is_none()
}

fn differs(difference: &Difference) -> bool {
    difference.status != Status::Same && !unplanned(difference)
}

fn differences(review: &Review) -> impl Iterator<Item = &Difference> {
    review
        .states
        .iter()
        .map(|state| &state.difference)
        .chain(review.transitions.iter().map(|edge| &edge.difference))
}

fn changed_areas(review: &Review) -> BTreeMap<usize, ChangedArea> {
    let mut areas = BTreeMap::new();
    for difference in differences(review).filter(|d| d.paired && differs(d)) {
        let Some(i) = difference.head.filter(|i| !areas.contains_key(i)) else {
            continue;
        };
        if let (Some(base), Some(head)) = (
            &review.base.checks[i].capture,
            &review.head.checks[i].capture,
        ) && let Some(area) = changed_area(base, head, review.head.profile.tolerance)
        {
            areas.insert(i, area);
        }
    }
    areas
}

fn pixels(
    review: &Review,
    areas: &BTreeMap<usize, ChangedArea>,
    difference: &Difference,
) -> Pixels {
    let digest = |run: &Run, index: Option<usize>| {
        let capture = run.checks[index?].capture.as_ref()?;
        Some(capture.digest.clone())
    };
    match difference.head.and_then(|i| areas.get(&i)) {
        Some(area) if area.pixels != 0 => Pixels::Outlined {
            regions: area.regions.len(),
        },
        Some(_) => Pixels::Match,
        None if digest(&review.base, difference.base) == digest(&review.head, difference.head) => {
            Pixels::Match
        }
        None => Pixels::Incomparable,
    }
}

fn to_review<'a>(review: &'a Review, areas: &BTreeMap<usize, ChangedArea>) -> Vec<Screen<'a>> {
    let mut shown = BTreeSet::new();
    let mut screens = Vec::new();
    let screen = |key, difference: &'a Difference| Screen {
        key,
        difference,
        pixels: pixels(review, areas, difference),
    };
    for (i, state) in review.states.iter().enumerate() {
        if differs(&state.difference) {
            shown.insert(state.difference.head);
            screens.push(screen(format!("s{i}"), &state.difference));
        }
    }
    for (i, edge) in review.transitions.iter().enumerate() {
        let position = edge.difference.head;
        if differs(&edge.difference) && (position.is_none() || shown.insert(position)) {
            screens.push(screen(format!("e{i}"), &edge.difference));
        }
    }
    screens
}

fn graphs(review: &Review) -> (Layout, Vec<ContextGraph<'_>>) {
    let state_ids: BTreeMap<_, _> = review
        .states
        .iter()
        .enumerate()
        .map(|(i, s)| (&s.id, i))
        .collect();
    let context_ids: BTreeMap<_, _> = review
        .contexts
        .keys()
        .enumerate()
        .map(|(i, id)| (id, i))
        .collect();
    let mut bridges = Vec::new();
    let mut launches = Vec::new();
    let mut contexts = Vec::new();
    for (id, context) in &review.contexts {
        let mut local = Vec::new();
        let mut entries = Vec::new();
        let mut edges = Vec::new();
        let mut planned = false;
        let mut differences = 0;
        let mut inconclusive = 0;
        if context.launch {
            launches.push(context_ids[id]);
        }
        for (i, state) in review
            .states
            .iter()
            .enumerate()
            .filter(|(_, s)| s.id.context == *id)
        {
            local.push(i);
            if state.entry {
                entries.push(i);
            }
            planned |= !unplanned(&state.difference);
            differences += usize::from(differs(&state.difference));
            inconclusive += usize::from(state.difference.status == Status::Inconclusive);
        }
        for (i, edge) in review.transitions.iter().enumerate() {
            let key = &edge.key;
            if key.from.context == *id || key.to.context == *id {
                edges.push((i, state_ids[&key.from], state_ids[&key.to]));
            }
            if key.from.context == *id {
                differences += usize::from(differs(&edge.difference));
                inconclusive += usize::from(edge.difference.status == Status::Inconclusive);
                if key.to.context != *id {
                    bridges.push((i, context_ids[id], context_ids[&key.to.context]));
                }
            }
        }
        contexts.push(ContextGraph {
            id,
            title: &context.title,
            planned,
            differences,
            inconclusive,
            graph: layout(&local, &entries, &edges),
        });
    }
    (layout(&[], &launches, &bridges), contexts)
}

fn url(capture: &Capture) -> String {
    format!("shots/{}.png", capture.digest)
}

fn shots(
    review: &Review,
    run: &Run,
    base: bool,
    out: &Path,
    copied: &mut BTreeSet<String>,
) -> std::io::Result<BTreeMap<usize, String>> {
    let mut urls = BTreeMap::new();
    for i in differences(review).filter_map(|d| if base { d.base } else { d.head }) {
        if let Some(capture) = &run.checks[i].capture {
            let url = url(capture);
            if copied.insert(capture.digest.clone()) {
                publish(&out.join("shots"), &out.join(&url), &capture.png()?)?;
            }
            urls.insert(i, url);
        }
    }
    Ok(urls)
}

fn run_data(run: &Run, shots: &BTreeMap<usize, String>) -> Value {
    let tolerance_note = (run.profile.tolerance != 0).then(|| {
        format!(
            "Screenshot comparison allows a difference of up to {} per pixel channel.",
            run.profile.tolerance
        )
    });
    json!({ "app": run.provenance.app_sha, "runner": run.provenance.runner_sha, "profile": run.provenance.profile,
        "mask": run.profile.mask, "tolerance_note": tolerance_note, "checks": run.checks, "shots": shots })
}

fn profile_data(
    review: &Review,
    out: &Path,
    cache: Option<&Path>,
    copied: &mut BTreeSet<String>,
) -> Result<Value, Box<dyn Error>> {
    let (map, contexts) = graphs(review);
    let base = shots(review, &review.base, true, out, copied)?;
    let head = shots(review, &review.head, false, out, copied)?;
    let mut captions = BTreeMap::<usize, CachedCaption>::new();
    if let Some(cache) = cache {
        for (i, state) in review
            .states
            .iter()
            .enumerate()
            .filter(|(_, s)| has_changed_pair(s))
        {
            if let Some(hit) = cached(review, state, cache)? {
                captions.insert(i, hit);
            }
        }
    }
    let profile = &review.head.profile;
    let areas = changed_areas(review);
    let screens = to_review(review, &areas);
    let repeats = repeats(&screens);
    let keys: Vec<_> = screens.into_iter().map(|screen| screen.key).collect();
    Ok(json!({
        "id": profile.id, "language": profile.language, "region": profile.region,
        "text_size": profile.text_size, "appearance": profile.appearance,
        "map": map, "contexts": contexts, "to_review": keys, "repeats": repeats, "areas": areas, "states": review.states, "edges": review.transitions,
        "base": run_data(&review.base, &base), "head": run_data(&review.head, &head), "captions": captions
    }))
}

fn escape(value: &Value) -> Result<String, serde_json::Error> {
    Ok(serde_json::to_string(value)?
        .replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e"))
}

// Not the 16 MiB that GitHub allows: escaping the page for the API adds to its size.
pub const PAGE_LIMIT: usize = 15 * 1024 * 1024;

const fn compression(percent: usize, quality: u8) -> Compression {
    Compression { percent, quality }
}

const COMPRESSIONS: [(Compression, Compression); 6] = [
    (compression(100, 82), compression(75, 80)),
    (compression(100, 80), compression(50, 80)),
    (compression(75, 80), compression(50, 70)),
    (compression(50, 80), compression(50, 70)),
    (compression(50, 70), compression(34, 70)),
    (compression(34, 60), compression(25, 60)),
];

struct Shot<'a> {
    capture: &'a Capture,
    differs: bool,
}

fn embedded_shots(review: &Review) -> Vec<Shot<'_>> {
    let mut captures = BTreeMap::new();
    let mut differing = BTreeSet::new();
    let mut pairs = Vec::new();
    for difference in differences(review) {
        let pair: Vec<_> = [
            (&review.base, difference.base),
            (&review.head, difference.head),
        ]
        .into_iter()
        .filter_map(|(run, index)| run.checks[index?].capture.as_ref())
        .collect();
        for capture in &pair {
            captures.insert(capture.digest.as_str(), *capture);
            if differs(difference) {
                differing.insert(capture.digest.as_str());
            }
        }
        pairs.push(pair);
    }
    // Not one pass: a pair must share one scale, and a screenshot can belong to several pairs.
    loop {
        let known = differing.len();
        for pair in &pairs {
            if pair.iter().any(|c| differing.contains(c.digest.as_str())) {
                differing.extend(pair.iter().map(|c| c.digest.as_str()));
            }
        }
        if differing.len() == known {
            break;
        }
    }
    captures
        .into_iter()
        .map(|(digest, capture)| Shot {
            capture,
            differs: differing.contains(digest),
        })
        .collect()
}

fn data_uri(shot: &Shot<'_>, (differing, same): (Compression, Compression)) -> io::Result<String> {
    let compression = if shot.differs { differing } else { same };
    let jpeg = thumbnail::jpeg(&shot.capture.png()?, compression)?;
    Ok(format!("data:image/jpeg;base64,{}", base64::encode(&jpeg)))
}

fn data_uris(shots: &[Shot<'_>], compressions: (Compression, Compression)) -> io::Result<Images> {
    let workers = thread::available_parallelism().map_or(1, usize::from);
    let encode = |shots: &[Shot<'_>]| {
        shots
            .iter()
            .map(|shot| Ok((url(shot.capture), data_uri(shot, compressions)?)))
            .collect::<io::Result<Vec<_>>>()
    };
    let parts = thread::scope(|scope| {
        let handles: Vec<_> = shots
            .chunks(shots.len().div_ceil(workers).max(1))
            .map(|chunk| scope.spawn(move || encode(chunk)))
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|_| Err(io::Error::other("screenshot encoder panicked")))
            })
            .collect::<io::Result<Vec<_>>>()
    })?;
    Ok(parts.into_iter().flatten().collect())
}

fn embedded_size(images: &Images) -> usize {
    let punctuation = r#""":"","#.len();
    images
        .iter()
        .map(|(url, data)| url.len() + data.len() + punctuation)
        .sum()
}

fn embedded_images(review: &Review, limit: usize) -> io::Result<Images> {
    let shots = embedded_shots(review);
    let mut images = Images::new();
    for compressions in COMPRESSIONS {
        images = data_uris(&shots, compressions)?;
        if embedded_size(&images) <= limit {
            break;
        }
    }
    Ok(images)
}

fn render(data: &Value, images: Option<&Images>) -> Result<String, Box<dyn Error>> {
    let (images_block, viewer_block) = match images {
        None => (
            String::new(),
            format!(
                "<script>{}</script>",
                include_str!("../../viewer/review.js")
            ),
        ),
        Some(images) => (
            format!(
                "<script type=\"application/json\" id=\"images\">{}</script>",
                escape(&serde_json::to_value(images)?)?
            ),
            format!(
                "<script type=\"text/plain\" id=\"viewer\">{}</script>\n<img hidden alt=\"\" src=\"data:,\" onerror=\"var s=document.createElement('script');s.textContent=document.getElementById('viewer').textContent;document.body.appendChild(s)\">",
                include_str!("../../viewer/review.js")
            ),
        ),
    };
    Ok(include_str!("../../viewer/index.html")
        .replace(
            "{{FLOWREVIEW_STYLE}}",
            include_str!("../../viewer/style.css"),
        )
        .replace("{{FLOWREVIEW_IMAGES}}", &images_block)
        .replace("{{FLOWREVIEW_VIEWER}}", &viewer_block)
        .replace("{{FLOWREVIEW_DATA}}", &escape(data)?))
}

#[derive(Clone, Copy, Debug)]
pub struct Pages<'a> {
    pub dir: &'a Path,
    pub limit: usize,
}

pub fn write_page(
    reviews: &[Review],
    out: &Path,
    cache: Option<&Path>,
    pages: Option<Pages<'_>>,
) -> Result<(), Box<dyn Error>> {
    let mut copied = BTreeSet::new();
    let profiles = reviews
        .iter()
        .map(|review| profile_data(review, out, cache, &mut copied))
        .collect::<Result<Vec<_>, _>>()?;
    let data = json!({ "profiles": profiles });
    publish(
        out,
        &out.join("index.html"),
        render(&data, None)?.as_bytes(),
    )?;
    if let Some(Pages { dir, limit }) = pages {
        for (review, profile) in reviews.iter().zip(&profiles) {
            let data = json!({ "profiles": [profile] });
            let without_images = render(&data, Some(&Images::new()))?.len();
            let images = embedded_images(review, limit.saturating_sub(without_images))?;
            let html = render(&data, Some(&images))?;
            publish(
                dir,
                &dir.join(format!("{}.html", review.head.profile.id)),
                html.as_bytes(),
            )?;
        }
    }
    Ok(())
}
