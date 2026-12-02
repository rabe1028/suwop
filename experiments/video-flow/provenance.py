"""Capture the tested application revision separately from the shared UI test driver."""

import hashlib
import json
import os
from pathlib import Path

env = os.environ
runtime = next(
    r
    for r in json.loads(env["RUNTIME_JSON"])["runtimes"]
    if r["identifier"] == "com.apple.CoreSimulator.SimRuntime.iOS-26-4"
)
print(
    json.dumps(
        {
            "base_sha": env["BASE_SHA"],
            "pr_head_sha": env["PR_HEAD_SHA"],
            "tested_app_sha": env["TESTED_SHA"],
            "harness_sha": env["PR_HEAD_SHA"],
            "conditions": {
                "device": "iPhone 17 Pro",
                "runtime_build": runtime["buildversion"],
                "xcode": env["XCODE_VERSION"],
                "language": "ja",
                "region": "JP",
                "text_size": "AX3",
                "status_bar": "9:41",
                "fixture": "generated selected VIDEO",
                "plan_sha256": hashlib.sha256(
                    Path(__file__).with_name("plan.json").read_bytes()
                ).hexdigest(),
            },
        },
        indent=2,
    )
)
