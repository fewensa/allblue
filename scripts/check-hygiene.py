#!/usr/bin/env python3
"""Check tracked files and the resolved Rust workspace against project rules."""

import argparse
import ast
import json
import os
from pathlib import Path
import re
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
SAFE_CRATES = {"allblue", "allblue-core", "allblue-hid", "allblue-hwsim", "allblue-open"}
RUNTIME_FREE = {
    "allblue", "allblue-core", "allblue-ffi", "allblue-hid", "allblue-hid-ffi", "allblue-net", "allblue-open", "allblue-wasm",
}
SOURCE_SUFFIXES = set(
    ".rs .py .pyi .js .jsx .cjs .mjs .ts .tsx .zig .c .h .cc .hh .cpp .hpp "
    ".m .mm .go .java .kt .kts .swift .dart .cs .rb .sh .bash .ps1".split()
)
ATTRIBUTION = re.compile(
    r"^\s*(?:(?:[/#*;>-]+|<!--)\s*)?"
    r"(?:(?:co-authored-by|generated[- ]by|assisted-by)\s*:|generated[- ]with\b)",
    re.IGNORECASE | re.MULTILINE,
)
CJK = re.compile(r"[\u3400-\u9fff\uf900-\ufaff]")
NAME = r"[A-Za-z_]\w*"
STRING = r'''(?:"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')'''
# Keep quoted comment markers intact while removing comments.
LEXEMES = re.compile(rf"//[^\n]*|/\*[\s\S]*?\*/|{STRING}")
VIS = r"(?:pub(?:\s*\(\s*(?:crate|self|super|in\s+[\w:]+)\s*\))?\s+)?"
RUST_PATH = r"[\w\s:{},*]+"
RUST_ITEM = re.compile(
    rf"(?:#\s*!?\s*\[\s*(?:forbid|deny|warn|allow|cfg|cfg_attr|path|doc)\b"
    rf"(?:{STRING}|[^\]\"'])*\]|{VIS}mod\s+{NAME}\s*;|"
    rf"{VIS}type\s+{NAME}\s*=\s*(?:::)?{NAME}(?:\s*::\s*{NAME})*\s*;|"
    rf"{VIS}use\s+{RUST_PATH};|{VIS}extern\s+crate\s+{NAME}(?:\s+as\s+{NAME})?\s*;)\s*"
)
TS_NAME = rf"(?:type\s+)?{NAME}(?:\s+as\s+{NAME})?"
TS_NAMES = rf"\{{\s*(?:{TS_NAME}(?:\s*,\s*{TS_NAME})*\s*,?)?\s*\}}"
TS_BINDINGS = rf"(?:{NAME}(?:\s*,\s*)?)?(?:{TS_NAMES}|\*\s+as\s+{NAME})?"
TS_ITEM = re.compile(
    rf"(?:import\s+(?:(?:type\s+)?{TS_BINDINGS}\s+from\s*)?{STRING}|"
    rf"export\s+(?:type\s+)?(?:{TS_NAMES}(?:\s*from\s*{STRING})?|"
    rf"\*(?:\s+as\s+{NAME})?\s+from\s*{STRING}))\s*;?\s*"
)
DART_LEXEME = re.compile(rf"//[^\n]*|/\*|{STRING}")
DART_COMMENT_DELIMITER = re.compile(r"/\*|\*/")
DART_NAME = r"[A-Za-z_$][A-Za-z0-9_$]*"
DART_PATH = rf"{DART_NAME}(?:\s*\.\s*{DART_NAME})*"
DART_URI = rf"(?:r?{STRING})"
DART_CONDITION = rf"\s+if\s*\(\s*{DART_PATH}(?:\s*==\s*{STRING})?\s*\)\s*{DART_URI}"
DART_FILTER = rf"\s+(?:show|hide)\s+{DART_NAME}(?:\s*,\s*{DART_NAME})*"
DART_ITEM = re.compile(
    rf"(?:library(?:\s+{DART_PATH})?|(?:export\s+{DART_URI}(?:{DART_CONDITION})*|"
    rf"import\s+{DART_URI}(?:{DART_CONDITION})*(?:\s+(?:deferred\s+)?as\s+{DART_NAME})?)"
    rf"(?:{DART_FILTER})*)\s*;\s*"
)
ZIG_PATH = rf'(?:@import\(\s*"(?:\\.|[^"\\])*"\s*\)|{NAME})(?:\s*\.\s*{NAME})*'
ZIG_ITEM = re.compile(rf"(?:pub\s+)?(?:const\s+{NAME}\s*=|usingnamespace)\s*{ZIG_PATH}\s*;\s*")
ENTRYPOINTS = {"lib.rs": RUST_ITEM, "mod.rs": RUST_ITEM, "index.ts": TS_ITEM, "root.zig": ZIG_ITEM}


