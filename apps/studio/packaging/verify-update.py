"""Offline Studio updater rehearsal. Never publish the disposable key or any signature."""
import base64
import json
import os
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile

from bundle import stamp

package = Path(sys.argv[1]).resolve(strict=True)
if package.stat().st_size > 128 * 1024 * 1024:
    raise SystemExit("Package exceeds Studio's download limit")
version = subprocess.check_output([sys.executable, Path(__file__).with_name("version.py")], text=True).strip()
if subprocess.check_output(["dpkg-deb", "-f", package, "Version"], text=True).strip() != version.replace("-preview.", "~preview"):
    raise SystemExit("Unexpected Debian package version")
with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    secret, public, signature = root / "test.key", root / "test.pub", root / "test.sig"
    subprocess.run(["minisign", "-G", "-W", "-p", public, "-s", secret], check=True, stdout=subprocess.DEVNULL)
    subprocess.run(["minisign", "-S", "-s", secret, "-m", package, "-x", signature, "-t", f"version:{version}"], check=True)
    secret.unlink()
    # Use a copy of the test executable with the same bundle marker as the
    # installed binary. The package handoff can reach only the local recorder.
    built = subprocess.check_output(
        ["cargo", "test", "--locked", "--no-run", "--message-format=json",
         "--manifest-path", "apps/studio/src-tauri/Cargo.toml"], text=True)
    tests = [row["executable"] for row in map(json.loads, built.splitlines())
             if row.get("executable") and row["target"]["name"] == "km0-studio"
             and row["profile"]["test"]]
    if len(tests) != 1:
        raise RuntimeError("Expected one Studio test binary")
    binary = root / "installed-test"
    shutil.copy(tests[0], binary)
    stamp(binary, "deb")
    recorder = root / "tools"
    recorder.mkdir()
    capture = recorder / "pkexec"
    capture.write_text("""#!/bin/sh
set -eu
test "$#" = 3
test "$1" = dpkg
test "$2" = -i
test "$3" != "$KM0_FIXTURE_DEB"
/usr/bin/cmp "$3" "$KM0_FIXTURE_DEB"
printf '%s' "$3" > "$HOME/handoff"
""")
    capture.chmod(0o700)
    env = dict(HOME=folder, PATH=str(recorder), TMPDIR=folder,
               KM0_FIXTURE_DEB=str(package),
               KM0_FIXTURE_PUBLIC=base64.b64encode(public.read_bytes()).decode(),
               KM0_FIXTURE_SIGNATURE=base64.b64encode(signature.read_bytes()).decode())
    if "LD_LIBRARY_PATH" in os.environ:
        env["LD_LIBRARY_PATH"] = os.environ["LD_LIBRARY_PATH"]
    subprocess.run([binary, "updates::verify_debian_preview", "--ignored", "--exact"],
                   cwd=root, env=env, check=True)
    staged = Path((root / "handoff").read_text())
    if root not in staged.parents or staged.exists():
        raise RuntimeError("Updater did not clean its staged package")
    print("Verified offline installer handoff and temporary package cleanup")
