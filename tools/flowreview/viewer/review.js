"use strict";
const byId = (id) => document.getElementById(id);
const { profiles } = JSON.parse(byId("data").textContent);
const images = byId("images");
const imageMap = images ? JSON.parse(images.textContent) : {};
let data = profiles[0];
const names = {
  same: "Same",
  changed: "Changed",
  inconclusive: "Inconclusive",
  removed: "Removed",
  unreached_in_base: "Unreached in base",
  unreached_in_head: "Unreached in head",
  unreached_in_both: "Unreached in both",
};
const statusClass = (status) =>
  status.startsWith("unreached") ? "missing" : status;
const plural = (n, word) => n + " " + word + (n === 1 ? "" : "s");
const differenceCount = (profile) =>
  profile.contexts.reduce((n, c) => n + c.differences, 0);
const short = (text, n) =>
  [...text].length > n ? [...text].slice(0, n - 1).join("") + "…" : text;
const GALLERY_LIMIT = 12;
const view = { mode: "Side by side", outline: true, large: false };
let context = null;
let selected = null;
let queue = [];
let fromGallery = false;
let wholeGallery = false;

function el(tag, text, className) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  if (className) node.className = className;
  return node;
}
function svg(tag, attrs, text) {
  const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [key, value] of Object.entries(attrs))
    node.setAttribute(key, value);
  if (text !== undefined) node.textContent = text;
  return node;
}
function action(group, title, callback) {
  group.setAttribute("tabindex", "0");
  group.setAttribute("role", "button");
  group.setAttribute("aria-label", title);
  group.append(svg("title", {}, title));
  group.addEventListener("click", callback);
  group.addEventListener("keydown", (event) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      callback();
    }
  });
}
function contextStatus(item) {
  if (!item.planned && !item.differences) return "missing";
  if (item.differences > item.inconclusive) return "changed";
  return item.inconclusive ? "inconclusive" : "same";
}
function contextSummary(item) {
  if (contextStatus(item) === "missing") return "Not captured";
  return (
    plural(item.differences, "difference") +
    (item.inconclusive ? " · " + item.inconclusive + " inconclusive" : "")
  );
}
function entryOf(key) {
  const index = Number(key.slice(1));
  if (key.startsWith("s")) {
    const item = data.states[index];
    return { key, item, title: item.title, id: item.id, place: item.id };
  }
  const item = data.edges[index];
  return {
    key,
    item,
    title: item.key.name,
    id: item.key.from + " → " + item.key.to,
    place: item.key.from,
  };
}
function contextOf(place) {
  return data.contexts.find((c) => place.startsWith(c.id + "/"));
}
function rankOf(place) {
  const nodes = Object.values(contextOf(place).graph.nodes);
  return nodes.find((n) => data.states[n.id].id === place)?.rank ?? 0;
}
function looksDifferent({ item: { difference } }) {
  if (difference.paired) return pixelSummary(difference) !== "Pixels match";
  const { base, head } = shotsOf(difference);
  return difference.status !== "unreached_in_both" && Boolean(base || head);
}
function reviewQueue() {
  const entries = data.to_review.map(entryOf);
  return data.contexts
    .filter((c) => c.differences)
    .sort((a, b) => b.differences - b.inconclusive - (a.differences - a.inconclusive))
    .flatMap((c) =>
      entries
        .filter((e) => contextOf(e.place) === c)
        .sort((a, b) => rankOf(a.place) - rankOf(b.place)),
    )
    .filter((e) => !data.repeats[e.key])
    .sort((a, b) => looksDifferent(b) - looksDifferent(a))
    .flatMap((lead) => [
      lead,
      ...entries.filter((e) => data.repeats[e.key] === lead.key),
    ]);
}
function shotsOf(difference) {
  return {
    base: data.base.shots[difference.base],
    head: data.head.shots[difference.head],
    area: data.areas[difference.head],
  };
}
function share(area) {
  const percent = (100 * area.pixels) / (area.width * area.height);
  return (percent < 0.1 ? "<0.1" : percent.toFixed(1)) + "% of pixels";
}
function pixelSummary(difference) {
  const { base, head, area } = shotsOf(difference);
  if (area?.pixels) return share(area);
  return area || base === head ? "Pixels match" : "Images differ in size or format";
}
function differenceSummary(d) {
  return (
    [
      d.paired ? pixelSummary(d) : "",
      d.changes.length ? plural(d.changes.length, "tree change") : "",
    ]
      .filter(Boolean)
      .join(" · ") || names[d.status]
  );
}
function framed(url, label, area) {
  const frame = el("span", undefined, "shot");
  frame.append(image(url, label));
  for (const { left, top, right, bottom } of area?.regions ?? []) {
    const outline = el("span", undefined, "outline");
    outline.style.left = (100 * left) / area.width + "%";
    outline.style.top = (100 * top) / area.height + "%";
    outline.style.width = (100 * (right - left)) / area.width + "%";
    outline.style.height = (100 * (bottom - top)) / area.height + "%";
    frame.append(outline);
  }
  return frame;
}
function galleryCard(entry) {
  const d = entry.item.difference;
  const { base, head, area } = shotsOf(d);
  const card = el("button", undefined, "review-card");
  card.type = "button";
  card.dataset.key = entry.key;
  const pair = el("span", undefined, "thumbs");
  for (const [label, url] of [
    ["Base", base],
    ["Head", head],
  ]) {
    const side = el("span", undefined, "thumb");
    side.append(
      el("span", label, "side"),
      url ? framed(url, label, area) : el("span", "Not reached", "no-shot"),
    );
    pair.append(side);
  }
  card.append(
    el("strong", entry.title),
    el("span", names[d.status], "badge " + statusClass(d.status)),
    pair,
    el("span", differenceSummary(d), "node-sub"),
  );
  card.onclick = () => openFromGallery(entry.key);
  return card;
}
function openFromGallery(key) {
  fromGallery = true;
  visit(key);
}
function repeatedScreens(lead) {
  const entries = queue.filter((e) => data.repeats[e.key] === lead.key);
  const block = el("div", undefined, "repeats");
  const strip = el("div", undefined, "repeat-strip");
  block.append(el("p", "Same tree changes on " + plural(entries.length, "more screen"), "secondary"), strip);
  for (const { key, item, title, place } of entries) {
    const { base, head, area } = shotsOf(item.difference);
    const button = el("button", undefined, "repeat");
    button.type = "button";
    button.dataset.key = key;
    button.title = contextOf(place).title + " · " + title;
    button.append(
      framed(head || base, title, area),
      el("span", title),
      area?.pixels ? el("span", share(area).replace(" of pixels", ""), "node-sub") : "",
    );
    button.onclick = () => openFromGallery(key);
    strip.append(button);
  }
  return block;
}
function galleryCards(entries) {
  const block = el("div");
  let owner = null;
  let cards = null;
  for (const entry of entries) {
    const next = contextOf(entry.place);
    if (next !== owner) {
      owner = next;
      cards = el("div", undefined, "review-cards");
      block.append(el("h3", owner.title), cards);
    }
    const cell = el("div", undefined, "review-item");
    cell.append(galleryCard(entry));
    if (Object.values(data.repeats).includes(entry.key))
      cell.append(repeatedScreens(entry));
    cards.append(cell);
  }
  return block;
}
function gallery() {
  const panel = byId("gallery");
  panel.replaceChildren();
  panel.hidden = context !== null;
  if (context) return;
  const leads = queue.filter((entry) => !data.repeats[entry.key]);
  const visible = leads.filter(looksDifferent);
  const hidden = leads.filter((entry) => !looksDifferent(entry));
  const screens = (entries) =>
    queue.filter((e) => entries.some((lead) => lead.key === (data.repeats[e.key] ?? e.key))).length;
  const count = screens(visible);
  const grouped = count === visible.length ? "" : " · " + plural(visible.length, "distinct change");
  panel.append(
    el(
      "h2",
      visible.length
        ? plural(count, "screen") + (count === 1 ? " looks" : " look") + " different" + grouped
        : "No screen looks different in this profile",
    ),
    galleryCards(wholeGallery ? visible : visible.slice(0, GALLERY_LIMIT)),
  );
  if (!wholeGallery && visible.length > GALLERY_LIMIT) {
    const more = el("button", "Show all " + visible.length + (grouped ? " distinct changes" : " screens"), "more");
    more.type = "button";
    more.onclick = () => {
      wholeGallery = true;
      gallery();
      panel.querySelectorAll(".review-card")[GALLERY_LIMIT].focus();
    };
    panel.append(more);
  }
  if (!hidden.length) return;
  const group = el("details");
  group.append(
    el("summary", "No visible change: accessibility tree, unsettled or not reached · " + screens(hidden)),
    galleryCards(hidden),
  );
  panel.append(group);
}
function filmstrip(item) {
  const strip = el("span", undefined, "strip");
  const states = Object.values(item.graph.nodes)
    .sort((a, b) => a.rank - b.rank)
    .map((n) => data.states[n.id])
    .filter((s) => s.id.startsWith(item.id + "/"));
  for (const state of states) {
    const { base, head } = shotsOf(state.difference);
    if (!(head || base)) continue;
    const img = image(head || base, state.title);
    img.title = state.title;
    img.className = statusClass(state.difference.status);
    strip.append(img);
  }
  return strip;
}
function overview() {
  const panel = byId("overview");
  panel.replaceChildren();
  panel.hidden = context !== null;
  byId("connections").hidden = context !== null || !data.map.links.length;
  byId("scroll").hidden = context === null && !data.map.links.length;
  if (context) return;
  panel.append(el("h2", "All contexts"));
  for (const [status, title] of [
    ["changed", "Changed"],
    ["inconclusive", "Inconclusive"],
    ["same", "Same"],
    ["missing", "Not captured in this profile"],
  ]) {
    const items = data.contexts
      .filter((c) => contextStatus(c) === status)
      .sort((a, b) => b.differences - a.differences);
    if (!items.length) continue;
    const group = el("details");
    group.open = status !== "missing";
    group.append(el("summary", title + " · " + items.length));
    const cards = el("div", undefined, "cards" + (status === "missing" ? " plain" : ""));
    for (const item of items) {
      const card = el("button", undefined, "card " + status);
      card.type = "button";
      card.append(
        el("strong", item.title),
        el("span", contextSummary(item), "node-sub"),
      );
      if (status !== "missing") card.append(filmstrip(item));
      card.onclick = () => openContext(item);
      cards.append(card);
    }
    group.append(cards);
    panel.append(group);
  }
}
function lines(text, width, limit) {
  const rows = [""];
  for (const word of text.split(" ")) {
    const last = rows.length - 1;
    const joined = rows[last] ? rows[last] + " " + word : word;
    if ([...joined].length <= width || !rows[last]) rows[last] = joined;
    else rows.push(word);
  }
  if (rows.length > limit)
    rows.splice(limit - 1, rows.length, rows.slice(limit - 1).join(" "));
  return rows.map((row) => short(row, width));
}
function label(rows, x, y, className) {
  const text = svg("text", { x, y, "text-anchor": "middle", class: className });
  rows.forEach((row, i) =>
    text.append(svg("tspan", { x, dy: i ? 14 : 0 }, row)),
  );
  return text;
}
function nodePicture(difference) {
  const { base, head, area } = shotsOf(difference);
  const group = svg("g", { class: "node-picture" });
  const url = head || base;
  if (!url) {
    group.append(label(["No screenshot"], 0, -26, "node-sub"));
    return group;
  }
  group.append(
    svg("image", { x: -69, y: -146, width: 138, height: 232, href: imageMap[url] || url }),
  );
  if (!area) return group;
  const scale = Math.min(138 / area.width, 232 / area.height);
  for (const { left, top, right, bottom } of area.regions)
    group.append(
      svg("rect", {
        class: "node-outline",
        x: (left - area.width / 2) * scale,
        y: (top - area.height / 2) * scale - 30,
        width: (right - left) * scale,
        height: (bottom - top) * scale,
      }),
    );
  return group;
}
function graph() {
  gallery();
  overview();
  const map = context === null;
  const layout = map ? data.map : context.graph;
  const g = byId("graph");
  g.replaceChildren();
  g.setAttribute("viewBox", [0, 0, layout.width, layout.height].join(" "));
  g.style.maxWidth = layout.width + "px";
  g.style.minWidth = Math.min(layout.width, 0.6 * layout.width + 80) + "px";
  const defs = svg("defs", {});
  const marker = svg("marker", {
    id: "arrow",
    viewBox: "0 0 10 10",
    refX: 9,
    refY: 5,
    markerWidth: 6,
    markerHeight: 6,
    orient: "auto",
  });
  marker.append(svg("path", { d: "M0 0 L10 5 L0 10 z", fill: "#58756e" }));
  defs.append(marker);
  g.append(defs);
  for (const link of layout.links) {
    const edge = data.edges[link.id];
    const key = edge.key;
    const active = selected === "e" + link.id ? " active" : "";
    const group = svg("g", {
      class: "edge " + statusClass(edge.difference.status) + active,
    });
    const rows = link.arc ? [short(key.name, 40)] : lines(key.name, 16, 4);
    group.append(
      svg("path", { class: "edge-hit", d: link.path }),
      svg("path", {
        class: "edge-path",
        d: link.path,
        "marker-end": "url(#arrow)",
      }),
      label(rows, link.label_x, link.arc ? link.label_y + 4 : link.label_y + 4 - rows.length * 14),
    );
    action(
      group,
      key.from + " → " + key.to + " · " + key.name + " · " + names[edge.difference.status],
      () => {
        fromGallery = false;
        if (map) openContext(contextOf(key.from));
        inspect("e" + link.id);
      },
    );
    g.append(group);
  }
  for (const node of Object.values(layout.nodes)) {
    const item = map ? data.contexts[node.id] : data.states[node.id];
    const external = !map && !item.id.startsWith(context.id + "/");
    const status = map
      ? contextStatus(item)
      : item.difference.status;
    const sub = map
      ? contextSummary(item)
      : (external ? contextOf(item.id).title + " · " : "") + names[status];
    const group = svg("g", {
      class:
        "node " +
        statusClass(status) +
        (external ? " external" : "") +
        (selected === "s" + node.id ? " active" : ""),
      transform: "translate(" + node.x + "," + node.y + ")",
    });
    const first = map
      ? Object.values(item.graph.nodes)
          .filter((n) => data.states[n.id].id.startsWith(item.id + "/"))
          .sort((a, b) => a.rank - b.rank)[0]
      : node;
    const rows = lines(item.title, 19, 3);
    group.append(
      svg("rect", { class: "node-box", x: -75, y: -150, width: 150, height: 300, rx: 9 }),
      first ? nodePicture(data.states[first.id].difference) : "",
      label(rows, 0, 122 - rows.length * 7),
      label([short(sub, 24)], 0, 144, "node-sub"),
    );
    action(group, item.title + " · " + sub, () => {
      if (map) return openContext(item);
      fromGallery = false;
      inspect("s" + node.id);
    });
    g.append(group);
    for (const text of group.querySelectorAll("tspan")) {
      const letters = [...text.textContent];
      while (letters.length && text.getComputedTextLength() > 142) {
        letters.pop();
        text.textContent = letters.join("") + "…";
      }
    }
  }
}
function option(value, label) {
  const node = el("option", label);
  node.value = value;
  return node;
}
function openContext(next) {
  const moved = next !== context;
  context = next;
  selected = null;
  byId("detail").hidden = true;
  byId("detail").replaceChildren();
  byId("home").closest("nav").hidden = !next;
  byId("picker").hidden = !next;
  byId("crumb").textContent = next ? "/  " + next.id : "";
  byId("title").textContent = next ? next.title : "Overview";
  const count = next
    ? next.differences
    : differenceCount(data);
  byId("stats").textContent =
    (next
      ? plural(
          data.states.filter((s) => s.id.startsWith(next.id + "/")).length,
          "state",
        )
      : plural(data.contexts.length, "context")) +
    " · " +
    plural(count, "difference");
  if (next) {
    const select = byId("items");
    select.replaceChildren(option("", "Select a state or transition"));
    for (const n of Object.values(next.graph.nodes))
      select.append(
        option(
          "s" + n.id,
          data.states[n.id].id + " · " + data.states[n.id].title,
        ),
      );
    for (const e of next.graph.links) {
      const key = data.edges[e.id].key;
      select.append(
        option("e" + e.id, key.name + " · " + key.from + " → " + key.to),
      );
    }
  }
  graph();
  byId("scroll").scrollTo(0, 0);
  if (moved) byId("title").scrollIntoView({ block: "nearest" });
}
function classification(c) {
  if (!c) return "No snapshot";
  if (c.kind === "known") return c.state;
  if (c.kind === "ambiguous") return "Ambiguous · " + c.states.join(", ");
  return (
    "Unknown · " +
    (c.fingerprint.map((pair) => pair.join("/")).join(", ") ||
      "empty fingerprint")
  );
}
function checkRow(c) {
  const row = el("div", undefined, "check");
  row.append(
    el(
      "strong",
      (c.passed ? "Pass" : "Failed") + " · " + c.path + " / " + c.step,
      c.passed ? "pass" : "fail",
    ),
    el("p", "Expected " + c.expected),
    el("p", "Outcome · " + c.outcome),
    el("p", "Classification · " + classification(c.classification)),
  );
  for (const m of c.failed_expectations)
    row.append(el("p", "Unmet expectation · " + JSON.stringify(m), "fail"));
  for (const { matcher, tree } of c.forbidden_elements)
    row.append(el("p", "Forbidden element · " + JSON.stringify(matcher) + " in " + tree, "fail"));
  for (const { action, matcher, tree, problem } of c.wait_failures)
    row.append(el("p", "Wait action " + action + " · " + problem + " " + JSON.stringify(matcher) + " in " + tree, "fail"));
  if (c.screenshot_settled === false)
    row.append(el("p", "screenshot did not settle", "secondary"));
  return row;
}
function checks(parent, keep) {
  const columns = el("div", undefined, "run-columns");
  for (const side of ["base", "head"]) {
    const col = el("div");
    col.append(el("h4", side === "base" ? "Base" : "Head"));
    const records = data[side].checks.filter(keep);
    for (const record of records) col.append(checkRow(record));
    if (!records.length)
      col.append(el("p", "No recorded arrival", "secondary"));
    columns.append(col);
  }
  parent.append(columns);
}
function section(panel, title) {
  const block = el("section");
  block.append(el("h3", title));
  panel.append(block);
  return block;
}
function image(url, label) {
  const img = el("img");
  img.src = imageMap[url] || url;
  img.alt = label + " screenshot";
  img.decoding = "async";
  return img;
}
function layered({ base, head, area }, mode) {
  const stack = el("div", undefined, "stack" + (mode === "Blink" ? " blink" : ""));
  const layers = [
    ["Base", base],
    ["Head", head],
  ].map(([label, url]) => {
    const layer = el("div", undefined, "layer");
    layer.append(framed(url, label, area), el("span", label, "tag"));
    return layer;
  });
  stack.append(...layers);
  if (mode === "Blink") return stack;
  const slider = el("input");
  slider.type = "range";
  slider.value = "50";
  slider.setAttribute("aria-label", "Divider between base on the left and head on the right");
  const divider = el("span", undefined, "divider");
  slider.oninput = () => {
    layers[1].style.clipPath = "inset(0 0 0 " + slider.value + "%)";
    divider.style.left = slider.value + "%";
  };
  slider.oninput();
  stack.append(slider, divider);
  return stack;
}
function sideBySide({ base, head, area }) {
  const pair = el("div", undefined, "pair");
  for (const [label, url] of [
    ["Base", base],
    ["Head", head],
  ]) {
    const fig = el("figure");
    fig.append(
      el("figcaption", label),
      url ? framed(url, label, area) : el("p", "No screenshot", "no-shot"),
    );
    pair.append(fig);
  }
  return pair;
}
function pictures(block, shots) {
  const controls = el("div", undefined, "controls");
  const stage = el("div", undefined, "stage");
  const both = shots.base && shots.head;
  const toggle = (text, pressed, disabled, onclick) => {
    const button = el("button", text);
    button.type = "button";
    button.setAttribute("aria-pressed", String(pressed));
    button.disabled = disabled;
    button.onclick = () => {
      onclick();
      [...controls.children].find((b) => b.textContent === text).focus();
    };
    controls.append(button);
  };
  function show() {
    const mode = both ? view.mode : "Side by side";
    controls.replaceChildren();
    for (const choice of ["Side by side", "Swipe", "Blink"])
      toggle(choice, choice === mode, choice !== "Side by side" && !both, () => {
        view.mode = choice;
        show();
      });
    controls.append(el("span", undefined, "gap"));
    toggle("Outline changes", view.outline, !shots.area?.regions.length, () => {
      view.outline = !view.outline;
      show();
    });
    toggle("Enlarge", view.large, false, () => {
      view.large = !view.large;
      show();
    });
    stage.className =
      "stage" + (view.outline ? "" : " no-outline") + (view.large ? " large" : "");
    byId("detail").classList.toggle("large", view.large);
    stage.replaceChildren(
      mode === "Side by side" ? sideBySide(shots) : layered(shots, mode),
    );
  }
  block.append(controls, stage);
  show();
}
function rounded(field, value) {
  return field === "frame" && value != null
    ? value.replace(/\d+\.\d{3,}/g, (n) => String(Number(Number(n).toFixed(2))))
    : value;
}
function changeRow(element, field, before, after) {
  const row = el("div", undefined, "change");
  row.append(el("strong", [element, field].filter(Boolean).join(" · ")));
  if (before != null) row.append(el("del", before));
  if (before != null && after != null) row.append(" → ");
  if (after != null) row.append(el("ins", after));
  return row;
}
function visit(key) {
  const owner = contextOf(entryOf(key).place);
  if (owner !== context) openContext(owner);
  inspect(key);
}
function step(offset) {
  const next = queue[queue.findIndex((e) => e.key === selected) + offset];
  if (selected && next && queue.some((e) => e.key === selected)) visit(next.key);
}
function closeDetail() {
  if (!fromGallery) {
    openContext(context);
    byId("items").focus();
    return;
  }
  const key = selected;
  const find = () => byId("gallery").querySelector('[data-key="' + key + '"]');
  openContext(null);
  if (!find() && queue.some((e) => e.key === key)) {
    wholeGallery = true;
    gallery();
  }
  const card = find() ?? byId("gallery").querySelector(".review-card");
  const group = card?.closest("details");
  if (group) group.open = true;
  (card ?? byId("title")).focus({ preventScroll: true });
  card?.scrollIntoView({ block: "center" });
}
function detailHeader(key, d) {
  const header = el("div", undefined, "detail-head");
  const position = queue.findIndex((e) => e.key === key);
  const buttons = el("div", undefined, "steps");
  if (position >= 0) {
    buttons.append(el("span", position + 1 + " of " + queue.length, "secondary"));
    for (const [text, offset] of [
      ["← Previous", -1],
      ["Next →", 1],
    ]) {
      const button = el("button", text);
      button.type = "button";
      button.disabled = !queue[position + offset];
      button.onclick = () => step(offset);
      buttons.append(button);
    }
  }
  const close = el("button", fromGallery ? "Back to all screens" : "Close");
  close.type = "button";
  close.onclick = closeDetail;
  buttons.append(close);
  header.append(el("span", names[d.status], "badge " + statusClass(d.status)), buttons);
  return header;
}
function inspect(key, focus = true) {
  if (!key) {
    openContext(context);
    return;
  }
  selected = key;
  const { item, title, id } = entryOf(key);
  const index = Number(key.slice(1));
  const state = key.startsWith("s");
  const d = item.difference;
  const page = byId("detail");
  page.replaceChildren();
  page.hidden = false;
  byId("items").value = key;
  const body = el("div", undefined, "detail-body");
  const panel = el("div", undefined, "notes");
  page.append(detailHeader(key, d), el("h2", title), el("p", id, "secondary"), body);
  const shots = shotsOf(d);
  const representative = data.base.checks[d.base];
  const screenshots = section(body, "Screenshots");
  body.append(panel);
  screenshots.append(el(
    "p",
    plural(d.compared, "position") + " compared · " + d.changed + " changed" +
      (d.one_sided ? " · " + d.one_sided + " reached on one side" : "") +
      (shots.area?.pixels ? " · " + share(shots.area) + " differ" : "") +
      (representative ? " · Showing " + representative.path + " / " + representative.step : ""),
    "secondary",
  ));
  pictures(screenshots, shots);
  if (data.head.mask.length)
    screenshots.append(el(
      "p",
      "Gray rectangles are masked by the profile and excluded from the comparison.",
      "secondary",
    ));
  if (data.head.tolerance_note)
    screenshots.append(el("p", data.head.tolerance_note, "secondary"));
  const capIndex = state
    ? index
    : data.states.findIndex(
        (s) =>
          s.id === item.key.to &&
          s.difference.base === d.base &&
          s.difference.head === d.head,
      );
  const hit = data.captions[capIndex];
  if (hit) {
    const box = section(panel, "Caption");
    box.append(el("p", hit.caption.summary));
    for (const c of hit.caption.changes)
      box.append(changeRow(c.element, c.kind, c.before, c.after));
    box.append(
      el(
        "p",
        [
          hit.caption.impact,
          hit.agent,
          new Date(hit.created_seconds * 1000).toLocaleString(),
        ].join(" · "),
        "secondary",
      ),
    );
  }
  const tree = section(panel, "Accessibility tree");
  if (!d.paired && d.changes.length)
    tree.append(
      el("p", "One side did not reach the displayed position. These changes come from another arrival.", "secondary"),
    );
  for (const c of d.changes)
    tree.append(
      changeRow(c.element, c.field, rounded(c.field, c.before), rounded(c.field, c.after)),
    );
  if (!d.changes.length)
    tree.append(
      el(
        "p",
        d.paired
          ? "The compared tree fields match in the displayed pair."
          : "No tree comparison available for the displayed position.",
        "secondary",
      ),
    );
  const arrivals = (c) =>
    state
      ? c.expected === item.id
      : c.edge?.from === item.key.from &&
        c.edge?.to === item.key.to &&
        c.edge?.name === item.key.name;
  const block = el("details");
  block.open = ["base", "head"].some((side) =>
    data[side].checks.some((c) => arrivals(c) && !c.passed),
  );
  block.append(el("summary", "Arrival checks"));
  checks(block, arrivals);
  page.append(block);
  graph();
  if (focus) {
    page.focus({ preventScroll: true });
    page.scrollIntoView({ block: "start" });
  }
}
function switchProfile(next) {
  const contextId = context?.id;
  wholeGallery = false;
  const state = selected?.startsWith("s");
  const index = Number(selected?.slice(1));
  const item = selected && (state ? data.states[index] : data.edges[index]);
  data = next;
  queue = reviewQueue();
  for (const button of byId("profiles").children)
    button.setAttribute("aria-pressed", String(button.title === data.id));
  byId("revision").textContent =
    data.id + "  ·  " + short(data.base.app, 12) + " → " + short(data.head.app, 12);
  const all = byId("all-checks");
  all.replaceChildren();
  if (byId("runs").open) checks(all, () => true);
  openContext(data.contexts.find((c) => c.id === contextId) ?? null);
  if (context && item) {
    if (state) {
      const node = Object.values(context.graph.nodes).find(
        (n) => data.states[n.id].id === item.id,
      );
      if (node) inspect("s" + node.id, false);
    } else {
      const link = context.graph.links.find((l) => {
        const key = data.edges[l.id].key;
        return key.from === item.key.from && key.name === item.key.name && key.to === item.key.to;
      });
      if (link) inspect("e" + link.id, false);
    }
  }
}
byId("home").onclick = () => openContext(null);
document.addEventListener("keydown", (event) => {
  if (byId("detail").hidden || event.altKey || event.ctrlKey || event.metaKey) return;
  if (event.key === "Escape") return closeDetail();
  if (event.target.closest("input, select, #scroll")) return;
  if (event.key === "ArrowLeft") step(-1);
  else if (event.key === "ArrowRight") step(1);
});
byId("scroll").addEventListener("pointerdown", (event) => {
  const pane = event.currentTarget;
  if (event.pointerType !== "mouse" || event.button !== 0) return;
  if (event.target.closest(".node, .edge")) return;
  const { scrollLeft, scrollTop } = pane;
  const move = (next) =>
    pane.scrollTo(
      scrollLeft + event.clientX - next.clientX,
      scrollTop + event.clientY - next.clientY,
    );
  pane.setPointerCapture(event.pointerId);
  pane.addEventListener("pointermove", move);
  pane.addEventListener(
    "lostpointercapture",
    () => pane.removeEventListener("pointermove", move),
    { once: true },
  );
});
byId("items").onchange = (event) => {
  fromGallery = false;
  inspect(event.target.value);
};
if (profiles.length > 1) {
  const switcher = byId("profiles");
  switcher.hidden = false;
  for (const profile of profiles) {
    const button = el("button", profile.language + " · " + profile.text_size);
    button.type = "button";
    button.title = profile.id;
    button.append(el("span", plural(differenceCount(profile), "difference")));
    button.onclick = () => {
      if (profile !== data) switchProfile(profile);
    };
    switcher.append(button);
  }
}
byId("runs").addEventListener("toggle", () => {
  const all = byId("all-checks");
  if (byId("runs").open && !all.firstChild) checks(all, () => true);
});
switchProfile(data);
