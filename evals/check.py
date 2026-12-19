#!/usr/bin/env python3
"""Development only: prepares the tasks for a model and checks what it made.

  python3 -I evals/check.py prepare FOLDER [task ...]   a folder for each task
  python3 -I evals/check.py check FOLDER [task ...]     looks at FOLDER/<task>

The program has to be built before (cargo build), or ITERU names it. Nothing is
sent anywhere, and no model is started here.
"""
import json
import os
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROGRAM = os.environ.get("ITERU") or HERE.parent / "target" / "debug" / "iteru"
SVG = "{http://www.w3.org/2000/svg}"
MOST = 16 << 20


def run(*args):
    """What Iteru writes, or what it says is wrong."""
    done = subprocess.run([PROGRAM, *args], capture_output=True, timeout=120, text=True)
    if done.returncode:
        raise ValueError(done.stderr.strip())
    return done.stdout


def prepare(task, folder):
    folder.mkdir(parents=True, exist_ok=True)
    ask = (
        task["ask"]
        + "\n\nUse the program iteru. Leave the diagram as diagram.json (or as diagram.mmd in the"
        + " Mermaid notation) and draw it as result.svg, both in this folder.\n"
    )
    (folder / "task.txt").write_text(ask, encoding="utf-8")
    for file, text in task.get("give", {}).items():
        (folder / file).write_text(text + "\n", encoding="utf-8")


def small(path):
    if path.stat().st_size > MOST:
        raise ValueError(f"{path.name} is too large")
    return path.read_text(encoding="utf-8")


def entries(value, key):
    """How many entries all lists with this name have, wherever they stand."""
    if isinstance(value, list):
        return sum(entries(v, key) for v in value)
    if not isinstance(value, dict):
        return 0
    own = value.get(key)
    return (len(own) if isinstance(own, list) else 0) + sum(entries(v, key) for v in value.values())


def holds(value, key, wanted):
    if isinstance(value, list):
        return any(holds(v, key, wanted) for v in value)
    if not isinstance(value, dict):
        return False
    return value.get(key) == wanted or any(holds(v, key, wanted) for v in value.values())


def faults(task, folder):
    sources = [folder / n for n in ("diagram.json", "diagram.mmd") if (folder / n).is_file()]
    if len(sources) != 1:
        return [f"there are {len(sources)} files named diagram.json or diagram.mmd, not one"]
    result = folder / "result.svg"
    if not result.is_file():
        return ["there is no result.svg"]
    made = run("render", sources[0], "--format", "svg")
    diagram = json.loads(run("convert", sources[0]))
    out = []
    if small(result) != made:
        out.append("result.svg is not what Iteru draws from the diagram")
    if diagram["kind"] not in task["kinds"]:
        out.append(f"the diagram is a {diagram['kind']}, not {' or '.join(task['kinds'])}")
    lines = [" ".join("".join(t.itertext()).split()) for t in ET.fromstring(made).iter(SVG + "text")]
    text = " ".join(lines)
    for word in task.get("words", []):
        ways = word if isinstance(word, list) else [word]
        if not any(w in text for w in ways):
            out.append(f"the picture does not say {' or '.join(map(repr, ways))}")
    for key, wanted in task.get("least", {}).items():
        found = entries(diagram, key)
        if found < wanted:
            out.append(f"{key}: {found}, wanted are at least {wanted}")
    for key, wanted in task.get("holds", []):
        if not holds(diagram, key, wanted):
            out.append(f"nothing in the diagram has {key} {wanted!r}")
    return out


def main():
    if len(sys.argv) < 3 or sys.argv[1] not in ("prepare", "check"):
        sys.exit(__doc__)
    tasks = json.loads((HERE / "tasks.json").read_text(encoding="utf-8"))["tasks"]
    wanted = sys.argv[3:] or [t["id"] for t in tasks]
    unknown = set(wanted) - {t["id"] for t in tasks}
    if unknown:
        sys.exit(f"there is no task {', '.join(sorted(unknown))}")
    folder, good = Path(sys.argv[2]), 0
    for task in (t for t in tasks if t["id"] in wanted):
        place = folder / task["id"]
        if sys.argv[1] == "prepare":
            prepare(task, place)
            continue
        try:
            found = faults(task, place)
        except Exception as e:  # whatever is in the files, the next ones are looked at
            found = [f"the files cannot be used: {e}"]
        good += not found
        print(f"{'ok    ' if not found else 'FAILED'} {task['id']}")
        for fault in found:
            print(f"         {fault}")
    if sys.argv[1] == "check":
        print(f"{good} of {len(wanted)} tasks done")
        sys.exit(good != len(set(wanted)))


main()
