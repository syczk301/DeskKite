"""Build with an isolated copy of GPUI. Never edit Cargo's registry or lockfile."""
from pathlib import Path
from metal_video import apply as enable_metal_video
import argparse
import hashlib
import json
import os
import subprocess
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[1]
DIGEST = "979b45cfa6ec723b6f42330915a1b3769b930d02b2d505f9697f8ca602bee707"
CALL = "let _: () = msg_send![lock.native_window, resignKeyWindow];"
REPLACEMENT = """// AppKit can synchronously send windowDidResignKey: back to us.
            let native_window = lock.native_window;
            drop(lock);
            let _: () = msg_send![native_window, resignKeyWindow];"""


def main():
    parser = argparse.ArgumentParser()
    video = parser.add_mutually_exclusive_group()
    video.add_argument("--metal-video", dest="metal_video", action="store_true",
                       help="Use the native VideoToolbox to Metal path (default)")
    video.add_argument("--pixel-video", dest="metal_video", action="store_false",
                       help="Build a compatibility viewer with pixel frames only")
    parser.set_defaults(metal_video=True)
    args = parser.parse_args()
    features = ["--features", "metal-video"] if args.metal_video else []
    os.chdir(ROOT)
    home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    archives = list((home / "registry/cache").glob("*/gpui-0.2.2.crate"))
    if not archives:
        subprocess.run(["cargo", "fetch", "--locked"], check=True)
        archives = list((home / "registry/cache").glob("*/gpui-0.2.2.crate"))
    package = next(p for p in archives if hashlib.sha256(p.read_bytes()).hexdigest() == DIGEST)
    (ROOT / ".tools").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / ".tools") as tmp:
        with tarfile.open(package) as archive:
            for entry in archive:
                path = Path(entry.name)
                if path.is_absolute() or ".." in path.parts or not (entry.isfile() or entry.isdir()):
                    raise RuntimeError("Unexpected Cargo archive entry")
                archive.extract(entry, tmp)
        gpui = Path(tmp) / "gpui-0.2.2"
        source = gpui / "src/platform/mac/window.rs"
        original = source.read_text()
        if original.count(CALL) != 1 or source.read_text() != original:
            raise RuntimeError("Unexpected GPUI focus callback")
        source.write_text(original.replace(CALL, REPLACEMENT))
        if args.metal_video:
            enable_metal_video(gpui)
        override = "paths = " + json.dumps([str(gpui)])
        for task in ("test", "build"):
            subprocess.run(["cargo", task, "--locked", "--config", override, "-p", "dk-desktop", *features], check=True)


if __name__ == "__main__":
    main()
