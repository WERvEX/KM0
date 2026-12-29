"""Run with a disposable venv containing KM0 Runner and TerraceMem. Linux only."""
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request

HERE = Path(__file__).resolve().parent


def serve(ready):
    import uvicorn
    from terracemem.api.app import create_app
    from terracemem.config import Settings

    settings = Settings(_env_file=None, storage_backend="memory", api_keys="fixture:studio",
                        llm_api_key="", embedding_api_key="", reranker_enabled=False,
                        enable_background_worker=False, otel_enabled=False)
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        app = create_app(settings)
        ready.write_text(str(listener.getsockname()[1]))
        uvicorn.Server(uvicorn.Config(app, log_level="warning")).run(sockets=[listener])


def smoke():
    import km0_runner
    print("Testing KM0 Runner", km0_runner.__version__, flush=True)
    with tempfile.TemporaryDirectory() as folder:
        ready = Path(folder) / "port"
        process = subprocess.Popen(
            [sys.executable, "-I", "-B", __file__, "--serve", ready], cwd=folder,
            env={"HOME": folder, "PATH": "/usr/bin:/bin", "TMPDIR": folder},
        )
        try:
            client = urllib.request.build_opener(urllib.request.ProxyHandler({}))
            for _ in range(150):
                if process.poll() is not None:
                    raise RuntimeError("TerraceMem exited during startup")
                if ready.exists() and ready.read_text().isdigit():
                    port = ready.read_text()
                    try:
                        with client.open(f"http://127.0.0.1:{port}/health", timeout=1) as response:
                            if response.status == 200:
                                break
                    except OSError:
                        pass
                time.sleep(0.2)
            else:
                raise RuntimeError("TerraceMem startup timeout")
            subprocess.run(["cargo", "test", "--locked", "--manifest-path", HERE / "src-tauri/Cargo.toml",
                            "workflow::companions", "--", "--ignored", "--exact", "--nocapture"],
                           check=True, env=dict(os.environ, KM0_TEST_PORT=port,
                                                KM0_TEST_PYTHON=sys.executable))
        finally:
            process.terminate()
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--serve":
        serve(Path(sys.argv[2]))
    else:
        smoke()
