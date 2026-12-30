"""Stamp only the staged installer copy with Tauri's bundle discriminator."""
import sys
from pathlib import Path


def stamp(path, kind):
    marker = b"__TAURI_BUNDLE_TYPE_VAR_UNK"
    replacement = {"deb": b"__TAURI_BUNDLE_TYPE_VAR_DEB", "nsis": b"__TAURI_BUNDLE_TYPE_VAR_NSS"}[kind]
    data = path.read_bytes()
    if data.count(marker) != 1:
        raise ValueError("Expected one Tauri bundle marker in the staged executable")
    path.write_bytes(data.replace(marker, replacement))


if __name__ == "__main__":
    stamp(Path(sys.argv[1]), sys.argv[2])