def output(*args):
    return subprocess.check_output(args, cwd=ROOT)


def without_comments(content):
    return LEXEMES.sub(lambda m: " " if m[0].startswith("/") else m[0], content)


def dart_without_comments(content):
    # Dart permits nested block comments, including quotes inside a comment.
    pieces = []
    pos = 0
    while match := DART_LEXEME.search(content, pos):
        pieces.append(content[pos:match.start()])
        pos = match.end()
        if match[0] == "/*":
            depth = 1
            while depth:
                delimiter = DART_COMMENT_DELIMITER.search(content, pos)
                if delimiter is None:
                    return "/*"
                depth += 1 if delimiter[0] == "/*" else -1
                pos = delimiter.end()
        pieces.append(" " if match[0].startswith("/") else match[0])
    pieces.append(content[pos:])
    return "".join(pieces)


def python_entrypoint(content):
    tree = ast.parse(content)
    for index, item in enumerate(tree.body):
        if isinstance(item, (ast.Import, ast.ImportFrom)):
            continue
        if index == 0 and isinstance(item, ast.Expr) and isinstance(item.value, ast.Constant):
            if isinstance(item.value.value, str):
                continue
        if isinstance(item, ast.Assign) and len(item.targets) == 1:
            target = item.targets[0]
            if isinstance(target, ast.Name) and target.id == "__all__":
                if isinstance(item.value, (ast.List, ast.Tuple)) and all(
                    isinstance(v, ast.Constant) and isinstance(v.value, str) for v in item.value.elts
                ):
                    continue
        return False
    return True


def declarative(name, content, pattern=None):
    if name == "__init__.py":
        try:
            return python_entrypoint(content)
        except SyntaxError:
            return False
    pattern = pattern or ENTRYPOINTS[name]
    strip_comments = dart_without_comments if pattern is DART_ITEM else without_comments
    code = strip_comments(content).strip()
    pos = 0
    while pos < len(code):
        item = pattern.match(code, pos)
        if item is None:
            return False
        pos = item.end()
    return True


def deny_terms(explicit):
    if explicit:
        candidates = [explicit]
    else:
        common_dir = output("git", "rev-parse", "--path-format=absolute", "--git-common-dir")
        main_root = Path(os.fsdecode(common_dir).rstrip("\n")).parent
        relative = Path(".data/hygiene-deny-terms.txt")
        candidates = {ROOT / relative, main_root / relative}
    terms = set()
    for path in candidates:
        if explicit or path.is_file():
            for line in path.read_text(encoding="utf-8").splitlines():
                term = line.strip()
                if term and not term.startswith("#"):
                    terms.add(term.casefold())
    return terms


def text_errors(content, terms):
    if CJK.search(content):
        yield "non-English CJK character"
    if ATTRIBUTION.search(content):
        yield "attribution trailer"
    folded = content.casefold()
    if any(term in folded for term in terms):
        yield "local deny-list match"


