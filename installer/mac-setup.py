"""Add a native installer bound to the exact signed Preview in a DMG staging folder."""
import argparse
import hashlib
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess as sp
import tempfile

HERE = Path(__file__).resolve().parent
SETUP = "安装或恢复 DeskKite.app"
APP = "DeskKite.app"
PAYLOAD = ("Info.plist", "MacOS/DeskKitePreview", "MacOS/libdk_engine.dylib",
           "Resources/AppIcon.icns", "_CodeSignature/CodeResources")


def build(stage):
    app = stage / APP
    dest = stage / SETUP
    if os.path.lexists(dest) or os.path.lexists(str(dest) + ".lock"):
        raise FileExistsError(dest)
    pin = HERE.parent / ".tools/mac-signing-identity"
    identity = os.environ.get("DK_SIGN_IDENTITY")
    if identity is None and os.path.lexists(pin):
        identity = pin.read_text().strip()
    if identity is not None and not re.fullmatch("[a-fA-F0-9]{40}", identity):
        raise ValueError("Expected a certificate SHA-1 fingerprint")
    sp.run(["/usr/bin/codesign", "--verify", "--strict", "--deep",
            '-R=identifier "dev.deskkite.preview"', app], check=True)
    contents = app / "Contents"
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    digest = hashlib.sha256()
    for name in sorted(PAYLOAD):
        with (contents / name).open("rb") as stream:
            part = hashlib.sha256()
            for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                part.update(chunk)
            digest.update(part.digest())
    with tempfile.TemporaryDirectory(dir=stage) as tmp:
        out = Path(tmp) / SETUP
        root = out / "Contents"
        (root / "MacOS").mkdir(parents=True)
        (root / "Resources").mkdir()
        shutil.copy2(contents / "Resources/AppIcon.icns", root / "Resources/AppIcon.icns")
        metadata = dict(CFBundleIdentifier="dev.deskkite.preview.installer", CFBundleExecutable="DeskKiteSetup",
                        CFBundleName=SETUP[:-4], CFBundlePackageType="APPL", CFBundleIconFile="AppIcon",
                        CFBundleVersion=info["CFBundleVersion"], NSHighResolutionCapable=True,
                        CFBundleShortVersionString=info["CFBundleShortVersionString"])
        (root / "Info.plist").write_bytes(plistlib.dumps(metadata))
        pin_source = Path(tmp) / "Pinned.swift"
        pin_source.write_text(f'let pinnedDigest = "{digest.hexdigest()}"\n', encoding="ascii")
        sp.run(["/usr/bin/swiftc", "-O", "-target", "arm64-apple-macos12.0",
                HERE / "MacInstall.swift", HERE / "MacSetup.swift", pin_source,
                "-o", root / "MacOS/DeskKiteSetup"], check=True)
        sp.run(["/usr/bin/codesign", "--force", "-s", identity or "-", out], check=True)
        sp.run(["/usr/bin/codesign", "--verify", "--strict", "--deep", out], check=True)
        if os.path.lexists(dest):
            raise FileExistsError(dest)
        out.rename(dest)
    sp.run([dest / "Contents/MacOS/DeskKiteSetup", "--check-payload"], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", type=Path)
    build(parser.parse_args().stage.resolve(strict=True))
