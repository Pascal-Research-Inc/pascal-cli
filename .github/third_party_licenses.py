"""Collect license notices for the crates shipped with one release target."""

import json
from pathlib import Path
import subprocess
import sys

target = sys.argv[1]
tree = subprocess.check_output(
    ["cargo", "tree", "--locked", "--color", "never", "--target", target,
     "--edges", "normal", "--prefix", "none", "--format", "{p}"],
    text=True,
)
crates = {tuple(line.split()[:2]) for line in tree.splitlines()}
metadata = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target]
))

# Keep one copy of common license texts, with every crate's attribution.
notices = {}
for package in metadata["packages"]:
    name, version = package["name"], package["version"]
    if not package["source"] or (name, f"v{version}") not in crates:
        continue
    root = Path(package["manifest_path"]).parent
    files = sorted(
        path for path in root.rglob("*")
        if path.name.lower().startswith(("license", "copying", "notice", "copyright"))
        and path.is_file()
    )
    if not files:
        sys.exit(f"No license notice found for {name} {version}")
    for path in files:
        label = f"{name} {version} / {path.relative_to(root)}"
        notices.setdefault(path.read_text(encoding="utf-8").strip(), []).append(label)

if not notices:
    sys.exit(f"No third-party notices collected for {target}")

for text, labels in notices.items():
    print(*labels, sep="\n")
    print(f"\n{text}\n")
