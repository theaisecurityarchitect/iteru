#!/usr/bin/env python3
"""Development only: prepares the tasks for a model and checks what it made.

  python3 -I evals/check.py prepare FOLDER [task ...]   a folder for each task
  python3 -I evals/check.py check FOLDER [task ...]     looks at FOLDER/<task>
  python3 -I evals/check.py selftest                    whether it tells right from wrong

The program has to be built before (cargo build), or ITERU names it. Nothing is
sent anywhere, and no model is started here.
"""
import json
import os
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROGRAM = os.environ.get("ITERU") or HERE.parent / "target" / "debug" / "iteru"
SVG = "{http://www.w3.org/2000/svg}"
MOST = 16 << 20


# How a picture may be drawn besides the usual way.
OPTIONS = (["--transparent"], ["--links"], ["--transparent", "--links"])


def run(*args, given=None):
    """What Iteru writes, or what it says is wrong."""
    done = subprocess.run([PROGRAM, *args], input=given, capture_output=True, timeout=120, encoding="utf-8")
    if done.returncode:
        raise ValueError(done.stderr.strip())
    return done.stdout


def prepare(task, folder):
    folder.mkdir(parents=True, exist_ok=True)
    ask = (
        task["ask"]
        + "\n\nUse the program iteru. Leave the diagram in one file, either diagram.json or"
        + " diagram.mmd in the Mermaid notation, not both, and draw it as result.svg, both in"
        + " this folder.\n"
    )
    (folder / "task.txt").write_text(ask, encoding="utf-8")
    for file, text in task.get("give", {}).items():
        (folder / file).write_text(text + "\n", encoding="utf-8")


def small(path):
    if path.is_symlink():
        raise ValueError(f"{path.name} is not a file of its own")
    if path.stat().st_size > MOST:
        raise ValueError(f"{path.name} is too large")
    return path.read_text(encoding="utf-8")


def low(text):
    return " ".join(str(text or "").split()).casefold()


class Graph:
    """Things and the arrows between them, whatever the kind of diagram."""

    def __init__(self, diagram):
        self.names, self.arrows, self.frames, self.things = {}, [], {}, {}
        groups = {}
        for key in ("nodes", "states", "services", "junctions", "elements", "participants"):
            for n in diagram.get(key) or []:
                self.names[n["id"]] = low(n.get("label") or n["id"])
                self.things[n["id"]] = n
        for key in ("subgraphs", "groups", "boundaries", "states"):
            for g in diagram.get(key) or []:
                for member in g.get("members") or []:
                    groups[member] = g["id"]
                self.names.setdefault(g["id"], low(g.get("label") or g["id"]))
        for member in groups:
            at, seen = member, []
            while at in groups and groups[at] not in seen:
                at = groups[at]
                seen.append(at)
            self.frames[member] = set(seen)
        for key in ("edges", "transitions", "relations"):
            for e in diagram.get(key) or []:
                start, end = e.get("arrow_start", "none"), e.get("arrow_end", "arrow")
                if end != "none" or start == "none":
                    self.arrows.append((e["from"], e["to"], low(e.get("label"))))
                if start != "none" or e.get("both_ways"):
                    self.arrows.append((e["to"], e["from"], low(e.get("label"))))

    def find(self, word):
        return {i for i, n in self.names.items() if low(word) in n and i not in self.frames.values()}

    def reach(self, start):
        seen, look = set(start), list(start)
        while look:
            at = look.pop()
            for a, b, _ in self.arrows:
                if a == at and b not in seen:
                    seen.add(b)
                    look.append(b)
        return seen

    def direct(self, a, b):
        a, b = self.find(a), self.find(b)
        return any(x in a and y in b for x, y, _ in self.arrows)


def order(diagram, _):
    g = Graph(diagram)
    question, ship, refund = g.find("in stock?"), g.find("ship"), g.find("refund")
    if not (question and ship and refund):
        yield "there is no step for each of the question, Ship and Refund"
        return
    for words, right, wrong in ((("yes", "in stock"), ship, refund), (("no", "not in stock", "out of stock"), refund, ship)):
        ways = {b for a, b, t in g.arrows if a in question and (t in words or t.split(",")[0] in words)}
        if not ways:
            yield f"no arrow with {words[0]!r} leaves the question"
        elif not g.reach(ways) & right or g.reach(ways) & wrong:
            yield f"{words[0]!r} does not lead to the right end"
    if not any(b in question for _, b, _ in g.arrows):
        yield "nothing leads to the question"


