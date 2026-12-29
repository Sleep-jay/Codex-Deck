#!/usr/bin/env python3
"""Generate Codex Deck application icons from the header artwork."""
from pathlib import Path
import shutil
import subprocess
import tempfile

icons = Path(__file__).resolve().parent
root = icons.parents[1]
with tempfile.TemporaryDirectory() as output:
    subprocess.run(["node", "node_modules/@tauri-apps/cli/tauri.js", "icon",
                    "public/deck.svg", "-o", output], cwd=root, check=True)
    for source in Path(output).iterdir():
        if source.is_file() and source.suffix in {".png", ".ico", ".icns"}:
            shutil.copyfile(source, icons / source.name)
