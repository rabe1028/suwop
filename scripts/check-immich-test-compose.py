import json
import sys

errors = []
for name, service in json.load(sys.stdin)["services"].items():
    for port in service.get("ports", []):
        if port.get("host_ip") != "127.0.0.1":
            errors.append(f"{name}: published port {port['target']} must bind to 127.0.0.1")
    if "restart" in service or "restart_policy" in service.get("deploy", {}):
        errors.append(f"{name}: restart policies are not allowed")

if errors:
    raise SystemExit("\n".join(errors))
