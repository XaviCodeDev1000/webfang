#!/usr/bin/env python3
"""Fail when a workspace member would make release-plz resolve a tag it cannot find.

`release-plz` resolves each package's tag against the *released* tree: with the shared
`v{{ version }}` tag name it reconstructs the workspace at the last `v*` tag and looks the
package up there. A package that joined the workspace after that tag is absent from the
reconstructed tree, and the run dies in `workspace_package` before `release = false` is
ever consulted (#3222).

The two ways out are a per-package `git_tag_name` (the package then has no tag to find and
is treated as an initial release) or a tag that already contains the package. This guard
accepts either and fails closed otherwise.
"""

from __future__ import annotations

import pathlib
import subprocess
import sys
import tomllib

SHARED_TAG_DEFAULT = "v{{ version }}"


def run(root: pathlib.Path, *args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(args, cwd=root, capture_output=True, text=True, check=False)


def load(path: pathlib.Path) -> dict:
    with path.open("rb") as handle:
        return tomllib.load(handle)


def main(argv: list[str]) -> int:
    root = pathlib.Path(argv[1] if len(argv) > 1 else ".").resolve()
    config = load(root / "release-plz.toml")
    workspace = config.get("workspace", {})
    if not workspace.get("git_only", False):
        print("OK: git_only is off, the tag lookup does not happen")
        return 0

    shared = workspace.get("git_tag_name", SHARED_TAG_DEFAULT)
    per_package = {entry["name"]: entry for entry in config.get("package", [])}
    members: list[str] = load(root / "Cargo.toml")["workspace"]["members"]

    tag = run(root, "git", "describe", "--tags", "--abbrev=0", "--match", "v*")
    if tag.returncode != 0:
        print(f"OK: no v* tag yet, every package is an initial release ({tag.stderr.strip()})")
        return 0
    tag = tag.stdout.strip()

    failures: list[str] = []
    for member in members:
        name = load(root / member / "Cargo.toml")["package"]["name"]
        entry = per_package.get(name, {})
        template = entry.get("git_tag_name", shared)
        if "{{ version }}" not in template:
            continue  # a fixed tag cannot be derived here; nothing to verify
        if template != shared:
            continue  # own tag name: the lookup finds nothing, package is an initial release
        present = run(root, "git", "ls-tree", "-d", tag, member).stdout.strip()
        if not present:
            failures.append(
                f'{name}: workspace member absent from {tag} and using the shared tag '
                f'template {template!r}; give it its own git_tag_name or release it in a newer tag'
            )

    for failure in failures:
        print(f"::error:: {failure}")
    if failures:
        print(f"FAIL: {len(failures)} incoherent package(s) under release-plz.toml")
        return 1
    print(f"OK: every workspace member is coherent with release-plz.toml (tag {tag})")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
