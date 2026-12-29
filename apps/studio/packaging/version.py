"""Keep the installer, WebView and native release versions in lockstep."""
import json
import re
import sys
from pathlib import Path

studio = Path(__file__).resolve().parents[1]
version = json.loads((studio / "package.json").read_text(encoding="utf8"))["version"]
native = studio / "src-tauri"
manifest = (native / "Cargo.toml").read_text(encoding="utf8")
if (
    not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-preview\.[0-9]+)?", version)
    or json.loads((native / "tauri.conf.json").read_text(encoding="utf8"))["version"] != version
    or re.search(r'^version\s*=\s*"([^"]+)"', manifest, re.M)[1] != version
):
    sys.exit("Inconsistent Studio versions")
print(version.replace("-preview.", "~preview") if sys.argv[1:] == ["deb"] else version)
