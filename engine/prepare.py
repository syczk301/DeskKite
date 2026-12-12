"""Build a private, reproducible overlay. Never rewrite the existing checkout."""
import pathlib,sys,hashlib,tarfile
root=pathlib.Path(__file__).resolve().parent.parent
src=pathlib.Path(sys.argv[1])
dst=root/'.tools'/'engine'
if hashlib.sha256(src.read_bytes()).hexdigest() != (root/'engine/archive.sha256').read_text().strip():
    raise SystemExit("Source archive SHA-256 does not match the pinned 1.5.6 release.")
dst.mkdir(parents=True,exist_ok=True)
if any(dst.iterdir()):
    raise SystemExit(f"Existing engine directory must be empty: {dst}")
import subprocess
# The legacy Mac updater contains framework symlinks that Windows tar cannot create.
exclude = ['--exclude', '*/flutter/macos/Vendor/Sparkle/Sparkle.framework'] if sys.platform == 'win32' else []
subprocess.run(['tar', '-xzf', str(src), '-C', str(dst), '--strip-components=1', *exclude], check=True)
def sub(file,before,after):
    path=dst/file
    inp=path.read_bytes().decode("utf-8")
    assert inp.count(before)==1,before
    path.write_bytes(inp.replace(before,after).encode("utf-8"))
sub('src/lib.rs','mod deskkite_auth;', 'mod deskkite_auth;\nmod preview;')
sub('src/common.rs','"DeskKite".to_owned();','"DeskKitePreview".to_owned();')
sub('src/flutter.rs','let use_texture_render = self.use_texture_render.load(Ordering::Relaxed);\n        self.on_rgba_flutter_texture_render','if crate::preview::frame(display,rgba) {return;}\n        let use_texture_render = self.use_texture_render.load(Ordering::Relaxed);\n        self.on_rgba_flutter_texture_render')
sub('src/flutter.rs','if push {\n                if let Some(stream)', 'if push {\n                crate::preview::event(sid,&out);\n                if let Some(stream)')
p=dst/'src/deskkite_auth.rs'
s=p.read_bytes().decode("utf-8")
p.write_bytes((s[:s.index('    // The installed capture')]+'    crate::preview::credentials(target,issue)\n}\n\n'+s[s.index('async fn exchange'):]).encode('utf-8'))
(dst/'src/preview.rs').write_bytes((root/'engine/preview.rs').read_bytes())

subprocess.run([sys.executable, str(root/"engine/monitor_names.py"), str(dst)], check=True)

# Cargo may reuse a previous engine's build cache. The archive preserves its old
# manifest timestamp, but src/version.rs is generated separately in each tree.
if not (dst / "src/version.rs").exists():
    (dst / "Cargo.toml").touch(exist_ok=True)
