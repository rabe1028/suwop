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
let context = null;
let selected = null;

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
function overview() {
  const panel = byId("overview");
  panel.replaceChildren();
  panel.hidden = context !== null;
  byId("connections").hidden = context !== null || !data.map.links.length;
  byId("scroll").hidden = context === null && !data.map.links.length;
  if (context) return;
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
    const cards = el("div", undefined, "cards");
    for (const item of items) {
      const card = el("button", undefined, "card " + status);
      card.type = "button";
      card.append(
        el("strong", item.title),
        el("span", contextSummary(item), "node-sub"),
      );
      card.onclick = () => openContext(item);
      cards.append(card);
    }
    group.append(cards);
    panel.append(group);
  }
}
function graph() {
  overview();
  const map = context === null;
  const layout = map ? data.map : context.graph;
  const g = byId("graph");
  g.replaceChildren();
  g.setAttribute("width", layout.width);
  g.setAttribute("height", layout.height);
  g.setAttribute("viewBox", [0, 0, layout.width, layout.height].join(" "));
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
    group.append(
      svg("path", { class: "edge-hit", d: link.path }),
      svg("path", {
        class: "edge-path",
        d: link.path,
        "marker-end": "url(#arrow)",
      }),
      svg(
        "text",
        { x: link.label_x, y: link.label_y, "text-anchor": "middle" },
        short(key.name, 19),
      ),
    );
    action(
      group,
      key.from + " → " + key.to + " · " + key.name + " · " + names[edge.difference.status],
      () => {
        if (map)
          openContext(data.contexts.find((c) => key.from.startsWith(c.id + "/")));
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
      : (external ? item.id + " · " : "") + names[status];
    const group = svg("g", {
      class:
        "node " +
        statusClass(status) +
        (external ? " external" : "") +
        (selected === "s" + node.id ? " active" : ""),
      transform: "translate(" + node.x + "," + node.y + ")",
    });
    group.append(
      svg("rect", { x: -92, y: -32, width: 184, height: 64, rx: 9 }),
      svg(
        "text",
        { x: 0, y: -3, "text-anchor": "middle" },
        short(item.title, 21),
      ),
      svg(
        "text",
        { x: 0, y: 17, "text-anchor": "middle", class: "node-sub" },
        short(sub, 26),
      ),
    );
    action(group, item.title + " · " + sub, () =>
      map ? openContext(item) : inspect("s" + node.id),
    );
    g.append(group);
    for (const label of group.querySelectorAll("text")) {
      const letters = [...label.textContent];
      while (letters.length && label.getComputedTextLength() > 168) {
        letters.pop();
        label.textContent = letters.join("") + "…";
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
  byId("workspace").classList.remove("open");
  byId("home").closest("nav").hidden = !next;
  byId("picker").hidden = !next;
  byId("crumb").textContent = next ? "/  " + next.id : "";
  byId("title").textContent = next ? next.title : "Context map";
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
  return img;
}
function pictures(block, base, head) {
  const controls = el("div", undefined, "controls");
  const stage = el("div");
  const buttons = [];
  function show(mode) {
    buttons.forEach((b) =>
      b.setAttribute("aria-pressed", String(mode === b.textContent)),
    );
    stage.replaceChildren();
    if (mode === "Side by side") {
      const pair = el("div", undefined, "pair");
      for (const [label, url] of [
        ["Base", base],
        ["Head", head],
      ]) {
        const fig = el("figure");
        const box = el("div", undefined, "picture");
        box.append(
          url ? image(url, label) : el("p", "No screenshot", "secondary"),
        );
        fig.append(el("figcaption", label), box);
        pair.append(fig);
      }
      stage.append(pair);
    } else {
      const box = el(
        "div",
        undefined,
        "picture stack" + (mode === "Blink" ? " blink" : ""),
      );
      const after = image(head, "Head");
      box.append(image(base, "Base"), after);
      stage.append(box);
      if (mode === "Overlay") {
        const slider = el("input");
        slider.type = "range";
        slider.value = "50";
        slider.setAttribute("aria-label", "Head screenshot opacity");
        after.style.opacity = "0.5";
        slider.oninput = () => {
          after.style.opacity = slider.value / 100;
        };
        const line = el("div", undefined, "slider");
        line.append("Base", slider, "Head");
        stage.append(line);
      }
    }
  }
  for (const mode of ["Side by side", "Overlay", "Blink"]) {
    const b = el("button", mode);
    b.disabled = mode !== "Side by side" && !(base && head);
    b.onclick = () => show(mode);
    controls.append(b);
    buttons.push(b);
  }
  block.append(controls, stage);
  show("Side by side");
}
function changeRow(element, field, before, after) {
  const row = el("div", undefined, "change");
  row.append(el("strong", [element, field].filter(Boolean).join(" · ")));
  if (before != null) row.append(el("del", before));
  if (before != null && after != null) row.append(" → ");
  if (after != null) row.append(el("ins", after));
  return row;
}
function inspect(key, focus = true) {
  if (!key) {
    openContext(context);
    return;
  }
  selected = key;
  const index = Number(key.slice(1));
  const state = key.startsWith("s");
  const item = state ? data.states[index] : data.edges[index];
  const d = item.difference;
  const panel = byId("detail");
  panel.replaceChildren();
  panel.hidden = false;
  byId("workspace").classList.add("open");
  byId("items").value = key;
  const header = el("div", undefined, "detail-head");
  const close = el("button", "Close");
  close.onclick = () => {
    openContext(context);
    byId("items").focus();
  };
  header.append(
    el("span", names[d.status], "badge " + statusClass(d.status)),
    close,
  );
  panel.append(
    header,
    el("h2", state ? item.title : item.key.name),
    el("p", state ? item.id : item.key.from + " → " + item.key.to, "secondary"),
  );
  const base = data.base.shots[d.base],
    head = data.head.shots[d.head];
  const representative = data.base.checks[d.base];
  const screenshots = section(panel, "Screenshots");
  screenshots.append(el(
    "p",
    plural(d.compared, "position") + " compared · " + d.changed + " changed" +
      (d.one_sided ? " · " + d.one_sided + " reached on one side" : "") +
      (representative ? " · Showing " + representative.path + " / " + representative.step : ""),
    "secondary",
  ));
  pictures(screenshots, base, head);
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
  for (const c of d.changes)
    tree.append(changeRow(c.element, c.field, c.before, c.after));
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
  checks(section(panel, "Arrival checks"), (c) =>
    state
      ? c.expected === item.id
      : c.edge?.from === item.key.from &&
        c.edge?.to === item.key.to &&
        c.edge?.name === item.key.name,
  );
  graph();
  if (focus) {
    panel.focus({ preventScroll: true });
    if (window.matchMedia("(max-width:900px)").matches)
      panel.scrollIntoView({ block: "start" });
  }
}
function switchProfile(next) {
  const contextId = context?.id;
  const state = selected?.startsWith("s");
  const index = Number(selected?.slice(1));
  const item = selected && (state ? data.states[index] : data.edges[index]);
  data = next;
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
byId("items").onchange = (event) => inspect(event.target.value);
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
