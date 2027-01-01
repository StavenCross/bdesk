"""Only exact hits containing locked downloads may enter the PR container."""
import hashlib
import os
from pathlib import Path
import tomllib


def valid_cargo(root, packages):
    expected = {f"{p['name']}-{p['version']}.crate": p["checksum"]
                for p in packages if "checksum" in p}
    for archive in root.glob("*/*.crate"):
        with archive.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != expected.get(archive.name):
                return False
    return True


def prepare(root, hit):
    if root.exists() or root.is_symlink():
        hit = hit and root.is_dir() and not root.is_symlink()
        try:
            if hit and root.name == "cargo":
                hit = valid_cargo(root, tomllib.loads(Path("Cargo.lock").read_text())["package"])
        except OSError:
            hit = False
        if not hit:
            # Ignore incomplete restores and let the normal locked fetch repopulate.
            root.rename(root.with_suffix(".discarded"))
    root.mkdir(exist_ok=True)


if __name__ == "__main__":
    for name in ("cargo", "npm"):
        prepare(Path(os.environ["RUNNER_TEMP"]) / name, os.environ.get(name.upper() + "_HIT") == "true")
