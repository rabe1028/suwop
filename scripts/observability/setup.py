"""Install/unload the opt-in macOS user agents, leaving diagnostics local."""

import os
import plistlib
import shutil
import subprocess
import sys
import time
from pathlib import Path

from scripts.observability.monitor import ROOT

SOURCE = Path(__file__).parent
DOMAIN = f"gui/{os.getuid()}"
FLAG = (
    Path.home()
    / "Library/Containers/jp.rabe1028.suwop.mac/Data"
    / "Library/Application Support/Suwop/LocalOTel.enabled"
)
RELEASE = "github:open-telemetry/opentelemetry-collector-releases"
VERSION = "0.167.0"


def run(*args, check=True):
    return subprocess.run(  # noqa: S603
        args, check=check, capture_output=True, text=True, timeout=180
    ).stdout.strip()


def agent(name, command=None):
    label = f"jp.rabe1028.suwop.{name}"
    agents = Path.home() / "Library/LaunchAgents"
    agents.mkdir(exist_ok=True)
    path = agents / f"{label}.plist"
    run("/bin/launchctl", "bootout", f"{DOMAIN}/{label}", check=False)
    if command is None:
        path.unlink(missing_ok=True)
        return
    data = {
        "Label": label,
        "RunAtLoad": True,
        "ProgramArguments": command,
        "WorkingDirectory": str(ROOT),
        "Umask": 0o077,
        "ProcessType": "Standard",
        "EnvironmentVariables": {"UV_OFFLINE": "1", "UV_NO_PYTHON_DOWNLOADS": "1"},
    }
    if name == "otelcol":
        data["KeepAlive"] = True
    else:
        data["StartInterval"] = 30
    path.write_bytes(plistlib.dumps(data))
    # bootout can return while launchd is still retiring the previous job.
    for attempt in range(10):
        try:
            run("/bin/launchctl", "bootstrap", DOMAIN, str(path))
            return
        except subprocess.CalledProcessError as error:
            if error.returncode != 5 or attempt == 9:
                raise
            time.sleep(0.5)


def main():
    if sys.platform != "darwin" or os.uname().machine != "arm64":
        sys.exit("Requires an Apple Silicon Mac")
    os.umask(0o077)
    if sys.argv[1:] == ["disable"]:
        FLAG.unlink(missing_ok=True)
        agent("diagnostics")
        agent("otelcol")
        return
    if sys.argv[1:] != ["enable"] or not FLAG.parent.is_dir():
        sys.exit("Run Suwop once, then use enable or disable")
    ROOT.mkdir(mode=0o700, parents=True, exist_ok=True)
    ROOT.chmod(0o700)
    mise = shutil.which("mise")
    if not mise:
        sys.exit("mise is required")
    run(mise, "install", f"{RELEASE}[asset_pattern=otelcol_*_darwin_arm64.tar.gz]@{VERSION}")
    binary = Path(run(mise, "where", f"{RELEASE}@{VERSION}")) / "otelcol"
    uv = run(mise, "which", "uv")
    config = ROOT / "collector.yaml"
    run(str(binary), "validate", f"--config={SOURCE / 'collector.yaml'}")
    for name in ("monitor.py", "collector.yaml"):
        tmp = ROOT / (name + ".new")
        shutil.copyfile(SOURCE / name, tmp)
        tmp.replace(ROOT / name)
    agent("otelcol", [str(binary), f"--config={config}"])
    agent("diagnostics", [uv, "run", "--no-project", "python", str(ROOT / "monitor.py"), "tick"])
    FLAG.touch()
    print("Restart Suwop to enable local diagnostics.")


if __name__ == "__main__":
    main()
