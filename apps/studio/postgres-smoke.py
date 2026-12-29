"""Disposable PostgreSQL + pgvector integration. Never use an existing DSN."""
import os
from pathlib import Path
import secrets
import shutil
import socket
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent


def main(source):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        env = {"HOME": folder, "TMPDIR": folder, "PATH": os.environ["PATH"], "LC_ALL": "C.UTF-8"}
        if "LD_LIBRARY_PATH" in os.environ:
            env["LD_LIBRARY_PATH"] = os.environ["LD_LIBRARY_PATH"]
        password = secrets.token_hex(24)
        pw = root / "password"
        pw.write_text(password + "\n")
        data = root / "cluster"
        subprocess.run(["initdb", "-D", data, "-U", "studio", "-A", "scram-sha-256",
                        "--pwfile", pw, "--no-instructions"], check=True, env=env)
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        options = f"-h 127.0.0.1 -p {port} -k {folder} -c shared_buffers=16MB"

        def control(*args):
            subprocess.run(["pg_ctl", "-D", data, "-l", root / "postgres.log", "-w", *args],
                           env=env, check=True, timeout=75)

        control("start", "-o", options)
        try:
            dsn = f"postgresql://studio:{password}@127.0.0.1:{port}/postgres"
            shutil.copytree(source / "alembic", root / "alembic")
            shutil.copyfile(source / "alembic.ini", root / "alembic.ini")
            subprocess.run([sys.executable, "-I", "-B", "-m", "alembic", "upgrade", "head"],
                           cwd=root, env=dict(env, TERRACEMEM_DATABASE_URL=dsn,
                                              TERRACEMEM_LEXICAL_BACKEND="native"), check=True)
            (root / "dsn").write_text(dsn)
            proc = subprocess.Popen([sys.executable, "-B", HERE / "companions-smoke.py",
                                     "--cluster", root])
            try:
                deadline = time.monotonic() + 300
                restarted = False
                while proc.poll() is None:
                    if not restarted and (root / "offline").exists():
                        control("restart", "-m", "immediate", "-o", options)
                        restarted = True
                        (root / "online").touch()
                    if time.monotonic() > deadline:
                        raise TimeoutError("Studio integration timed out")
                    time.sleep(0.1)
                if proc.returncode or not restarted:
                    raise RuntimeError("PostgreSQL recovery workflow incomplete")
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    proc.wait(timeout=15)
        finally:
            control("stop", "-m", "fast")
        print("Verified TerraceMem persistence after service replacement and PostgreSQL crash recovery")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
