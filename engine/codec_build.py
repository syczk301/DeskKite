"""Resolve native codec sources from the Cargo package which is actually being built."""
from pathlib import Path
from shutil import copy2
from time import time_ns


def use_current_manifest(engine: Path, backups: Path):
    path = engine / 'libs/vendor/hwcodec/build.rs'
    before = path.read_bytes()
    marker = b'PathBuf::from(env!("CARGO_MANIFEST_DIR"))'
    runtime = b'PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("hwcodec manifest directory"))'
    if marker not in before and runtime in before:
        return
    if marker not in before or runtime in before:
        raise ValueError(f'Unexpected build script in {engine}')
    backup = backups / str(time_ns()) / 'hwcodec-build.rs'
    backup.parent.mkdir(parents=True, exist_ok=False)
    copy2(path, backup)
    assert backup.read_bytes() == before == path.read_bytes()
    path.write_bytes(before.replace(marker, runtime))
