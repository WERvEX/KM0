"""Exercise KM0 session creation and resume with a real Claude Code binary and local SSE."""
import json
import os
import shutil
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


class Messages(BaseHTTPRequestHandler):
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path.split("?")[0] != "/v1/messages":
            self.send_error(404)
            return
        turns = json.dumps(body["messages"])
        second = "fixture two" in turns
        assert "fixture one" in turns
        if second:
            assert "first response" in turns
        message = dict(id="msg_fixture", type="message", role="assistant", content=[],
                       model=body["model"], stop_reason=None, stop_sequence=None,
                       usage=dict(input_tokens=12, output_tokens=1))
        events = [
            dict(type="message_start", message=message),
            dict(type="content_block_start", index=0, content_block=dict(type="text", text="")),
            dict(type="content_block_delta", index=0, delta=dict(type="text_delta", text="second response" if second else "first response")),
            dict(type="content_block_stop", index=0),
            dict(type="message_delta", delta=dict(stop_reason="end_turn",stop_sequence=None), usage=dict(output_tokens=3)),
            dict(type="message_stop"),
        ]
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for event in events:
            self.wfile.write(f"event: {event['type']}\ndata: {json.dumps(event)}\n\n".encode())


def main():
    if not shutil.which("claude"):
        raise SystemExit("Install Claude Code before running this optional test")
    with tempfile.TemporaryDirectory() as folder, ThreadingHTTPServer(("127.0.0.1",0), Messages) as server:
        project = Path(folder) / "repo"
        project.mkdir()
        env = {k: os.environ[k] for k in ("PATH","CARGO_HOME","RUSTUP_HOME","CARGO_PROFILE_DEV_DEBUG") if k in os.environ}
        env.update(HOME=folder, KM0_TEST_PROJECT=str(project), ANTHROPIC_API_KEY="local-fixture",
                   ANTHROPIC_BASE_URL=f"http://127.0.0.1:{server.server_port}",
                   CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1", DISABLE_AUTOUPDATER="1")
        threading.Thread(target=server.serve_forever,daemon=True).start()
        try:
            subprocess.run(["cargo","test","--locked","--test","claude_live","--","--ignored"],cwd=ROOT,env=env,timeout=120,check=True)
        finally:
            server.shutdown()


if __name__ == "__main__":
    main()
