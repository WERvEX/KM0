"""Exercise km0 ask with a real Codex CLI and a loopback-only Responses fixture on Linux."""

import json
import os
import shutil
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

from harness_fixture import ROOT, run_fixture

KM0 = ROOT / "target/debug/km0"
calls = []


class Responses(BaseHTTPRequestHandler):
    def do_POST(self):
        if self.path != "/v1/responses":
            self.send_error(404)
            return
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        calls.append(data["model"])
        if len(calls) == 5:
            context = json.dumps(data["input"])
            assert "session one" in context and "first response" in context and "session two" in context
        replies = [
            '{"action":"delegate","profile":"dev","kind":"code","reason":"inspect"}',
            "worker draft",
            "reviewed answer",
            "first response",
            "second response",
        ]
        item = {
            "type": "message",
            "id": "msg_1",
            "role": "assistant",
            "status": "completed",
            "content": [
                {
                    "type": "output_text",
                    "text": replies[len(calls) - 1],
                    "annotations": [],
                }
            ],
        }
        events = [
            {
                "type": "response.created",
                "response": {"id": "r1", "status": "in_progress"},
            },
            {"type": "response.output_item.done", "output_index": 0, "item": item},
            {
                "type": "response.completed",
                "response": {"id": "r1", "status": "completed", "output": [item]},
            },
        ]
        if len(calls) >= 4:
            events[1:1] = [
                {"type": "response.output_item.added", "output_index": 0,
                 "item": {**item, "content": [], "status": "in_progress"}},
                {"type": "response.content_part.added", "output_index": 0, "content_index": 0,
                 "item_id": item["id"], "part": {"type": "output_text", "text": "", "annotations": []}},
                *[{"type": "response.output_text.delta", "output_index": 0, "content_index": 0,
                   "item_id": item["id"], "delta": part}
                  for part in replies[len(calls) - 1].partition(" ")],
            ]
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for event in events:
            self.wfile.write(
                f"event: {event['type']}\ndata: {json.dumps(event)}\n\n".encode()
            )


def main():
    codex = shutil.which("codex")
    if not codex:
        raise SystemExit("Install Codex CLI before running this optional test")
    with (
        HTTPServer(("127.0.0.1", 0), Responses) as server,
        tempfile.TemporaryDirectory() as folder,
    ):
        root = Path(folder)
        repo = root / "repo"
        repo.mkdir()
        env = {"PATH": os.environ["PATH"], "HOME": folder, "CODEX_HOME": folder}
        subprocess.run(["git", "init", "-q"], cwd=repo, env=env, check=True)
        (root / "config.toml").write_text(f"""
model_provider = "fixture"
[model_providers.fixture]
name = "fixture"
base_url = "http://127.0.0.1:{server.server_port}/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0
""")
        profiles = {
            k: {"model": k, "enabled": True, "agent": "codex", "strengths": k}
            for k in ("lead", "dev")
        }
        config = root / "profiles.json"
        config.write_text(json.dumps({"primary": "lead", "profiles": profiles}))
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            out = subprocess.run(
                [KM0, "ask", config],
                cwd=repo,
                env=env,
                input="inspect a sample",
                text=True,
                stdout=subprocess.PIPE,
                timeout=45,
                check=True,
            )
            assert calls == ["lead", "dev", "lead"], calls
            assert out.stdout.strip() == "reviewed answer", out.stdout
            print("Codex delegation and review passed")
            env["KM0_CODEX_FIXTURE"] = folder
            run_fixture("codex_live", env, repo)
            assert calls[3:] == ["session","session"], calls
        finally:
            server.shutdown()


if __name__ == "__main__":
    main()
