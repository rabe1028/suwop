"""Generate a standalone, graph-first review from ordered XCTest evidence."""

import argparse
import base64
import copy
import hashlib
import html
import json
from pathlib import Path

from report import ACTIONS, LABELS
from compile import REGISTRY

TITLES = {s.state: label for s, label in zip(REGISTRY, LABELS)}
VERBS = {s.action: label for s, label in zip(REGISTRY, ACTIONS)}
ASSERTIONS = dict(
    gallery="生成動画のボタンが表示される",
    viewer="「写真を編集」が表示される",
    menu="PIN 確認の項目が操作可能で、確認シートはまだ開いていない",
    credentials="PIN 用の認証フォームが表示される",
    confirmation="キャンセルが表示され、タイトルが「ロックへ変更しますか？」になる",
    cancelledSheet="確認のキャンセルボタンが消え、ロックシートを閉じられる",
    returnedViewer="ビューアの閉じるボタンが表示される",
    returnedGallery="元の動画がギャラリーに表示される",
    zeroWrites="writes=0 ／ attempts=0 ／ kind=VIDEO",
)


def load(directory, assets):
    if directory is None:
        return None
    evidence = json.loads((directory / "evidence.json").read_text())
    activities = evidence.get("detail", {}).get("activities_by_state", {})
    rows = []
    for step in evidence["steps"]:
        key = step["state"]
        image = step["image_sha256"]
        if image:
            content = (directory / (key + ".png")).read_bytes()
            if hashlib.sha256(content).hexdigest() != image:
                raise ValueError(f"Image checksum mismatch for {key}")
            assets[image] = "data:image/png;base64," + base64.b64encode(content).decode()
        activity = activities.get(key, {})
        rows.append(
            dict(
                id=key,
                title=TITLES.get(key, key),
                action=step["action"],
                verb=VERBS.get(step["action"], step["action"]),
                image=image,
                assertion=step.get("assertion", ASSERTIONS.get(key, "検証定義なし")),
                result="失敗"
                if activity.get("failed")
                else "成功"
                if activity.get("failed") is False
                else step["status"],
            )
        )
    if len({r["id"] for r in rows}) != len(rows):
        raise ValueError("State IDs must be unique within a scenario")
    return rows


def demo(rows, assets):
    base, head = copy.deepcopy(rows), copy.deepcopy(rows)
    if len(rows) < 5 or "confirmation" not in [r["id"] for r in rows]:
        return [base, head]
    idx = next(i for i, r in enumerate(base) if r["id"] == "confirmation")

    def sample(title, caption):
        svg = f'<svg xmlns="http://www.w3.org/2000/svg" width="360" height="780"><rect width="360" height="780" fill="#e1ebe8"/><rect x="18" y="150" rx="22" width="324" height="460" fill="white"/><g font-family="sans-serif" fill="#163f45"><text x="40" y="210" font-size="19">合成デモ</text><text x="40" y="285" font-size="28">{html.escape(title)}</text><text x="40" y="350" font-size="17">{html.escape(caption)}</text></g></svg>'
        key = hashlib.sha256(svg.encode()).hexdigest()
        assets[key] = "data:image/svg+xml;base64," + base64.b64encode(svg.encode()).decode()
        return key

    base[idx].update(
        image=sample("変更しますか？", "対象の動画を確認"),
        assertion="タイトルが「変更しますか？」になる",
        action="submitPIN",
        verb="PIN を送信",
    )
    head[idx].update(
        image=sample("ロックへ変更しますか？", "変更先と影響を表示"),
        assertion="タイトルが「ロックへ変更しますか？」になる",
    )
    for side, key, title, verb in [
        (base, "oldNotice", "従来の注意画面", "注意事項を表示"),
        (head, "impactPreview", "影響のプレビュー", "影響を確認"),
    ]:
        side.insert(
            idx + 1,
            dict(
                id=key,
                title=title,
                action=key,
                verb=verb,
                image=sample(title, "デモ専用の架空画面"),
                assertion=title + "が表示される",
                result="成功",
            ),
        )
    return [base, head]


def compare(base, head, destination):
    assets = {}
    left, right = load(base, assets), load(head, assets)

    def meta(directory):
        if not directory:
            return {}
        return json.loads((directory / "evidence.json").read_text()).get("provenance", {})

    before, after = meta(base), meta(head)
    if before and after:
        fields = ("conditions", "base_sha", "pr_head_sha", "harness_sha")
        if any(before.get(k) != after.get(k) for k in fields):
            raise ValueError("Different comparison conditions or PR revisions")
    data = dict(
        actual=[left, right], demo=demo(right, assets), assets=assets, provenance=[before, after]
    )
    payload = json.dumps(data, ensure_ascii=False, separators=(",", ":")).replace("<", "\\u003c")
    template = Path(__file__).with_name("graph.html").read_text()
    previous = {r["id"]: r for r in (left or [])}
    fallback = []
    for row in right:
        prior = previous.get(row["id"])
        if left is None:
            status = "比較保留 · base 未取得"
        elif prior is None:
            status = "追加"
        elif prior["action"] != row["action"]:
            status = "変更 · 操作"
        else:
            status = "一致" if prior == row else "変更"
        fallback.append("<li>" + html.escape(row["title"] + " ／ " + status) + "</li>")
    destination.write_text(
        template.replace("__FALLBACK__", "".join(fallback)).replace("__FLOW_DATA__", payload)
    )


def downloaded_sides(directory):
    flat = directory / "evidence.json"
    if flat.is_file():
        provenance = json.loads(flat.read_text())["provenance"]
        tested = provenance["tested_app_sha"]
        if tested != provenance["pr_head_sha"] or tested == provenance["base_sha"]:
            raise ValueError("Single downloaded artifact does not identify a distinct tested PR head")
        return None, directory
    base = directory / "video-flow-base"
    return base if (base / "evidence.json").is_file() else None, directory / "video-flow-head"


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--base", type=Path)
    source = p.add_mutually_exclusive_group(required=True)
    source.add_argument("--head", type=Path)
    source.add_argument("--measurements", type=Path)
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    if args.measurements:
        args.base, args.head = downloaded_sides(args.measurements)
    compare(args.base, args.head, args.out)