def login(diagram, _):
    names = {p["id"]: low(p.get("label") or p["id"]) for p in diagram.get("participants") or []}
    sent = []

    def walk(events, around):
        for n, e in enumerate(events):
            if e["type"] == "message":
                ends = [names.get(e[k], low(e[k])) for k in ("from", "to")]
                sent.append((*ends, low(e.get("text")), around))
            for k, part in enumerate(e.get("sections") or []):
                walk(part.get("events") or [], (*around, (n, k, low(part.get("label")))))

    walk(diagram.get("events") or [], ())
    bad = ("error", "wrong", "fail", "invalid", "denied", "reject", "incorrect", "401", "403", "unauth")

    def at(a, b, test=lambda m: True):
        return [i for i, m in enumerate(sent) if a in m[0] and b in m[1] and test(m)]

    ask, look = at("browser", "server"), at("server", "database")
    token = at("server", "browser", lambda m: "token" in m[2] and not any(w in m[2] for w in bad))
    if not (ask and look and token and ask[0] < look[0] < token[-1]):
        yield "the messages do not go from Browser to Server, to Database and back with the token in this order"
        return
    ways = {sent[i][3] for i in token}
    said = at("server", "browser", lambda m: any(w in m[2] or any(w in s[2] for s in m[3]) for w in bad))
    if not [i for i in said if i not in token and sent[i][3] and sent[i][3] not in ways]:
        yield "the error is not shown as what happens instead"


def umsatz(diagram, text):
    slices = diagram.get("slices") or []
    total = sum(s["value"] for s in slices) or 1
    if len(slices) != 3:
        yield f"there are {len(slices)} slices, not 3"
    for name, share in (("süd", 45), ("nord", 35), ("west", 20)):
        values = [s["value"] for s in slices if name in low(s["label"])]
        if len(values) != 1 or abs(values[0] / total * 100 - share) > 0.01:
            yield f"{name} does not have {share} percent"
        if str(share) not in text:
            yield f"the picture does not say {share}"


def plan(diagram, _):
    tasks = [t for s in diagram.get("sections") or [] for t in s.get("tasks") or []]
    first = [t for t in tasks if "concept" in low(t["label"])]
    if not first or not str(first[0].get("start", "")).startswith("2027-01-04"):
        yield "Concept does not start on 2027-01-04"
        return
    # Dates can be written in many ways, so the bars are measured, beside one
    # of exactly two weeks.
    ruler = {"label": "ruler", "id": "ruler-of-the-check", "start": "2027-01-04", "end": "2027-01-18"}
    measured = {**diagram, "sections": [*diagram["sections"], {"label": "check", "tasks": [ruler]}]}
    scene = json.loads(run("render", "-", "--format", "scene", given=json.dumps(measured)))
    bars = {}

    def walk(items):
        for g in (i for i in items if i["type"] == "group"):
            if g.get("role") == "node" and g["items"] and g["items"][0]["type"] == "shape":
                geom = g["items"][0]["geom"]
                if geom["kind"] == "rect":
                    bars[g.get("id")] = (geom["x"], geom["x"] + geom["width"])
                elif geom["kind"] == "polygon":
                    xs = [p[0] for p in geom["points"]]
                    bars[g.get("id")] = ((min(xs) + max(xs)) / 2,) * 2
            walk(g["items"])

    walk(scene["items"])
    start, end = bars[ruler["id"]]
    week = (end - start) / 2
    # In weeks from the start. Whether weekends count is left open.
    for name, begin, until in (("concept", 0, 2), ("build", 2, 8), ("test", 8, 10), ("launch", 10, 10)):
        found = [t for t in tasks if name in low(t["label"])]
        bar = bars.get(found[0].get("id") or found[0]["label"]) if found else None
        if not bar:
            yield f"there is no {name}"
        elif abs((bar[0] - start) / week - begin) > 0.5 or abs((bar[1] - start) / week - until) > 0.5:
            yield f"{name} goes from week {(bar[0] - start) / week:.1f} to {(bar[1] - start) / week:.1f}, not {begin} to {until}"
    if not any(t.get("milestone") and "launch" in low(t["label"]) for t in tasks):
        yield "Launch is not a milestone"


def shop(diagram, _):
    entities = {}
    for e in diagram.get("entities") or []:
        entities[low(e.get("label") or e["id"]).removesuffix("s")] = e
    if not {"customer", "order", "product"} <= set(entities):
        yield "there are not the tables CUSTOMER, ORDER and PRODUCT"
        return
    for name in ("customer", "order", "product"):
        columns = entities[name].get("attributes") or []
        if len(columns) < 2:
            yield f"{name} has {len(columns)} columns"
        if not any("PK" in (c.get("keys") or []) for c in columns):
            yield f"{name} has no key"
    ends = []
    for r in diagram.get("relationships") or []:
        a, b = (r["from"], r["from_cardinality"]), (r["to"], r["to_cardinality"])
        ends += [(a, b), (b, a)]
    ids = {n: entities[n]["id"] for n in ("customer", "order", "product")}

    def many(a, b):
        """Whether one of a has many of b."""
        return any(x[0] == a and y[0] == b and "more" in y[1] for x, y in ends)

    def one(a, b):
        """Whether one of b belongs to one of a."""
        return any(x[0] == a and y[0] == b and "more" not in x[1] for x, y in ends)

    if not (many(ids["customer"], ids["order"]) and one(ids["customer"], ids["order"])):
        yield "one customer does not have many orders"
    between = [e["id"] for e in entities.values() if e["id"] not in ids.values()]
    if not many(ids["order"], ids["product"]) and not any(
        many(ids["order"], x) and many(ids["product"], x) for x in between
    ):
        yield "one order does not have many products"


