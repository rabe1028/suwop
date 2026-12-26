use super::captions::{CachedCaption, cached, has_changed_pair};
use super::layout::{Layout, layout};
use super::thumbnail;
use super::{Difference, Review, Run, Status};
use crate::base64;
use crate::caption::publish;
use crate::model::ContextId;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::path::Path;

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

fn shots(
    review: &Review,
    run: &Run,
    base: bool,
    out: &Path,
    copied: &mut BTreeSet<String>,
) -> std::io::Result<BTreeMap<usize, String>> {
    let items = review
        .states
        .iter()
        .map(|s| &s.difference)
        .chain(review.transitions.iter().map(|e| &e.difference));
    let mut urls = BTreeMap::new();
    for i in items.filter_map(|d| if base { d.base } else { d.head }) {
        if let Some(capture) = &run.checks[i].capture {
            let url = format!("shots/{}.png", capture.digest);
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
    Ok(json!({
        "id": profile.id, "language": profile.language, "region": profile.region,
        "text_size": profile.text_size, "appearance": profile.appearance,
        "map": map, "contexts": contexts, "states": review.states, "edges": review.transitions,
        "base": run_data(&review.base, &base), "head": run_data(&review.head, &head), "captions": captions
    }))
}

fn escape(value: &Value) -> Result<String, serde_json::Error> {
    Ok(serde_json::to_string(value)?
        .replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e"))
}

fn embedded_images(review: &Review) -> std::io::Result<BTreeMap<String, String>> {
    let mut images = BTreeMap::new();
    for (run, base) in [(&review.base, true), (&review.head, false)] {
        let items = review
            .states
            .iter()
            .map(|state| &state.difference)
            .chain(review.transitions.iter().map(|edge| &edge.difference));
        for index in items.filter_map(|difference| {
            if base {
                difference.base
            } else {
                difference.head
            }
        }) {
            if let Some(capture) = &run.checks[index].capture {
                let key = format!("shots/{}.png", capture.digest);
                if images.contains_key(&key) {
                    continue;
                }
                let jpeg = thumbnail::half_size_jpeg(&capture.png()?)?;
                images.insert(
                    key,
                    format!("data:image/jpeg;base64,{}", base64::encode(&jpeg)),
                );
            }
        }
    }
    Ok(images)
}

fn render(
    data: &Value,
    images: Option<&BTreeMap<String, String>>,
) -> Result<String, Box<dyn Error>> {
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

pub fn write_page(
    reviews: &[Review],
    out: &Path,
    cache: Option<&Path>,
    pages: Option<&Path>,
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
    if let Some(pages) = pages {
        for (review, profile) in reviews.iter().zip(&profiles) {
            let images = embedded_images(review)?;
            let data = json!({ "profiles": [profile] });
            let html = render(&data, Some(&images))?;
            publish(
                pages,
                &pages.join(format!("{}.html", review.head.profile.id)),
                html.as_bytes(),
            )?;
        }
    }
    Ok(())
}
