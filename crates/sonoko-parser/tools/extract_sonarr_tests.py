#!/usr/bin/env python3
"""Turns Sonarr's NUnit parser fixtures into JSON test vectors for sonoko-parser.

Usage: extract_sonarr_tests.py <folder with Sonarr's *Fixture.cs files> <output folder>

Each [TestCase(...)] becomes {"method": <test method>, "args": [...]} with C# literals turned into JSON: strings,
numbers, booleans, null, arrays (new[] { ... }), and enum members ("Quality.SDTV" stays a string). Named arguments
such as Ignore = "..." are kept under "named". The test methods' assertions are mirrored by hand in
crates/sonoko-parser/tests/sonarr.rs.
"""
import json
import pathlib
import re
import sys


def parse_args(text):
    """Parses a C# argument list into Python values."""
    i, n = 0, len(text)
    values, named = [], {}

    def skip_ws():
        nonlocal i
        while i < n and text[i] in " \t\r\n":
            i += 1

    def parse_value():
        nonlocal i
        skip_ws()
        if text.startswith('@"', i):
            i += 2
            out = []
            while True:
                if text[i] == '"':
                    if i + 1 < n and text[i + 1] == '"':
                        out.append('"')
                        i += 2
                        continue
                    i += 1
                    return "".join(out)
                out.append(text[i])
                i += 1
        if text[i] == '"':
            i += 1
            out = []
            while text[i] != '"':
                if text[i] == "\\":
                    nxt = text[i + 1]
                    if nxt == "u":
                        out.append(chr(int(text[i + 2:i + 6], 16)))
                        i += 6
                        continue
                    out.append({"n": "\n", "t": "\t", "r": "\r", "0": "\0"}.get(nxt, nxt))
                    i += 2
                    continue
                out.append(text[i])
                i += 1
            i += 1
            return "".join(out)
        if text[i] == "'":
            ch = text[i + 1]
            i += 3
            return ch
        array = re.compile(r"new\s*(?:[A-Za-z_][\w.]*\s*)?\[\]\s*\{").match(text, i)
        if array:
            i = array.end()
            items = []
            while True:
                skip_ws()
                if text[i] == "}":
                    i += 1
                    return items
                items.append(parse_value())
                skip_ws()
                if text[i] == ",":
                    i += 1
        m = re.compile(r"-?\d+(?:\.\d+)?[mdfMDF]?").match(text, i)
        if m:
            i = m.end()
            raw = m.group(0).rstrip("mdfMDF")
            return float(raw) if "." in raw else int(raw)
        m = re.compile(r"[A-Za-z_][A-Za-z0-9_.]*").match(text, i)
        if m:
            i = m.end()
            word = m.group(0)
            return {"true": True, "false": False, "null": None}.get(word, word)
        raise ValueError(f"cannot read {text[i:i + 40]!r}")

    while True:
        skip_ws()
        if i >= n:
            break
        m = re.compile(r"([A-Za-z]+)\s*=(?!=)").match(text, i)
        if m:
            i = m.end()
            named[m.group(1)] = parse_value()
        else:
            values.append(parse_value())
        skip_ws()
        if i < n and text[i] == ",":
            i += 1
    return values, named


def balanced(text, start):
    """The text between the parenthesis at `start` and its match, skipping strings."""
    depth, i = 0, start
    while i < len(text):
        c = text[i]
        if c == '"':
            verbatim = text[i - 1] == "@"
            i += 1
            while True:
                if verbatim and text[i] == '"' and text[i + 1:i + 2] == '"':
                    i += 2
                    continue
                if not verbatim and text[i] == "\\":
                    i += 2
                    continue
                if text[i] == '"':
                    break
                i += 1
        elif c == "(":
            depth += 1
        elif c == ")":
            depth -= 1
            if depth == 0:
                return text[start + 1:i], i
        i += 1
    raise ValueError("unbalanced")


SKIPPED = {}


def extract(path):
    text = path.read_text(encoding="utf-8-sig")
    # Cases Sonarr has commented out are not tests.
    text = "\n".join("" if line.lstrip().startswith("//") else line for line in text.splitlines())
    cases, pending = [], []
    pos = 0
    pattern = re.compile(r"\[TestCase\(|public void (\w+)\(")
    while True:
        m = pattern.search(text, pos)
        if not m:
            break
        if m.group(0).startswith("[TestCase"):
            inner, end = balanced(text, m.end() - 1)
            try:
                pending.append(parse_args(inner))
            except (ValueError, IndexError):
                # A C# expression this reader does not evaluate: the case is left out and counted.
                SKIPPED[path.stem] = SKIPPED.get(path.stem, 0) + 1
            pos = end
        else:
            for values, named in pending:
                case = {"method": m.group(1), "args": values}
                if named:
                    case["named"] = named
                cases.append(case)
            pending = []
            pos = m.end()
    return cases


def main():
    source, out = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    total = 0
    for path in sorted(source.glob("*Fixture.cs")):
        cases = extract(path)
        if not cases:
            continue
        total += len(cases)
        (out / f"{path.stem}.json").write_text(json.dumps(cases, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
        print(f"{path.stem}: {len(cases)}" + (f" ({SKIPPED[path.stem]} left out)" if path.stem in SKIPPED else ""))
    print(f"total: {total}")


if __name__ == "__main__":
    main()
