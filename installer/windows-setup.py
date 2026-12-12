"""Embed the included Windows viewer's exact Preview version in the installer."""
import mmap
import os
import re
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"


def main():
    viewer = DIST / "DeskKitePreview.exe"
    result = subprocess.run([str(viewer), "--preview-version"], check=True, capture_output=True,
                            timeout=10, cwd=Path(os.environ["SystemRoot"]) / "System32")
    version = result.stdout.decode("ascii").strip()
    if not re.fullmatch(r"2\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)", version):
        raise ValueError("The viewer did not report a valid DeskKite Preview version")

    # Fixture DLLs can also satisfy the production video ABI.
    with (DIST / "dk_engine.dll").open("rb") as engine:
        with mmap.mmap(engine.fileno(), 0, access=mmap.ACCESS_READ) as image:
            if any(image.find(name) >= 0 for name in (b"dk_qa_decoder_begin", b"DK_QA_LAN_SOURCE", b"dk_qa_meter")):
                raise ValueError("Cannot package a test-only engine")

    # Read the capability of this staged pair before embedding either file.
    # No D3D device, interactive desktop or user profile is needed.
    result = subprocess.run([str(viewer), "--check-install-engine"], check=True, capture_output=True,
                            timeout=20, cwd=Path(os.environ["SystemRoot"]) / "System32")
    if result.stdout.strip() != b"video=d3d11+bgra":
        raise ValueError("Windows Preview requires the Direct3D and BGRA paths. Rebuild with installer/build-windows.py and engine/windows.cmd.")
    print("Verified Windows video paths: d3d11+bgra")

    compiler = Path(os.environ["SystemRoot"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    with tempfile.TemporaryDirectory() as scratch:
        metadata = Path(scratch) / "Product.cs"
        metadata.write_text('[assembly: System.Reflection.AssemblyProduct("DeskKite")]\n'
                            f'[assembly: System.Reflection.AssemblyInformationalVersion("{version}")]\n',
                            encoding="ascii")
        subprocess.run([str(compiler), "/nologo", "/codepage:65001", "/target:winexe", "/platform:x64",
                        "/out:DeskKite-2-Preview-x64-setup.exe", f"/win32icon:{ROOT / 'design/preview.ico'}",
                        "/resource:DeskKitePreview.exe,DeskKitePreview.exe", "/resource:dk_engine.dll,dk_engine.dll",
                        "/resource:LICENSE.txt,LICENSE.txt", str(ROOT / "installer/Setup.cs"), str(metadata)],
                       cwd=DIST, check=True)


if __name__ == "__main__":
    main()
