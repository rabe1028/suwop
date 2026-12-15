"""Run with uv run --no-project python from the workspace root."""

import subprocess
from pathlib import Path

source = Path("crates/suwop-core/src/workflow.rs")
original = source.read_bytes()
boundary = b"""        let stage = self
            .catalog
            .persist_receipt(&step.receipt, Some(rev))"""
early = b"""        io::<Value>(self.ctx, ShellOperation::AppleTrash {
            assets: attempt.sources().to_vec(),
        }).await?;
"""
assert original.count(boundary) == 1
mutant = original.replace(boundary, early + boundary)
assert mutant.count(early) == 1
try:
    source.write_bytes(mutant)
    assert source.read_bytes() == mutant
    result = subprocess.run(
        [
            "cargo", "test", "--locked", "-p", "suwop-core", "--all-features",
            "--test", "suite", "--", "--exact",
            "workflow::move_reverifies_and_persists_before_deleting",
        ],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        check=False,
    )
    print(result.stdout)
    assert result.returncode != 0
    assert "native deletion requires a committed stage" in result.stdout
    assert "left: Copied" in result.stdout and "right: DeletingSource" in result.stdout
    assert "1 failed" in result.stdout
finally:
    if source.read_bytes() != mutant:
        raise RuntimeError("Concurrent workflow edit, refusing to overwrite")
    source.write_bytes(original)
    assert source.read_bytes() == original
