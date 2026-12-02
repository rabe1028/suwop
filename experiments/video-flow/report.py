"""Render one selected XCTest result. Missing evidence stays visible."""

import argparse
import hashlib
import json
import shutil
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

from compile import ROOT, compile_plan

TEST = "ImmichVisibilityUITests/testFlow"
LABELS = [
    "ギャラリー",
    "動画ビューア",
    "編集メニュー",
    "PIN 認証",
    "ロックへの変更確認",
    "キャンセル後のシート",
    "キャンセル後のビューア",
    "戻ったギャラリー",
    "書き込み検証",
]
ACTIONS = [
    "fixture 起動",
    "動画を選択",
    "編集を開く",
    "PIN 確認を選ぶ",
    "fixture で認証",
    "キャンセル",
    "シートを閉じる",
    "ビューアを閉じる",
    "カウンターを読む",
]


def cli(*args):
    return subprocess.check_output(args, text=True)


def extract(bundle, temp):
    def result(subcommand, *args):
        return json.loads(
            cli(
                "xcrun",
                "xcresulttool",
                "get",
                "test-results",
                subcommand,
                "--path",
                str(bundle),
                *args,
            )
        )

    summary = result("summary")
    tests = result("tests")

    def leaves(nodes):
        for node in nodes:
            if node.get("nodeType") == "Test Case":
                yield node
            yield from leaves(node.get("children", []))

    nodes = [
        n
        for n in leaves(tests["testNodes"])
        if n.get("nodeIdentifier", "").removesuffix("()") == TEST
    ]
    if len(nodes) != 1:
        raise ValueError("Expected exactly one flow test result")
    node = nodes[0]
    recorded_plan = json.loads((bundle.parent / "flow-plan.log").read_text())
    if recorded_plan != json.loads((ROOT / "plan.json").read_text()):
        raise ValueError("Run and selected source use different plans")
    tree = result("activities", "--test-id", node["nodeIdentifier"])

    def walk(data):
        if isinstance(data, dict):
            yield data
            for value in data.values():
                yield from walk(value)
        elif isinstance(data, list):
            for value in data:
                yield from walk(value)

    activities = {}
    for a in walk(tree):
        title = a.get("title", "")
        if title.startswith("flow."):
            key = title.removeprefix("flow.")
            failed = any(x.get("isAssociatedWithFailure") for x in walk(a))
            activities[key] = {
                "failed": failed,
                "startTime": a.get("startTime"),
                "endTime": a.get("endTime"),
            }
            if failed:
                summary["failed_state"] = key
    summary["activities_by_state"] = activities
    if node["result"] == "Passed" and set(activities) != {s["state"] for s in recorded_plan}:
        raise ValueError("Passing test lacks expected activity evidence")
    cli(
        "xcrun",
        "xcresulttool",
        "export",
        "attachments",
        "--path",
        str(bundle),
        "--test-id",
        node["nodeIdentifier"],
        "--output-path",
        str(temp),
    )
    images = {}
    for group in json.loads((temp / "manifest.json").read_text()):
        for a in group["attachments"]:
            for state in [s.state for s in compile_plan((ROOT / "video.feature").read_text())]:
                name = a["suggestedHumanReadableName"]
                if (
                    name.startswith("flow-" + state)
                    or (
                        state == "menu"
                        and name.startswith("write-contract-AX3-verification-action")
                    )
                ) and not a["isAssociatedWithFailure"]:
                    images[state] = temp / a["exportedFileName"]
    return node["result"], images, summary


def save(bundle, out, provenance):
    with TemporaryDirectory() as temp:
        result, images, summary = extract(bundle, Path(temp))
        plan = compile_plan((ROOT / "video.feature").read_text())
        if result != "Passed" or set(images) != {
            s.state for s in plan if s.action != "verifyCounters"
        }:
            raise ValueError("Incomplete successful flow evidence")
        out.mkdir(parents=True, exist_ok=True)
        rows = []
        for step in plan:
            image = images.get(step.state)
            digest = None
            if image:
                target = out / (step.state + ".png")
                shutil.copyfile(image, target)
                digest = hashlib.sha256(target.read_bytes()).hexdigest()
            rows.append(
                dict(state=step.state, action=step.action, status="実測", image_sha256=digest)
            )
        evidence = dict(test=TEST, result=result, steps=rows, detail=summary, provenance=provenance)
        (out / "evidence.json").write_text(
            json.dumps(evidence, indent=2, ensure_ascii=False) + "\n"
        )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for name in ("bundle", "out", "provenance"):
        p.add_argument("--" + name, required=True, type=Path)
    args = p.parse_args()
    save(args.bundle, args.out, json.loads(args.provenance.read_text()))
