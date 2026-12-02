"""Exact step registry for the supported English Gherkin subset."""

import argparse
import json
from dataclasses import asdict, dataclass
from enum import Enum
from pathlib import Path

ROOT = Path(__file__).resolve().parent


class Kind(str, Enum):
    LAUNCH = "launch"
    TAP = "tap"
    VERIFY = "verify"


@dataclass(frozen=True)
class Step:
    keyword: str
    phrase: str
    kind: Kind
    action: str
    state: str


REGISTRY = [
    Step(
        "Given",
        "a gallery with a generated timeline video",
        Kind.LAUNCH,
        "launchGallery",
        "gallery",
    ),
    Step("When", "I open the selected video", Kind.TAP, "openVideo", "viewer"),
    Step("When", "I open its edit menu", Kind.TAP, "openMenu", "menu"),
    Step("When", "I request PIN verification", Kind.TAP, "requestVerification", "credentials"),
    Step(
        "When", "I authenticate with fixture credentials", Kind.TAP, "authenticate", "confirmation"
    ),
    Step("When", "I cancel the destination change", Kind.TAP, "cancelChange", "cancelledSheet"),
    Step("When", "I close the lock sheet", Kind.TAP, "closeSheet", "returnedViewer"),
    Step("When", "I close the viewer", Kind.TAP, "closeViewer", "returnedGallery"),
    Step(
        "Then",
        "the fixture reports zero writes and zero attempts",
        Kind.VERIFY,
        "verifyCounters",
        "zeroWrites",
    ),
]


def compile_plan(source, registry=REGISTRY):
    lines = [
        (i, line.strip())
        for i, line in enumerate(source.splitlines(), 1)
        if line.strip() and not line.strip().startswith("#")
    ]
    if (
        len(lines) < 3
        or not lines[0][1].startswith("Feature: ")
        or not lines[1][1].startswith("Scenario: ")
    ):
        raise ValueError("Expected one Feature and one Scenario")
    plan = []
    previous = None
    for i, line in lines[2:]:
        keyword, _, phrase = line.partition(" ")
        if keyword != "And":
            previous = keyword
        matches = [s for s in registry if s.keyword == previous and s.phrase == phrase]
        if len(matches) != 1:
            raise ValueError(f"line {i}: {len(matches)} matches: {line}")
        plan.append(matches[0])
    if plan != REGISTRY:
        raise ValueError("Unsupported transition sequence in this single-flow prototype")
    return plan


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--feature", type=Path, default=ROOT / "video.feature")
    p.add_argument("--generate", type=Path, metavar="SWIFT_OUTPUT")
    p.add_argument("--save-plan", action="store_true", help="Explicitly update the reviewed plan")
    args = p.parse_args()
    plan = compile_plan(args.feature.read_text())
    path = ROOT / "plan.json"
    candidate = json.dumps([asdict(s) for s in plan], indent=2) + "\n"
    if args.save_plan:
        path.write_text(candidate)
    saved = json.loads(path.read_text())
    if saved != json.loads(candidate):
        raise SystemExit(
            "Gherkin/registry and saved plan.json differ; review the changes before updating the plan"
        )
    plan = [Step(**dict(s, kind=Kind(s["kind"]))) for s in saved]
    if args.generate:
        cases = ", ".join(step.action for step in REGISTRY)
        literal = ",\n".join(f'        (.{s.action}, "{s.state}")' for s in plan)
        args.generate.write_text(
            f"enum FlowAction {{ case {cases} }}\nlet videoFlow: [(FlowAction, String)] = [\n{literal}\n]\n"
        )
    print(json.dumps([asdict(s) for s in plan], indent=2))