def vertrag(diagram, _):
    g = Graph(diagram)
    for a, b in (("Entwurf", "Geprüft"), ("Geprüft", "Unterschrieben"), ("Geprüft", "Entwurf")):
        if not g.direct(a, b):
            yield f"nothing leads from {a} to {b}"
    for a, b in (("Entwurf", "Unterschrieben"), ("Unterschrieben", "Entwurf"), ("Unterschrieben", "Geprüft")):
        if g.direct(a, b):
            yield f"an arrow leads from {a} to {b}"
    starts = {i for i, n in g.things.items() if n.get("kind") == "start"}
    if any(a in starts and b not in g.find("Entwurf") for a, b, _ in g.arrows):
        yield "it does not start with Entwurf"


def cloud(diagram, _):
    g = Graph(diagram)
    if not g.direct("web", "api"):
        yield "nothing leads from Web to API"
    if not g.direct("api", "database"):
        yield "nothing leads from API to Database"
    if g.direct("web", "database"):
        yield "Web reaches the Database by itself"
    outside = set().union(*(g.frames.get(i, set()) for i in g.find("web")))
    if not any(
        (g.frames.get(a, set()) & g.frames.get(d, set())) - outside for a in g.find("api") for d in g.find("database")
    ):
        yield "API and Database do not stand in a frame without Web"


def mend(diagram, _):
    nodes = {low(n.get("label") or n["id"]): n for n in diagram.get("nodes") or []}
    g = Graph(diagram)
    if set(nodes) != {"start", "end"}:
        yield f"there are other nodes than Start and End: {', '.join(sorted(nodes))}"
    elif {(a, b) for a, b, _ in g.arrows} != {(nodes["start"]["id"], nodes["end"]["id"])}:
        yield "it does not lead from Start to End"
    elif nodes["start"].get("shape") != "stadium":
        yield "Start lost the shape that was meant"


RULES = {f.__name__: f for f in (order, login, umsatz, plan, shop, vertrag, cloud, mend)}


def faults(task, folder):
    sources = [folder / n for n in ("diagram.json", "diagram.mmd") if (folder / n).is_file()]
    if len(sources) != 1:
        return [f"there are {len(sources)} files named diagram.json or diagram.mmd, not one"]
    result = folder / "result.svg"
    if not result.is_file():
        return ["there is no result.svg"]
    source, svg = small(sources[0]), small(result)
    made = run("render", "-", "--format", "svg", given=source)
    ways = [made, *(run("render", "-", "--format", "svg", *o, given=source) for o in OPTIONS)]
    diagram = json.loads(run("convert", "-", given=source))
    out = []
    if svg.strip() not in [w.strip() for w in ways]:
        out.append("result.svg is not what this build of Iteru draws from the diagram")
    if diagram["kind"] not in task["kinds"]:
        return [*out, f"the diagram is a {diagram['kind']}, not {' or '.join(task['kinds'])}"]
    lines = [" ".join("".join(t.itertext()).split()) for t in ET.fromstring(made).iter(SVG + "text")]
    text = " ".join(lines)
    for word in task.get("words", []):
        if low(word) not in low(text):
            out.append(f"the picture does not say {word!r}")
    return out + list(RULES[task["id"]](diagram, text))


def look(task, folder):
    try:
        return faults(task, folder)
    except Exception as e:  # whatever is in the files, the next ones are looked at
        return [f"the files cannot be used: {type(e).__name__} {e}"]


def selftest(tasks):
    """Right answers have to pass and wrong ones have to fail."""
    wrong = 0
    for task in tasks:
        for file in sorted((HERE / "answers").glob(f"{task['id']}-*")):
            good = file.stem.split("-")[1].startswith("good")
            with tempfile.TemporaryDirectory() as place:
                source = Path(place) / f"diagram{file.suffix}"
                source.write_bytes(file.read_bytes())
                (Path(place) / "result.svg").write_text(run("render", str(source), "--format", "svg"), encoding="utf-8")
                found = look(task, Path(place))
            if good == bool(found):
                wrong += 1
                print(f"WRONG  {file.name}: {found or 'was let through'}")
            else:
                print(f"ok     {file.name}{': ' + found[0] if found else ''}")
    sys.exit(wrong != 0)


def main():
    tasks = json.loads((HERE / "tasks.json").read_text(encoding="utf-8"))["tasks"]
    if sys.argv[1:] == ["selftest"]:
        selftest(tasks)
    if len(sys.argv) < 3 or sys.argv[1] not in ("prepare", "check"):
        sys.exit(__doc__)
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
        found = look(task, place)
        good += not found
        print(f"{'ok    ' if not found else 'FAILED'} {task['id']}")
        for fault in found:
            print(f"         {fault}")
    if sys.argv[1] == "check":
        print(f"{good} of {len(wanted)} tasks done")
        sys.exit(good != len(set(wanted)))


main()
