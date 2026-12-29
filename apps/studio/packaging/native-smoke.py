"""Confirm that React initialized the native project, not just an empty window."""
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time


def wait_for(db, project, process=None, message=False):
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        if process and process.poll() is not None:
            raise RuntimeError("Studio exited before the WebView was ready")
        if db.exists():
            try:
                conn = sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)
                try:
                    for (key,) in conn.execute("SELECT project FROM projects"):
                        # Windows canonical paths can include the extended path prefix.
                        if not key.endswith(str(project.resolve()).encode()):
                            continue
                        if not message:
                            return
                        for (body,) in conn.execute("SELECT body FROM history WHERE project=? AND body IS NOT NULL", (key,)):
                            turn = json.loads(body)["turns"][-1]
                            if turn["text"] == "/status" and "visible.txt" in turn.get("answer", ""):
                                return
                finally:
                    conn.close()
            except sqlite3.OperationalError:
                pass  # Initial database creation may still be in progress.
        time.sleep(0.15)
    raise RuntimeError("Timed out waiting for Studio project initialization or the Git reply")


def linux(binary):
    if not os.environ.get("DISPLAY") or "xvfb-run" not in os.environ.get("XAUTHORITY", ""):
        raise RuntimeError("Run inside a dedicated xvfb-run session")
    with tempfile.TemporaryDirectory() as folder:
        home = Path(folder)
        project = home / "Studio smoke"
        project.mkdir()
        subprocess.run(["git", "init", "-q", str(project)], check=True)
        (project / "visible.txt").write_text("sample")
        env = {k: os.environ[k] for k in ("DISPLAY", "PATH", "XAUTHORITY", "LD_LIBRARY_PATH", "DBUS_SESSION_BUS_ADDRESS") if k in os.environ}
        env.update(HOME=folder, LANG="C.UTF-8", WEBKIT_DISABLE_DMABUF_RENDERER="1", WEBKIT_DISABLE_COMPOSITING_MODE="1")
        db = home / ".local/share/dev.km0.studio/history.sqlite3"
        process = subprocess.Popen([binary, "--project", project], env=env)
        try:
            wait_for(db, project, process)
            time.sleep(1)  # allow React to mount after the initial IPC response
            window = subprocess.check_output(["xdotool", "search", "--onlyvisible", "--pid", str(process.pid), "--name", "KM0 Studio"], text=True).splitlines()[-1]
            subprocess.run(["xdotool", "windowfocus", window, "mousemove", "--window", window, "600", "660", "click", "1"], check=True)
            time.sleep(0.25)
            subprocess.run(["xdotool", "type", "--delay", "95", "/status"], check=True)
            time.sleep(0.25)
            subprocess.run(["xdotool", "key", "Return"], check=True)
            wait_for(db, project, process, message=True)
            print("Verified native Linux WebView, Git reply and persisted conversation")
        finally:
            process.terminate()
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


if __name__ == "__main__":
    if sys.platform == "win32":
        wait_for(Path(os.environ["LOCALAPPDATA"]) / "dev.km0.studio/history.sqlite3", Path(sys.argv[1]))
        print("Verified native Windows WebView project initialization")
    elif sys.platform == "linux":
        linux(sys.argv[1])
