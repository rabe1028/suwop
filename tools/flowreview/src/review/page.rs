use super::captions::{CachedCaption, cached, has_changed_pair};
use super::layout::{Layout, layout};
use super::{Review, Run, Status};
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
    differences: usize,
    inconclusive: usize,
    graph: Layout,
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
            differences += usize::from(state.difference.status != Status::Same);
            inconclusive += usize::from(state.difference.status == Status::Inconclusive);
        }
        for (i, edge) in review.transitions.iter().enumerate() {
            let key = &edge.key;
            if key.from.context == *id || key.to.context == *id {
                edges.push((i, state_ids[&key.from], state_ids[&key.to]));
            }
            if key.from.context == *id {
                differences += usize::from(edge.difference.status != Status::Same);
                inconclusive += usize::from(edge.difference.status == Status::Inconclusive);
                if key.to.context != *id {
                    bridges.push((i, context_ids[id], context_ids[&key.to.context]));
                }
            }
        }
        contexts.push(ContextGraph {
            id,
            title: &context.title,
            differences,
            inconclusive,
            graph: layout(&local, &entries, &edges),
        });
    }
    (
        layout(
            &(0..contexts.len()).collect::<Vec<_>>(),
            &launches,
            &bridges,
        ),
        contexts,
    )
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
    let tolerance_note = (run.tolerance != 0).then(|| {
        format!(
            "Screenshot comparison allows a difference of up to {} per pixel channel.",
            run.tolerance
        )
    });
    json!({ "app": run.provenance.app_sha, "runner": run.provenance.runner_sha, "profile": run.provenance.profile,
        "mask": run.mask, "tolerance_note": tolerance_note, "checks": run.checks, "shots": shots })
}

pub fn write_page(review: &Review, out: &Path, cache: Option<&Path>) -> Result<(), Box<dyn Error>> {
    let (map, contexts) = graphs(review);
    let mut copied = BTreeSet::new();
    let base = shots(review, &review.base, true, out, &mut copied)?;
    let head = shots(review, &review.head, false, out, &mut copied)?;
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
    let data = json!({ "map": map, "contexts": contexts, "states": review.states, "edges": review.transitions,
        "base": run_data(&review.base, &base), "head": run_data(&review.head, &head), "captions": captions });
    let safe_json = serde_json::to_string(&data)?
        .replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e");
    let html = include_str!("../../viewer/index.html")
        .replace(
            "{{FLOWREVIEW_STYLE}}",
            include_str!("../../viewer/style.css"),
        )
        .replace(
            "{{FLOWREVIEW_SCRIPT}}",
            include_str!("../../viewer/review.js"),
        )
        .replace("{{FLOWREVIEW_DATA}}", &safe_json);
    publish(out, &out.join("index.html"), html.as_bytes())?;
    Ok(())
}
