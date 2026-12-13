#!/usr/bin/env python3
"""Fail when a workspace member would make release-plz resolve a tag it cannot find.

`release-plz` resolves each package's tag against the *released* tree: with the shared
`v{{ version }}` tag name it reconstructs the workspace at the last `v*` tag and looks the
package up there. A package that joined the workspace after that tag is absent from the
reconstructed tree, and the run dies in `workspace_package` before `release = false` is
ever consulted (#3222).

The two ways out are a per-package `git_tag_name` (the package then has no tag to find and
is treated as an initial release) or a tag that already contains the package. This guard
accepts either and otherwise fails closed: the ancestry half alone is relaxed
for pull requests targeting a `release/*` or `support/*` line (see the option
below), while every other event stays strict.

#3287 widened the lookup this guard must mirror. Release-plz resolves, per package,
the HIGHEST tag matching that package's template — ancestry-blind. Two shapes the
old reachable-only check (`git describe`, shared template only) never saw:

  * a per-package tag (`webfang_sandbox_wrapper-v0.1.0`) placed on a commit that
    predates the crate: the package IS looked up, in a tree that lacks it, and the
    run dies with `cannot find package "<name>" in workspace` (measured byte-for-byte
    against the 55 red runs);
  * a stray higher shared tag (`v99.0.0`) on a commit that is not an ancestor of
    HEAD: every package reads "already up to date" and no bump is proposed — a
    silent freeze instead of an error.

So per member this guard resolves the same highest matching tag and asserts both
halves of release-plz's precondition: the tag is an ancestor of HEAD, and its tree
contains the member's Cargo.toml. No matching tag still means initial release.

An explicit `--allow-non-ancestor-tag` option relaxes only the ancestry half:
the workflow enables it solely for pull requests targeting a `release/*` or
`support/*` line, whose base legitimately lacks the highest tag resolved on
`main`. The member-manifest half and the unreadable-tag-list failure stay
strict in that mode, and each relaxed check is reported as a NOTE.
"""

from __future__ import annotations

import pathlib
import re
import subprocess
import sys
import tomllib

SHARED_TAG_DEFAULT = "v{{ version }}"
_VERSION_PLACEHOLDER = re.compile(r"\{\{\s*version\s*\}\}")
_VERSION_CAPTURE = r"([0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?)"


def version_key(version: str) -> tuple:
    """Ordering key mirroring release-plz's highest-tag pick: numeric core
    first, a bare release above any prerelease of the same core."""
    core, _, prerelease = version.partition("-")
    parts = tuple(int(p) for p in core.split("."))
    return (parts, 0 if prerelease else 1, prerelease)


def tag_pattern(template: str) -> re.Pattern[str] | None:
    """Compile a `git_tag_name` template to a full-match tag pattern.

    Returns None for a template without `{{ version }}`: a fixed tag name
    cannot be derived from the workspace version, so there is no per-package
    resolution to mirror (the pre-existing behaviour).
    """
    if not _VERSION_PLACEHOLDER.search(template):
        return None
    source = ""
    pos = 0
    for m in _VERSION_PLACEHOLDER.finditer(template):
        source += re.escape(template[pos:m.start()]) + _VERSION_CAPTURE
        pos = m.end()
    source += re.escape(template[pos:])
    return re.compile(rf"^{source}$")


def resolved_tag(root: pathlib.Path, tags: list[str], template: str) -> str | None:
    """The tag release-plz resolves for a template: highest version wins."""
    pattern = tag_pattern(template)
    if pattern is None:
        return None
    best: tuple[tuple, str] | None = None
    for tag in tags:
        m = pattern.match(tag)
        if m is None:
            continue
        key = version_key(m.group(1))
        if best is None or key > best[0]:
            best = (key, tag)
    return best[1] if best else None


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
    args = argv[1:]
    relax_non_ancestor = "--allow-non-ancestor-tag" in args
    positional = [arg for arg in args if arg != "--allow-non-ancestor-tag"]
    root = pathlib.Path(positional[0] if positional else ".").resolve()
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

    listed = run(root, "git", "tag", "-l")
    if listed.returncode != 0:
        # An unreadable tag list is not "no tags": reporting initial-release
        # green over a broken list is the empty-list lie this repo bans
        # elsewhere (release-plz-tags.sh exit 6).
        print(f"::error:: `git tag -l` failed ({listed.stderr.strip()}); refusing to "
              f"call every package an initial release over an unreadable tag list (#3287)")
        print("FAIL: tag list unreadable")
        return 1
    tags = [t for t in listed.stdout.splitlines() if t.strip()]
    if not tags:
        print("OK: no tags yet, every package is an initial release")
        return 0

    failures: list[str] = []
    resolved_names: list[str] = []
    for member in members:
        name = load(root / member / "Cargo.toml")["package"]["name"]
        entry = per_package.get(name, {})
        template = entry.get("git_tag_name", shared)
        tag = resolved_tag(root, tags, template)
        if tag is None:
            continue  # initial release for this package: no tag to resolve
        resolved_names.append(tag)
        ancestor = run(root, "git", "merge-base", "--is-ancestor", tag, "HEAD")
        if ancestor.returncode == 1:
            if relax_non_ancestor:
                print(
                    f"NOTE: {name}: skipping the tag-ancestry check for {tag} "
                    f"(not an ancestor of HEAD) under --allow-non-ancestor-tag; "
                    f"the member-manifest check still applies"
                )
            else:
                failures.append(
                    f'{name}: the tag release-plz resolves for it ({tag}, template '
                    f'{template!r}) is not an ancestor of HEAD; a stray higher tag '
                    f'silently freezes the release pipeline instead of failing (#3287)'
                )
                continue
        elif ancestor.returncode != 0:
            failures.append(
                f'{name}: cannot prove {tag} is an ancestor of HEAD '
                f'({ancestor.stderr.strip()}); failing closed (#3287)'
            )
            continue
        present = run(root, "git", "cat-file", "-e", f"{tag}:{member}/Cargo.toml")
        if present.returncode != 0:
            failures.append(
                f'{name}: {tag} points at a tree without {member}/Cargo.toml; '
                f'release-plz checks out that tree and dies with '
                f'`cannot find package "{name}" in workspace` (#3287)'
            )

    for failure in failures:
        print(f"::error:: {failure}")
    if failures:
        print(f"FAIL: {len(failures)} incoherent package(s) under release-plz.toml")
        return 1
    seen = ", ".join(sorted(set(resolved_names))) or "none"
    print(f"OK: every workspace member is coherent with release-plz.toml (resolved tags: {seen})")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
