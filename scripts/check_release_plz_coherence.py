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


def unpublishable_without_exclusion(
    root: pathlib.Path, members: list[str], per_package: dict[str, dict]
) -> list[str]:
    """Fail when a `publish = false` crate is still a release subject.

    `publish = false` alone does not stop release-plz: with `git_only` on it releases
    those anyway (Configuration docs: "Packages with publish = false in their
    Cargo.toml are also released (tagged)"), and it then dies with
    `cannot find package "<name>" in workspace` while resolving next versions inside
    its partial copy. That was the whole red window from 2026-11-26 to 2026-12-01
    (#3112), fixed by `release = false`, and nothing asserted it afterwards.
    """
    failures: list[str] = []
    for member in members:
        manifest = load(root / member / "Cargo.toml")["package"]
        if manifest.get("publish", None) is not False:
            continue
        entry = per_package.get(manifest["name"], {})
        if entry.get("release", True) is False:
            continue
        failures.append(
            f'{manifest["name"]}: `publish = false` but release-plz.toml does not set '
            f'`release = false`; with git_only on, release-plz still releases it and dies '
            f'with `cannot find package "{manifest["name"]}" in workspace` (#3112)'
        )
    return failures


def main(argv: list[str]) -> int:
    root = pathlib.Path(argv[1] if len(argv) > 1 else ".").resolve()
    config = load(root / "release-plz.toml")
    workspace = config.get("workspace", {})
    per_package = {entry["name"]: entry for entry in config.get("package", [])}
    members: list[str] = load(root / "Cargo.toml")["workspace"]["members"]

    # Independent of git_only and of any tag: this one is about the exclusion itself.
    failures = unpublishable_without_exclusion(root, members, per_package)
    if failures:
        for failure in failures:
            print(f"::error:: {failure}")
        print(f"FAIL: {len(failures)} publishable-exclusion incoherence(s) in release-plz.toml")
        return 1

    if not workspace.get("git_only", False):
        print("OK: git_only is off, the tag lookup does not happen")
        return 0

    shared = workspace.get("git_tag_name", SHARED_TAG_DEFAULT)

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
