"""The next round of the port of `src/features` to Rust (docs/rust-port.md, "Rounds").

A TypeScript file is ported when a Rust module under `core/features/src` begins with the line
//! Ported from `src/features/<path>.ts`
(several such lines when one module ports several files). A file is ready when every feature file it imports is
ported, or is ready in the same area this round. The ready files are grouped by area, and the areas into batches of
about `--lines` lines of TypeScript, an area never split, for one agent each.

    python scripts/port_rounds.py            # the batches of the next round
    python scripts/port_rounds.py --json     # the same, as JSON
"""

import argparse
import json
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
PORTED = re.compile(r"^//! Ported from `(src/features/[^`]+\.ts)`", re.MULTILINE)


CORE_ROOTS = ("src/main/", "src/runner/", "src/engines/", "src/storage/")


def graph() -> dict[str, set[str]]:
    """The feature files the core uses, and the feature files each imports, from dependency-cruiser. A file only the
    window reaches is not ported: the window keeps calling it in TypeScript (D76)."""
    out = subprocess.run(
        ["npx", "depcruise", "src", "--config", ".dependency-cruiser.cjs", "--output-type", "json"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    modules = json.loads(out)["modules"]
    imports = {m["source"]: [d["resolved"] for d in m["dependencies"]] for m in modules}
    used: set[str] = set()
    stack = [s for s in imports if s.startswith(CORE_ROOTS)]
    while stack:
        source = stack.pop()
        if source not in used:
            used.add(source)
            stack.extend(imports.get(source, []))
    return {
        m["source"]: {
            d["resolved"]
            for d in m["dependencies"]
            if d["resolved"].startswith("src/features/") and d["resolved"] != m["source"]
        }
        for m in modules
        if m["source"].startswith("src/features/") and m["source"].endswith(".ts") and m["source"] in used
    }


def ported() -> set[str]:
    """The TypeScript files a Rust module says it ports."""
    found: set[str] = set()
    for path in (ROOT / "core" / "features" / "src").rglob("*.rs"):
        found.update(PORTED.findall(path.read_text(encoding="utf-8")))
    return found


def area(path: str) -> str:
    parts = path.split("/")
    return parts[2] if len(parts) > 3 else "root"


def lines(path: str) -> int:
    return len((ROOT / path).read_text(encoding="utf-8").splitlines())


def ready(files: dict[str, set[str]], done: set[str]) -> set[str]:
    taken: set[str] = set()
    changed = True
    while changed:
        changed = False
        for path, deps in files.items():
            if path in done or path in taken:
                continue
            if all(d in done or d not in files or (d in taken and area(d) == area(path)) for d in deps):
                taken.add(path)
                changed = True
    if not taken:  # a cycle inside an area: take it whole
        taken = {
            p
            for p, deps in files.items()
            if p not in done and all(d in done or d not in files or area(d) == area(p) for d in deps)
        }
    return taken


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--lines", type=int, default=7000)
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    files = graph()
    done = ported() & files.keys()
    todo = ready(files, done)
    by_area: dict[str, list[str]] = {}
    for path in sorted(todo):
        by_area.setdefault(area(path), []).append(path)
    sizes = {a: sum(lines(p) for p in ps) for a, ps in by_area.items()}
    batches: list[dict] = []
    for name in sorted(by_area, key=lambda a: -sizes[a]):
        home = next((b for b in batches if b["lines"] + sizes[name] <= args.lines), None)
        if home is None:
            home = {"areas": [], "files": [], "lines": 0}
            batches.append(home)
        home["areas"].append(name)
        home["files"].extend(by_area[name])
        home["lines"] += sizes[name]
    if args.json:
        print(json.dumps({"ported": len(done), "total": len(files), "batches": batches}, indent=2))
    else:
        print(f"{len(done)} of {len(files)} feature files ported; next round: {len(todo)} files")
        for number, batch in enumerate(batches, 1):
            print(f"batch {number}: {', '.join(batch['areas'])} ({batch['lines']} lines, {len(batch['files'])} files)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
