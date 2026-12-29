"""Run with a disposable venv containing KM0 Runner and TerraceMem. Linux only."""
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time


HERE = Path(__file__).resolve().parent


def serve(ready, cluster):
    import uvicorn
    from terracemem.api.app import create_app
    from terracemem.config import Settings

    backend = dict(storage_backend="memory")
    if cluster:
        backend = dict(storage_backend="postgres", lexical_backend="native",
                       database_url=(cluster / "dsn").read_text())
    settings = Settings(_env_file=None, **backend, api_keys="fixture:studio",
                        llm_api_key="", embedding_api_key="", reranker_enabled=False,
                        enable_background_worker=False, otel_enabled=False)
    with socket.socket() as listener:
        listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        listener.bind(("127.0.0.1", int(ready.read_text()) if ready.exists() else 0))
        app = create_app(settings)
        ready.write_text(str(listener.getsockname()[1]))
        # Keep the port reserved but refuse connections until the same
        # Studio process has observed an outage and used local Git.
        for _ in range(1800):
            if ready.with_name("start").exists():
                break
            time.sleep(0.1)
        else:
            raise RuntimeError("Studio never requested service startup")
        uvicorn.Server(uvicorn.Config(app, log_level="warning")).run(sockets=[listener])


def smoke(cluster):
    import km0_runner
    print("Testing KM0 Runner", km0_runner.__version__, flush=True)
    with tempfile.TemporaryDirectory() as folder:
        ready = Path(folder) / "port"
        def start():
            return subprocess.Popen(
                [sys.executable, "-I", "-B", __file__, "--serve", ready, *([cluster] if cluster else [])],
                cwd=folder, env={"HOME": folder, "PATH": "/usr/bin:/bin", "TMPDIR": folder},
            )
        process = start()
        try:
            for _ in range(150):
                if process.poll() is not None:
                    raise RuntimeError("TerraceMem exited during startup")
                if ready.exists() and ready.read_text().isdigit():
                    port = ready.read_text()
                    break
                time.sleep(0.2)
            else:
                raise RuntimeError("TerraceMem startup timeout")
            env = dict(os.environ, KM0_TEST_PORT=port, KM0_TEST_START=str(ready.with_name("start")),
                       KM0_TEST_PYTHON=sys.executable)
            env.pop("KM0_TEST_RESTART", None)
            if cluster:
                env["KM0_TEST_RESTART"] = str(cluster)
            test = subprocess.Popen(["cargo", "test", "--locked", "--manifest-path", HERE / "src-tauri/Cargo.toml",
                            "workflow::companions", "--", "--ignored", "--exact", "--nocapture"],
                                    env=env)
            if cluster:
                while test.poll() is None and not (cluster / "restart").exists():
                    time.sleep(0.1)
                process.terminate()
                process.wait(timeout=15)
                (cluster / "offline").touch()
                while test.poll() is None and not (cluster / "online").exists():
                    time.sleep(0.1)
                process = start()
            if test.wait():
                raise RuntimeError("Studio workflow failed")
        finally:
            process.terminate()
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


if __name__ == "__main__":
    if sys.argv[1:2] == ["--serve"]:
        serve(Path(sys.argv[2]), Path(sys.argv[3]) if len(sys.argv) == 4 else None)
    else:
        smoke(Path(sys.argv[2]) if sys.argv[1:2] == ["--cluster"] else None)
