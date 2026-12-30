#!/usr/bin/python3
"""Offline fixture for workflow.rs, installed in a temporary PATH only."""

import json
import sys
from pathlib import Path

prompt = sys.stdin.read()
data = json.loads(prompt.rsplit("Input: ", 1)[1])
model = sys.argv[sys.argv.index("--model") + 1]
if Path(sys.argv[0]).name == "codex":
    assert model == "planner" and "read-only" in sys.argv and "excluded" not in prompt
    if data.get("question", "").endswith("fixture fail"):
        print("invalid plan")
    elif prompt.startswith("Replan only"):
        assert data["tasks"][0]["completed_summary"] == "updated"
        assert data["tasks"][1]["completed_summary"] is None
        print('[{"index":1,"profile":"dev","focus":"revised second","after":[0]}]')
    elif prompt.startswith("Plan only") and data["request"] == "batch":
        print('[{"profile":"dev","focus":"first","files":[0],"after":[]},{"profile":"dev","focus":"second","files":[1],"after":[0]}]')
    elif prompt.startswith("Plan only"):
        if data["request"] == "again":
            dev = next(p for p in data["profiles"] if p["profile"]["id"] == "dev")
            assert dev["project_feedback"][0]["kind"] == "edit"
            assert dev["project_feedback"][0]["samples"] == 1
        print('{"profile":"dev","reason":"small edit"}')
    elif "diff" in data:
        print("accept" if "+value = 42" in data["diff"][0]["diff"] else "reject")
    elif "drafts" in data:
        assert data["drafts"][0]["draft"] == "analysis"
        print("reviewed answer")
    else:
        print('{"action":"delegate","kind":"code","profile":"dev","reason":"inspect"}')
else:
    assert model == "worker"
    if "failed_test" in data:
        assert "acceptEdits" in sys.argv and not Path(".git").exists()
        if data["request"].startswith("{"):
            assignment = json.loads(data["request"])
            marker = Path.home() / "completed-first"
            if assignment["assignment"] == "first":
                assert not marker.exists()
                marker.touch()
            else:
                assert assignment["untrusted_upstream_summaries"] == ["updated"]
                if not (Path.home() / "resume-ok").exists():
                    sys.exit(2)
                assert assignment["assignment"] == "revised second"
        if data["failed_test"]:
            assert "AssertionError" in data["failed_test"]["output"]
        Path(data["files"][0]).write_text(
            "value = 42\n" if data["failed_test"] else "value = 1\n"
        )
        if data["operation"] == "mixed":
            assert data["files"] == ["calc.py", "helper.py"]
            assert Path("helper.py").read_text() == ""
            Path("helper.py").write_text("value = 2\n")
        print("updated")
    else:
        print("analysis")
