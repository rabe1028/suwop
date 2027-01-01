"""Run both controls against an isolated copy of the catalog crate."""

import shutil
import subprocess
import tempfile
from pathlib import Path

crate = Path(__file__).resolve().parents[1]
root = crate.parents[1]
with tempfile.TemporaryDirectory() as directory:
    work = Path(directory)
    manifest = (root / "Cargo.toml").read_text().splitlines()
    members = next(i for i, line in enumerate(manifest) if line.startswith("members ="))
    manifest[members] = 'members = ["crates/suwop-repository"]'
    (work / "Cargo.toml").write_text("\n".join(manifest) + "\n")
    shutil.copy(root / "Cargo.lock", work)
    copy = work / "crates/suwop-repository"
    shutil.copytree(crate, copy)
    path = copy / "src/materialize.rs"
    original = path.read_text()
    for label, old, new in [
        ("name edge", "            NAME_EDGE,", ""),
        ("new key seed", "for &pk in &seen {", "for &pk in seen.iter().take(0) {"),
    ]:
        if original.count(old) != 1:
            raise AssertionError(label)
        mutated = original.replace(old, new)
        path.write_text(mutated)
        if path.read_text() != mutated or old in mutated:
            raise AssertionError(label)
        run = subprocess.run(  # noqa: S603
            [  # noqa: S607
                "cargo",
                "test",
                "--offline",
                "--manifest-path",
                str(work / "Cargo.toml"),
                "-p",
                "suwop-repository",
                "incremental_matches_whole_inventory",
            ],
            cwd=root,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if run.returncode == 0 or "oracle mismatch seed=" not in run.stdout:
            raise SystemExit(f"{label} did not fire\n{run.stdout}")
        print(label, next(line for line in run.stdout.splitlines() if "oracle mismatch" in line))
