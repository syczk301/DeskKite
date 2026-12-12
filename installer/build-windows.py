"""Build the Windows viewer with the packed BGRA path and a private GPUI source copy."""
import hashlib
import json
import os
import subprocess
import tarfile
import tempfile
from pathlib import Path

from windows_bgra import apply
from windows_surface import apply as apply_video_surfaces

ROOT = Path(__file__).resolve().parents[1]
DIGEST = "979b45cfa6ec723b6f42330915a1b3769b930d02b2d505f9697f8ca602bee707"


def prepare(folder):
    home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    archives = (home / "registry/cache").glob("*/gpui-0.2.2.crate")
    package = next((p for p in archives if hashlib.sha256(p.read_bytes()).hexdigest() == DIGEST), None)
    if package is None:
        raise RuntimeError("Fetch the workspace's locked Cargo dependencies before building.")
    with tarfile.open(package) as archive:
        for member in archive:
            path = Path(member.name)
            if not path.parts or path.parts[0] != "gpui-0.2.2" or ".." in path.parts or not (member.isfile() or member.isdir()):
                raise ValueError("Unexpected file in the pinned GPUI archive")
        archive.extractall(folder)
    gpui = folder / "gpui-0.2.2"
    apply(gpui)
    apply_video_surfaces(gpui)
    return "paths = " + json.dumps([str(gpui)])


def main():
    if os.name != "nt":
        raise SystemExit("Run on the Windows build machine")
    os.chdir(ROOT)
    (ROOT / ".tools").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / ".tools") as temp:
        config = prepare(Path(temp))
        for action in ("test", "build"):
            # GPUI's debug shader loader reads HLSL from the temporary Cargo checkout.
            # Select its embedded bytecode path for packaged Windows previews.
            subprocess.run(["cargo", "+stable", action, "--locked", "--config", config,
                            "--config", "profile.dev.package.gpui.debug-assertions=false",
                            "-p", "dk-desktop", "--features", "windows-bgra"], check=True)


if __name__ == "__main__":
    main()
