"""KM0 Studio scheduling bridge for the optional km0-runner package."""
import json
import sys


def schedule(payload):
    from km0_runner.handoff import RunTask
    from km0_runner.scheduler import order

    if set(payload) != {"version", "files", "tasks", "done"} or payload["version"] != 1:
        raise ValueError("unsupported protocol")
    tasks = payload["tasks"]
    if not 2 <= len(tasks) <= 4 or not 2 <= payload["files"] <= 8:
        raise ValueError("invalid plan size")
    indices = set(range(len(tasks)))
    done = set(payload["done"])
    if not done <= indices or len(done) != len(payload["done"]):
        raise ValueError("invalid completed tasks")
    nodes = []
    files = []
    for i, task in enumerate(tasks):
        if set(task) != {"files", "after"} or not task["files"]:
            raise ValueError("invalid task")
        if i in done and not set(task["after"]) <= done:
            raise ValueError("completed before prerequisites")
        files.extend(task["files"])
        nodes.append(RunTask(task_id=str(i), title=str(i), prompt="", predicted_tier=None,
                             depends_on=list(map(str, task["after"]))))
    if sorted(files) != list(range(payload["files"])):
        raise ValueError("incomplete or overlapping file partition")

    # Runner rejects unknown prerequisites and cycles. Its stable order breaks
    # ties among ready nodes with equally long remaining dependency chains.
    ordered = [int(task.task_id) for task in order(nodes)]
    depth = {}
    for i in reversed(ordered):
        depth[i] = 1 + max((depth[j] for j in depth if i in tasks[j]["after"]), default=0)
    ready = [i for i in ordered if i not in done and set(tasks[i]["after"]) <= done]
    ready.sort(key=lambda i: -depth[i])
    return {"version": 1, "ready": ready[:2]}


if __name__ == "__main__":
    print(json.dumps(schedule(json.load(sys.stdin))))
