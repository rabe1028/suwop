"""Materialize the one-lane Japanese smoke suite from canonical Flow definitions."""

import shutil
from pathlib import Path

PROFILE = "iphone-default-ja"
CONTEXTS = ("library", "gallery-selection", "immich-pin", "protected", "semantic")
# These actions otherwise run only with the English system locale. Keep every
# state matcher and assertion, and change only their standard-size selector.
EN_CONTEXTS = (
    "ordinary-selected",
    "metadata-description",
    "apple-visibility-unhide",
    "apple-trash",
)


def materialize(source: Path, root: Path) -> Path:
    flows = root / "Flows"
    flows.mkdir()
    shutil.copyfile(source.parent / "environment.json", root / "environment.json")
    for context in ("profiles", *CONTEXTS, *EN_CONTEXTS):
        name = f"{context}.yaml"
        text = (source / name).read_text()
        if context in EN_CONTEXTS:
            selector = "only: {language: en, text_size: L}"
            if selector not in text:
                raise ValueError(f"Review basic Flow selectors in {name}")
            text = text.replace(selector, "only: {language: ja, text_size: L}")
        (flows / name).write_text(text)
    return flows
