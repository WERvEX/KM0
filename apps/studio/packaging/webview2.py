"""Windows CI only. Real release WebView2, temporary CLI and Git worktree."""
import json
import os
from pathlib import Path
from http.client import HTTPConnection
import subprocess
import tempfile
import time


from playwright.sync_api import sync_playwright


def exercise(driver, binary, repo, env, restart):
    # Use the browser's own port allocation and a clean profile for each
    # launch. A restored reply must come from Studio's SQLite database.
    profile = repo.parent / ("restart" if restart else "initial")
    env["WEBVIEW2_USER_DATA_FOLDER"] = str(profile)
    env["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = "--remote-debugging-port=0"
    process = subprocess.Popen([binary], cwd=repo, env=env)
    try:
        deadline = time.monotonic() + 45
        endpoint = None
        while not endpoint and time.monotonic() < deadline:
            if process.poll() is not None:
                raise RuntimeError("Studio exited before WebView2 connected")
            time.sleep(0.25)
            for marker in profile.glob("**/DevToolsActivePort"):
                lines = marker.read_text().splitlines()
                if len(lines) < 2:
                    continue
                for host in ("127.0.0.1", "::1"):
                    conn = HTTPConnection(host, int(lines[0]), timeout=0.5)
                    try:
                        conn.request("GET", "/json/list")
                        if any(t["type"] == "page" for t in json.load(conn.getresponse())):
                            address = "[::1]" if host == "::1" else host
                            endpoint = f"ws://{address}:{lines[0]}{lines[1]}"
                            break
                    except OSError:
                        pass
                    finally:
                        conn.close()
        if not endpoint:
            subprocess.run(["pwsh", "-NoProfile", "-Command",
                            "Get-CimInstance Win32_Process -Filter 'Name=\"msedgewebview2.exe\"' | "
                            "ForEach-Object {if ($_.CommandLine -match '--remote-debugging-port=([0-9]+)') "
                            "{Write-Host 'WebView2 port flag' $Matches[1]}}"])
            raise RuntimeError("No loopback WebView2 endpoint in temporary profile")
        browser = driver.chromium.connect_over_cdp(endpoint, timeout=15000)
        print("WebView2 CDP", browser.version)
        page = browser.contexts[0].pages[0]
        page.set_default_timeout(15000)
        message = page.get_by_label("消息", exact=True)
        message.wait_for()
        if not restart:
            message.fill("/status")
            message.press("Enter")
        page.locator("article section").filter(has_text="visible.txt").first.wait_for()
        print("Git reply visible", "after restart" if restart else "after submit")
        if restart:
            def button(name):
                return page.get_by_role("button", name=name, exact=True)

            button("修改文件").click()
            page.get_by_label("文件操作").select_option("mixed")
            page.get_by_label("文件路径", exact=True).fill("a.txt")
            page.get_by_label("新增文件路径").fill("b.txt")
            message.fill("joint fixture")
            message.press("Enter")
            for name in ("a.txt", "b.txt"):
                button(f"查看 {name} 差异").press("Enter")
                page.locator("details[data-file][open]").filter(has_text=name).locator("pre").wait_for()
            a, b = repo / "a.txt", repo / "b.txt"
            assert a.read_bytes() == ORIGINAL and not b.exists()
            button("确认修改并新增").press("Enter")
            button("撤销本次写入").wait_for()
            assert a.read_bytes() == UPDATED and b.read_bytes() == CREATED
            button("撤销本次写入").press("Enter")
            button("确认恢复").press("Enter")
            button("撤销本次写入").wait_for(state="detached")
            assert a.read_bytes() == ORIGINAL and not b.exists()
            print("Verified keyboard diff, mixed apply and exact undo")
        browser.close()
        subprocess.run(["pwsh", "-NoProfile", "-Command",
                        f"if (!(Get-Process -Id {process.pid}).CloseMainWindow()) {{exit 1}}"], check=True)
        assert process.wait(timeout=20) == 0
    except Exception:
        if "page" in locals() and not page.is_closed():
            print(page.locator("body").inner_text()[-1800:])
        raise
    finally:
        if process.poll() is None:
            process.kill()
            process.wait()


ORIGINAL = b"old\r\n"
UPDATED = b"changed\r\n"
CREATED = b"added\n"
binary = Path("apps/studio/src-tauri/target/release/km0-studio.exe").resolve(strict=True)
with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp, sync_playwright() as driver:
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
        exercise(driver, binary, repo, env, restart)
