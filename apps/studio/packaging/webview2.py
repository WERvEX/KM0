"""Windows CI only. Real release WebView2, temporary CLI and Git worktree."""
import json
import os
import sqlite3
from pathlib import Path

import subprocess
import tempfile
import time


from pywinauto import Desktop, keyboard


def history_fixture(repo, seed):
    # Only touch the unique, just-created smoke project, after normal exit.
    path = Path(os.environ["LOCALAPPDATA"]) / "dev.km0.studio/history.sqlite3"
    db = sqlite3.connect(path.as_uri() + "?mode=rw", uri=True)
    try:
        with db:
            keys = [key for key, in db.execute("SELECT project FROM projects")
                    if key.endswith(str(repo.resolve()).encode())]
            key, = keys
            row, = db.execute("SELECT id,body FROM history WHERE project=?", (key,))
            thread, body = row
            chat = json.loads(body)
            if seed:
                assert len(chat["turns"]) == 1 and chat["turns"][0]["text"] == "/status"
                chat["turns"][:0] = [
                    {"id": str(i), "text": f"old {i}", "answer": "history", "steps": []}
                    for i in range(10003)
                ]
                db.execute("UPDATE history SET body=?,revision=revision+1 WHERE project=? AND id=?",
                           (json.dumps(chat), key, thread))
                db.execute("DELETE FROM summaries WHERE project=? AND id=?", (key, thread))
            else:
                assert chat["offset"] == 10005 and not chat["turns"]
                rows = db.execute("SELECT pos,body FROM history_turns WHERE project=? AND id=? ORDER BY pos",
                                  (key, thread))
                turns = [json.loads(body) for _, body in rows]
                assert len(turns) == 10005
                assert all(t["text"] == f"old {i}" for i, t in enumerate(turns[:10003]))
                assert "visible.txt" in turns[-2]["answer"] and turns[-1]["text"] == "joint fixture"
                assert db.execute("PRAGMA integrity_check").fetchone() == ("ok",)
                print("Verified Windows migration and 10005 persisted turns")
    finally:
        db.close()


def exercise(binary, repo, env, restart):
    env["WEBVIEW2_USER_DATA_FOLDER"] = str(repo.parent / ("restart" if restart else "initial"))
    process = subprocess.Popen([binary], cwd=repo, env=env)
    try:
        window = Desktop(backend="uia").window(process=process.pid, title="KM0 Studio")
        window.wait("visible", timeout=45)
        window.set_focus()

        def find(name, partial=False):
            until = time.monotonic() + 20
            while time.monotonic() < until:
                for item in window.descendants():
                    title = item.element_info.name
                    if (name in title if partial else title == name) and item.is_enabled():
                        return item
                time.sleep(0.25)
            raise RuntimeError(f"Missing UI Automation control {name}")

        def press(name, keys="{ENTER}"):
            find(name).set_focus()
            time.sleep(0.2)
            keyboard.send_keys(keys, pause=0.08, with_spaces=True)
            time.sleep(0.4)

        find("消息")
        if not restart:
            press("消息", "/status{ENTER}")
        find("visible.txt", partial=True)
        print("Git reply visible", "after restart" if restart else "after submit")
        if restart:
            press("修改文件")
            press("文件操作", "{HOME}{DOWN}{DOWN}")
            press("文件路径", "a.txt")
            press("新增文件路径", "b.txt")
            press("消息", "joint fixture{ENTER}")
            for name, line in (("a.txt", "changed"), ("b.txt", "added")):
                press(f"查看 {name} 差异")
                find(line, partial=True)
            a, b = repo / "a.txt", repo / "b.txt"
            assert a.read_bytes() == ORIGINAL and not b.exists()
            press("确认修改并新增")
            find("撤销本次写入")
            assert a.read_bytes() == UPDATED and b.read_bytes() == CREATED
            press("撤销本次写入")
            press("确认恢复")
            for _ in range(100):
                if a.read_bytes() == ORIGINAL and not b.exists():
                    break
                time.sleep(0.1)
            assert a.read_bytes() == ORIGINAL and not b.exists()
            print("Verified keyboard diff, mixed apply and exact undo")
        subprocess.run(["pwsh", "-NoProfile", "-Command",
                        f"if (!(Get-Process -Id {process.pid}).CloseMainWindow()) {{exit 1}}"], check=True)
        assert process.wait(timeout=20) == 0
    except Exception:
        if "window" in locals() and window.exists():
            print([(c.element_info.control_type, c.element_info.name[:80]) for c in window.descendants()][-80:])
        raise
    finally:
        if process.poll() is None:
            process.kill()
            process.wait()


ORIGINAL = b"old\r\n"
UPDATED = b"changed\r\n"
CREATED = b"added\n"
binary = Path("apps/studio/src-tauri/target/release/km0-studio.exe").resolve(strict=True)
with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
    root = Path(tmp)
    repo = root / "sample repo"
    repo.mkdir()
    subprocess.run(["git", "init", "-q"], cwd=repo, check=True)
    (repo / "a.txt").write_bytes(ORIGINAL)
    subprocess.run(["git", "-c", "core.autocrlf=false", "add", "a.txt"], cwd=repo, check=True)
    subprocess.run(["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                    "commit", "-qm", "base"], cwd=repo, check=True)
    (repo / "visible.txt").touch()
    config = root / "profiles.json"
    config.write_text(json.dumps({"primary": "lead", "profiles": {"lead": {
        "agent": "claude", "model": "fixture", "enabled": True, "strengths": "edit"}}}))
    reply = {"summary": "joint fixture", "changes": [
        {"index": 0, "content": UPDATED.decode()}, {"index": 1, "content": CREATED.decode()}]}
    (root / "claude.cmd").touch()
    entry = root / "node_modules/@anthropic-ai/claude-code/cli.js"
    entry.parent.mkdir(parents=True)
    entry.write_text('if(process.argv.includes("--version")) console.log("1.0.0"); '
                     'else {const q=require("fs").readFileSync(0,"utf8");'
                     'if(!q.includes("joint fixture"))process.exit(2);console.log('
                     + json.dumps(json.dumps(reply)) + ')}')
    env = dict(os.environ, KM0_PROFILES=str(config), PATH=tmp + os.pathsep + os.environ["PATH"])
    for restart in (False, True):
        exercise(binary, repo, env, restart)
        history_fixture(repo, seed=not restart)
