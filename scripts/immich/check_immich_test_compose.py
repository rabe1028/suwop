import json
import re
import sys

errors = []
for name, service in json.load(sys.stdin)["services"].items():
    if not re.fullmatch(r"[^@]+@sha256:[0-9a-f]{64}", service.get("image", "")):
        errors.append(f"{name}: image must be pinned by SHA-256 digest")
    for port in service.get("ports", []):
        if port.get("host_ip") != "127.0.0.1":
            errors.append(f"{name}: published port {port['target']} must bind to 127.0.0.1")
    if "restart" in service or "restart_policy" in service.get("deploy", {}):
        errors.append(f"{name}: restart policies are not allowed")

if errors:
    raise SystemExit("\n".join(errors))
