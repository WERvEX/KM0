"""Confirm that React initialized the native project, not just an empty window."""
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time


def wait_for(db, project, process=None, expected=0):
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
                        if not expected:
                            if process and not conn.execute("SELECT 1 FROM summaries WHERE project=? AND id='seed'", (key,)).fetchone():
                                continue
                            return
                        for thread, body in conn.execute("SELECT id,body FROM history WHERE project=? AND body IS NOT NULL", (key,)):
                            turns = json.loads(body)["turns"]
                            if not turns:
                                turns = [json.loads(row[0]) for row in conn.execute(
                                    "SELECT body FROM history_turns WHERE project=? AND id=? ORDER BY pos", (key, thread))]
                            if len(turns) < 121 + expected:
                                continue
                            if len(turns) != 121 + expected or turns[0]["answer"] != "oldest":
                                raise RuntimeError("Paged save lost or duplicated turns")
                            if "visible.txt" not in turns[-1].get("answer", ""):
                                continue
                            if len({t["id"] for t in turns}) != len(turns) or any(
                                t["text"] != "/status" or "visible.txt" not in t.get("answer", "")
                                for t in turns[121:]
                            ):
                                raise RuntimeError("Unexpected Git conversation state")
                            return
                finally:
                    conn.close()
            except sqlite3.OperationalError:
                pass  # Initial database creation may still be in progress.
        time.sleep(0.15)
    raise RuntimeError("Timed out waiting for Studio project initialization or the Git reply")


def request_close(window):
    # Use the window manager protocol. xdotool windowclose destroys the X window.
    from Xlib import X, display, protocol
    server = display.Display()
    try:
        target = server.create_resource_object("window", int(window))
        target.send_event(protocol.event.ClientMessage(
            window=target, client_type=server.intern_atom("WM_PROTOCOLS"),
            data=(32, [server.intern_atom("WM_DELETE_WINDOW"), X.CurrentTime, 0, 0, 0])))
        server.sync()
    finally:
        server.close()


def sample(pid, count):
    # Diagnostics only. Include WebKit children, without claiming a leak threshold.
    snapshot = subprocess.check_output(["ps", "-eo", "pid=,ppid=,rss="], text=True)
    children = {}
    usage = {}
    for line in snapshot.splitlines():
        child, parent, rss = map(int, line.split())
        children.setdefault(parent, []).append(child)
        usage[child] = rss
    seen = set()
    pending = [pid]
    while pending:
        current = pending.pop()
        if current not in seen:
            seen.add(current)
            pending.extend(children.get(current, []))
    total = sum(usage.get(p, 0) for p in seen)
    print(f"{count} replies, {len(seen)} processes, summed RSS {total} KiB", flush=True)


def linux(binary, rounds):
    if not 1 <= rounds <= 10000:
        raise ValueError("Expected 1–10000 rounds")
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
        # Open a pre-pagination Studio database and append through the actual UI.
        db.parent.mkdir(parents=True, exist_ok=True)
        key = str(project.resolve()).encode()
        conn = sqlite3.connect(db)
        try:
            conn.executescript("""
                CREATE TABLE projects(project BLOB PRIMARY KEY);
                CREATE TABLE history(project BLOB,id TEXT,revision INTEGER NOT NULL,body TEXT,
                                      PRIMARY KEY(project,id), UNIQUE(project,revision));
            """)
            turns = [{"id": str(i), "text": f"older {i}", "answer": "oldest" if not i else "ok", "steps": []} for i in range(121)]
            conn.execute("INSERT INTO projects VALUES (?)", (key,))
            conn.execute("INSERT INTO history VALUES (?, 'seed', 1, ?)", (key, json.dumps({"id": "seed", "turns": turns})))
            conn.commit()
        finally:
            conn.close()
        process = subprocess.Popen([binary, "--project", project], env=env)
        try:
            wait_for(db, project, process)
            window = subprocess.check_output(["xdotool", "search", "--onlyvisible", "--pid", str(process.pid), "--name", "KM0 Studio"], text=True).splitlines()[-1]
            subprocess.run(["xclip", "-selection", "clipboard"], input=b"/status", check=True)
            # Wait for the actual composer. A slow mount must not turn an
            # empty-window close into a false draft-protection failure.
            for _ in range(12):
                time.sleep(0.5)
                subprocess.run(["xdotool", "windowfocus", window, "mousemove", "--window", window,
                                "600", "660", "click", "1", "key", "--clearmodifiers", "ctrl+a", "ctrl+v"], check=True)
                time.sleep(0.3)
                subprocess.run(["xdotool", "key", "ctrl+a"], check=True)
                time.sleep(0.15)
                selection = subprocess.run(["xclip", "-selection", "primary", "-o"],
                                           capture_output=True, timeout=2)
                if selection.stdout == b"/status":
                    subprocess.run(["xdotool", "key", "End"], check=True)
                    break
            else:
                raise RuntimeError("Could not verify /status in the composer")
            request_close(window)
            time.sleep(0.8)
            if process.poll() is not None:
                raise RuntimeError("Studio discarded an unsent draft on close")
            subprocess.run(["xdotool", "key", "Escape"], check=True)
            time.sleep(0.35)
            # Restore focus after WebKit dismisses the close dialog.
            subprocess.run(["xdotool", "windowfocus", window, "mousemove", "--window", window, "600", "660", "click", "1"], check=True)
            subprocess.run(["xdotool", "key", "Return"], check=True)
            wait_for(db, project, process, expected=1)
            sample(process.pid, 1)
            for count in range(2, rounds + 1):
                time.sleep(0.22)
                subprocess.run(["xdotool", "windowfocus", window, "mousemove", "--window", window, "600", "660", "click", "1"], check=True)
                subprocess.run(["xdotool", "key", "--clearmodifiers", "ctrl+v"], check=True)
                time.sleep(0.15)
                subprocess.run(["xdotool", "key", "Return"], check=True)
                wait_for(db, project, process, expected=count)
                if count % 25 == 0 or count == rounds:
                    sample(process.pid, count)
            time.sleep(0.4)
            request_close(window)
            if process.wait(timeout=12) != 0:
                raise RuntimeError("Studio did not exit normally")
            with sqlite3.connect(db.as_uri() + "?mode=ro", uri=True) as check:
                if check.execute("PRAGMA integrity_check").fetchone() != ("ok",):
                    raise RuntimeError("SQLite integrity check failed")
            from history_export import export
            snapshot = home / "preview37.sqlite3"
            export(db, snapshot)
            try:
                export(db, snapshot)
                raise RuntimeError("Overwrote an existing history snapshot")
            except FileExistsError:
                pass
            with sqlite3.connect(snapshot.as_uri() + "?mode=ro", uri=True) as restored:
                raw, = restored.execute("SELECT body FROM history WHERE project=? AND id='seed'", (key,)).fetchone()
                recovered = json.loads(raw)["turns"]
                if len(recovered) != 121 + rounds or recovered[:121] != turns or "visible.txt" not in recovered[-1]["answer"]:
                    raise RuntimeError("Incomplete Preview 37 snapshot")
            print("Verified native Linux WebView, draft protection, Git reply, paged append and normal exit")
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
        linux(sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else 1)
