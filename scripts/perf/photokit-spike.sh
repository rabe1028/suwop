#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
platform=simulator
mode=scripted
while (($#)); do
    case "$1" in
        --device) platform=device; udid=${2:?missing UDID}; shift ;;
        --mac) platform=mac ;;
        --manual)
            mode=manual
            case "${2:-}" in
                insert|edit|favorite|unfavorite|hide|unhide|delete) mode="manual-$2"; shift ;;
            esac ;;
        --memory|--control) mode=${1#--} ;;
        *) echo "Usage: $0 [--device UDID | --mac] [--manual [action] | --memory | --control]" >&2; exit 2 ;;
    esac
    shift
done

bundle=jp.rabe1028.suwop.spike
run=$(uuidgen)
out="$PWD/.build/photokit-spike"
mkdir -p "$out"
file="$out/$platform-$mode-$run.json"
scheme=PhotoKitChangeSpike_iOS
case "$platform" in
    simulator)
        udid=$(xcrun simctl create "Suwop PhotoKit Spike $run" \
            "$(uv run --no-project python -m scripts.vrt.vrt config device)" \
            "$(uv run --no-project python -m scripts.vrt.vrt config runtime)")
        trap 'xcrun simctl shutdown "$udid" >/dev/null 2>&1; xcrun simctl delete "$udid"' EXIT
        destination="generic/platform=iOS Simulator"
        suffix=-iphonesimulator ;;
    device)
        : "${SUWOP_SIGN_IDENTITY:?set signing identity}" "${SUWOP_SIGN_PROFILE:?set mobileprovision path}"
        destination=generic/platform=iOS
        suffix=-iphoneos ;;
    mac)
        scheme=PhotoKitChangeSpike_macOS
        destination=platform=macOS,arch=arm64
        suffix= ;;
esac

xcodegen dump --type json | uv run --no-project python -c '
import json, sys
spec = json.load(sys.stdin)
name = "PhotoKitChangeSpike"
json.dump(dict(name=name, settings=spec["settings"], targets={name: spec["targets"][name]}), sys.stdout)
' > "$out/spike.json"
xcodegen generate --spec "$out/spike.json" --project-root "$PWD" --project "$out"
xcodebuild -quiet -project "$out/PhotoKitChangeSpike.xcodeproj" -scheme "$scheme" -configuration Release \
    -derivedDataPath "$out/DerivedData" -destination "$destination" CODE_SIGNING_ALLOWED=NO build
app="$out/DerivedData/Build/Products/Release$suffix/PhotoKitChangeSpike.app"
case "$platform" in
    simulator)
        xcrun simctl bootstatus "$udid" -b
        xcrun simctl install "$udid" "$app"
        xcrun simctl privacy "$udid" grant photos "$bundle"
        container=$(xcrun simctl get_app_container "$udid" "$bundle" data)
        SIMCTL_CHILD_SPIKE_RUN="$run" SIMCTL_CHILD_SPIKE_MODE="$mode" \
            xcrun simctl launch --terminate-running-process "$udid" "$bundle" ;;
    device)
        security cms -D -i "$SUWOP_SIGN_PROFILE" -o "$out/$run.plist"
        entitlements="$out/$run.entitlements"
        uv run --no-project python - "$out/$run.plist" "$bundle" "$entitlements" <<'PYTHON'
import fnmatch, plistlib, sys
from pathlib import Path

profile = plistlib.loads(Path(sys.argv[1]).read_bytes())
app = profile["ApplicationIdentifierPrefix"][0] + "." + sys.argv[2]
allowed = profile["Entitlements"]
if not fnmatch.fnmatchcase(app, allowed["application-identifier"]):
    sys.exit("Profile does not cover spike bundle")
Path(sys.argv[3]).write_bytes(plistlib.dumps({
    "application-identifier": app,
    "com.apple.developer.team-identifier": profile["TeamIdentifier"][0],
    "get-task-allow": allowed.get("get-task-allow", False),
    "keychain-access-groups": [app],
}))
PYTHON
        cp "$SUWOP_SIGN_PROFILE" "$app/embedded.mobileprovision"
        codesign --force --sign "$SUWOP_SIGN_IDENTITY" --timestamp=none --entitlements "$entitlements" "$app"
        codesign --verify --deep --strict "$app"
        xcrun devicectl device install app --device "$udid" "$app"
        DEVICECTL_CHILD_SPIKE_RUN="$run" DEVICECTL_CHILD_SPIKE_MODE="$mode" \
            xcrun devicectl device process launch --device "$udid" --terminate-existing "$bundle" ;;
    mac)
        codesign --force --sign - "$app"
        container=$HOME
        open -n --env "SPIKE_RUN=$run" --env "SPIKE_MODE=$mode" "$app" ;;
esac

echo "Waiting for $file. Respond to Photos prompts on the host."
for ((attempt=0; attempt<150; attempt++)); do
    sleep 2
    if [[ "$platform" == device ]]; then
        xcrun devicectl device copy from --device "$udid" --domain-type appDataContainer \
            --domain-identifier "$bundle" --source "Documents/$run.json" --destination "$file" \
            >"$out/$run-copy.log" 2>&1 || continue
    else
        [[ -f "$container/Documents/$run.json" ]] || continue
        cp "$container/Documents/$run.json" "$file"
    fi
    echo "$file"
    uv run --no-project python NativeAcceptance/PhotoKitChangeSpike/report.py "$file"
    exit 0
done
echo "Timed out waiting for $run.json" >&2
exit 1
