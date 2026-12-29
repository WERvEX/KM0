"""Offline Studio updater rehearsal. Never publish the disposable key or any signature."""
import base64
import os
from pathlib import Path
import subprocess
import sys
import tempfile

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
    env = dict(os.environ, KM0_FIXTURE_DEB=str(package),
               KM0_FIXTURE_PUBLIC=base64.b64encode(public.read_bytes()).decode(),
               KM0_FIXTURE_SIGNATURE=base64.b64encode(signature.read_bytes()).decode())
    subprocess.run(["cargo", "test", "--locked", "--manifest-path", "apps/studio/src-tauri/Cargo.toml",
                    "updates::verify_debian_preview", "--", "--ignored", "--exact"], env=env, check=True)
