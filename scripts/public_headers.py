"""Generate source includes and stage self-contained C ABI headers for distribution."""
from pathlib import Path
import sys


LAYOUTS = "detail/abi_types.h"
INCLUDE = f'#include "{LAYOUTS}"\n'


def standalone(source, destination):
    text = source.read_text(encoding="utf-8")
    if INCLUDE in text:
        layouts = (source.parent / LAYOUTS).read_text(encoding="utf-8")
        text = text.replace(INCLUDE, layouts)
    destination.write_bytes(text.encode("utf-8"))


def source_headers(generated, directory):
    text = generated.read_text(encoding="utf-8")
    # cbindgen places Rust layout declarations between the configured C aliases
    # and its extern-C function block. Keep their original order and comments.
    alias = "typedef allblue_conn_state_t allblue_state_t;\n\n"
    start = text.index(alias) + len(alias)
    end = text.index('\n#ifdef __cplusplus\nextern "C" {', start)
    (directory / LAYOUTS).parent.mkdir(parents=True, exist_ok=True)
    (directory / LAYOUTS).write_bytes(text[start:end].encode("utf-8"))
    (directory / "allblue.h").write_bytes((text[:start] + INCLUDE + text[end:]).encode("utf-8"))


if __name__ == "__main__":
    operation, source, destination = sys.argv[1:]
    {"split": source_headers, "stage": standalone}[operation](Path(source), Path(destination))
