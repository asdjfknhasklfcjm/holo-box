"""Choose an available, powered-off iPhone for isolated packaging checks."""
import json
from pathlib import Path
import subprocess


def available(kind):
    result = subprocess.check_output(["xcrun", "simctl", "list", kind, "-j"])
    return json.loads(result)[kind]


def choose(devices, runtimes):
    def priority(runtime):
        version = tuple(int(n) for n in runtime["version"].split("."))
        return version[:2] != (18, 5), version

    ios = [r for r in runtimes if r.get("isAvailable", True) and ".SimRuntime.iOS-" in r["identifier"]]
    for runtime in sorted(ios, key=priority, reverse=True):
        if priority(runtime)[1][0] < 16:
            continue
        for device in devices.get(runtime["identifier"], []):
            if not device.get("isAvailable", True) or "iPhone" not in device["name"] or device["state"] != "Shutdown":
                continue
            folder = ""
            if not priority(runtime)[0]:
                # Apple Frameworks Engineer, developer.apple.com/forums/thread/785964.
                # Only the 18.5 simulator moved the Swift WebKit overlay. Keep
                # the packaged application and the phone deployment target intact.
                root = runtime.get("runtimeRoot") or (Path(runtime["bundlePath"]) / "Contents/Resources/RuntimeRoot")
                path = Path(root) / "System/Cryptexes/OS/usr/lib/swift"
                if not (path / "libswiftWebKit.dylib").is_file():
                    raise SystemExit("iOS 18.5 simulator's WebKit library is unavailable")
                folder = str(path)
            return device["udid"], folder
    raise SystemExit("No powered-off iPhone simulator is available")


if __name__ == "__main__":
    device, swift = choose(available("devices"), available("runtimes"))
    print(device)
    print(swift)