def tracked_errors(terms):
    limits = json.loads((ROOT / ".codeline.json").read_text())["sourceLines"]
    paths = output("git", "ls-files", "-z").split(b"\0")
    for raw in filter(None, paths):
        path = Path(os.fsdecode(raw))
        file = ROOT / path
        if file.is_symlink() or not file.is_file():
            continue
        data = file.read_bytes()
        source = path.suffix.lower() in SOURCE_SUFFIXES or path.name == "Justfile"
        if b"\0" in data and not source:
            continue
        try:
            content = data.decode("utf-8")
        except UnicodeDecodeError:
            if source:
                yield f"{path}: source must use UTF-8"
            continue
        for error in text_errors(content, terms):
            yield f"{path}: {error}"
        if path.name.endswith((".gradle", ".gradle.kts")) and re.search(
            r"\b(?:mavenCentral|gradlePluginPortal)\s*\(|repo\.maven\.apache\.org|plugins\.gradle\.org",
            without_comments(content),
        ):
            yield f"{path}: resolve Central artifacts through its Google mirror"
        if source:
            count = len(content.splitlines())
            if count > limits["hardLimit"]:
                yield f"{path}: {count} lines exceed the hard limit"
            elif count >= limits["targetExclusive"]:
                yield f"{path}: {count} lines reach the source size limit"
        if re.fullmatch(r"dart/packages/[^/]+/lib/[^/]+\.dart", path.as_posix()):
            if not declarative(path.name, content, DART_ITEM):
                yield f"{path}: Dart barrel entrypoints must be declarative"
        elif path.name in ENTRYPOINTS or path.name == "__init__.py":
            if not declarative(path.name, content):
                yield f"{path}: module entrypoints must be declarative"


def dependency_names(package_id, packages, edges):
    seen = set()
    pending = list(edges[package_id])
    while pending:
        dep = pending.pop()
        if dep not in seen:
            seen.add(dep)
            yield packages[dep]["name"]
            pending.extend(edges[dep])


def workspace_errors():
    env = os.environ.copy()
    env.setdefault("CARGO_BUILD_JOBS", "4")
    lockfile = ROOT / "rust/Cargo.lock"
    had_lockfile = lockfile.exists()
    try:
        metadata = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--all-features"],
            cwd=ROOT / "rust", env=env,
        ))
    finally:
        if not had_lockfile:
            lockfile.unlink(missing_ok=True)
    packages = {p["id"]: p for p in metadata["packages"]}
    edges = {n["id"]: n["dependencies"] for n in metadata["resolve"]["nodes"]}
    members = {packages[i]["name"]: packages[i] for i in metadata["workspace_members"]}
    for name in sorted(SAFE_CRATES | RUNTIME_FREE):
        if name not in members:
            yield f"{name}: required workspace member missing"
            continue
        package = members[name]
        if name in SAFE_CRATES:
            lib = Path(package["manifest_path"]).parent / "src/lib.rs"
            code = without_comments(lib.read_text(encoding="utf-8"))
            if not re.search(r"(?m)^\s*#!\[\s*forbid\s*\(\s*unsafe_code\s*\)\s*\]", code):
                yield f"{name}: missing crate-level unsafe code prohibition"
        if name == "allblue-hwsim" and package["publish"] != []:
            yield f"{name}: publishing must be disabled"
        forbidden = {"allblue-core"} if name == "allblue-hid" else set()
        if name in RUNTIME_FREE:
            forbidden.add("tokio")
        for dep in sorted(forbidden.intersection(dependency_names(package["id"], packages, edges))):
            yield f"{name}: forbidden dependency on {dep}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--deny-terms-file", type=Path, help="one forbidden term per line")
    parser.add_argument("--check-commits", "--commit-range", nargs="?", const="origin/main..HEAD", metavar="RANGE",
                        help="also check commit messages (default range: origin/main..HEAD)")
    args = parser.parse_args()
    terms = deny_terms(args.deny_terms_file)
    errors = list(tracked_errors(terms))
    errors.extend(workspace_errors())
    if args.check_commits:
        messages = output("git", "log", "--format=%B", args.check_commits, "--").decode()
        errors.extend(f"commit range: {error}" for error in text_errors(messages, terms))
    for error in errors:
        print(error, file=sys.stderr)
    if not errors:
        print("Repository hygiene checks passed.")
    return bool(errors)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"Hygiene check failed: {error}")
