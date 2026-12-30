"""Create a separate Preview 37 history snapshot. No in-place conversions."""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import tempfile


def export(source, destination):
    # Read all projects at one committed revision. Never copy triggers, cached
    # page spans, free pages, or executable schema from the input file.
    with tempfile.TemporaryDirectory(dir=destination.parent) as folder:
        scratch = Path(folder) / "snapshot.sqlite3"
        scratch.touch(mode=0o600)
        with closing(sqlite3.connect(source.resolve(strict=True).as_uri() + "?mode=ro", uri=True)) as db, \
                closing(sqlite3.connect(scratch)) as out:
            db.executescript("PRAGMA trusted_schema=OFF; BEGIN;")
            if db.execute("PRAGMA integrity_check").fetchone() != ("ok",):
                raise ValueError("Damaged input database")
            out.executescript("""
                CREATE TABLE projects(project BLOB PRIMARY KEY);
                CREATE TABLE history(project BLOB,id TEXT,revision INTEGER NOT NULL,body TEXT,
                                     PRIMARY KEY(project,id), UNIQUE(project,revision));
                BEGIN;
            """)
            out.executemany("INSERT INTO projects VALUES (?)", db.execute("SELECT project FROM projects"))
            copied = 0
            for project, thread, revision, body in db.execute("SELECT project,id,revision,body FROM history"):
                if body is not None:
                    chat = json.loads(body)
                    if chat["id"] != thread or not isinstance(chat["turns"], list):
                        raise ValueError("Invalid history row")
                    if not chat["turns"]:
                        count = chat.pop("offset")
                        chat.pop("title", None)
                        chat.pop("protected", None)
                        if not count:
                            raise ValueError("Empty conversation")
                        for pos, raw in db.execute(
                            "SELECT pos,body FROM history_turns WHERE project=? AND id=? ORDER BY pos",
                            (project, thread),
                        ):
                            turn = json.loads(raw)
                            if pos != len(chat["turns"]) or not isinstance(turn.get("id"), str):
                                raise ValueError("Invalid turn sequence")
                            chat["turns"].append(turn)
                        if len(chat["turns"]) != count:
                            raise ValueError("Incomplete conversation")
                        copied += count
                        body = json.dumps(chat, ensure_ascii=False, separators=(",", ":"))
                out.execute("INSERT INTO history VALUES (?,?,?,?)", (project, thread, revision, body))
            if db.execute("SELECT count(*) FROM history_turns").fetchone() != (copied,):
                raise ValueError("Unassociated turn records")
            out.commit()
            if out.execute("PRAGMA integrity_check").fetchone() != ("ok",):
                raise ValueError("Snapshot verification failed")
        # Atomic publication on a local filesystem, including NTFS. A racing
        # creator wins and an existing backup is never overwritten.
        os.link(scratch, destination)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    export(args.source, args.destination)
