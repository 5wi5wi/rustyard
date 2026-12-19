"""Exits 0 when incumbents.toml only gains programs that a submitted app names
in `alternatives_to`, and 1 with the reason otherwise.

usage: incumbents-added.py <base incumbents.toml> <head incumbents.toml> <app.toml>...
"""

import sys
import tomllib


def load(path):
    with open(path, "rb") as f:
        return tomllib.load(f)


def by_id(doc, label):
    programs = doc.get("incumbent", [])
    ids = [p.get("id") for p in programs]
    duplicates = {i for i in ids if ids.count(i) > 1}
    if duplicates:
        raise ValueError(f"{label} lists {', '.join(sorted(map(str, duplicates)))} more than once")
    return {p.get("id"): p for p in programs}


def named_by(apps):
    names = set()
    for app in apps:
        for alternative in app.get("alternatives_to", []):
            names.add(alternative.get("name"))
    return names


def problems(base, head, apps):
    rest = lambda doc: {k: v for k, v in doc.items() if k != "incumbent"}
    if rest(base) != rest(head):
        return ["it changes more than the [[incumbent]] list"]
    before, after = by_id(base, "main"), by_id(head, "the pull request")
    found = []
    for id, program in before.items():
        if id not in after:
            found.append(f"it removes `{id}`")
        elif after[id] != program:
            found.append(f"it changes `{id}`")
    named = named_by(apps)
    for id in after.keys() - before.keys():
        if id not in named:
            found.append(f"it adds `{id}`, which no submitted app names in alternatives_to")
    return found


def main(base_path, head_path, *app_paths):
    try:
        found = problems(load(base_path), load(head_path), [load(p) for p in app_paths])
    except (OSError, ValueError, tomllib.TOMLDecodeError) as e:
        found = [str(e)]
    if found:
        print(f"incumbents.toml needs a maintainer: {'; '.join(found)}.")
        return 1
    print("incumbents.toml only adds programs the submitted apps replace.")
    return 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]) if len(sys.argv) >= 3 else 2)
