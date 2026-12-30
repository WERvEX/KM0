"""Compile with the developer toolchain, run only the test with its private HOME."""

import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def run_fixture(name, env, cwd):
    build = subprocess.run(
        ["cargo", "test", "--locked", "--test", name, "--no-run", "--message-format=json"],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        check=True,
    )
    binaries = [
        item["executable"]
        for item in map(json.loads, build.stdout.splitlines())
        if item.get("executable") and item["target"]["name"] == name
    ]
    (binary,) = binaries
    subprocess.run([binary, "--ignored", "--exact", "real_session"],
                   cwd=cwd, env=env, timeout=90, check=True)
