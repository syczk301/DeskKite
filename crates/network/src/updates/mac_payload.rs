// Inspect the read-only mounted image without running any downloaded code.
use object::{
    macho, read::{macho::{FatArch, MachOFatFile32, MachOFatFile64, MachOFile64}, Bytes, ReadCache, ReadRef},
    Architecture, Endianness, FileKind, Object, ObjectKind,
};
use std::{fs, path::Path};

#[cfg(target_arch = "aarch64")]
const NATIVE: Architecture = Architecture::Aarch64;
#[cfg(target_arch = "x86_64")]
const NATIVE: Architecture = Architecture::X86_64;

fn native_slice<A: FatArch>(arches: &[A]) -> Option<(u64, u64)> {
    arches.iter().find(|arch| arch.architecture() == NATIVE).map(FatArch::file_range)
}

// Each matched edge consumes part of a known name, bounding both depth and work.
fn has_export(trie: &[u8], mut name: &[u8]) -> Option<()> {
    let mut offset = 0;
    loop {
        let mut node = Bytes(trie.get(offset..)?);
        let size = usize::try_from(node.read_uleb128().ok()?).ok()?;
        let terminal = node.read_bytes(size).ok()?;
        if name.is_empty() {
            return (!terminal.0.is_empty()).then_some(());
        }
        let count = *node.read::<u8>().ok()?;
        let mut next = None;
        for _ in 0..count {
            let edge = node.read_string().ok()?;
            let child = usize::try_from(node.read_uleb128().ok()?).ok()?;
            if !edge.is_empty() {
                if let Some(rest) = name.strip_prefix(edge) {
                    next = Some((child, rest));
                    break;
                }
            }
        }
        (offset, name) = next?;
    }
}

fn loadable(path: &Path, kind: ObjectKind) -> Option<()> {
    let file = fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let cache = ReadCache::new(file);
    let (off, size) = match FileKind::parse(&cache).ok()? {
        FileKind::MachO64 => (0, len),
        FileKind::MachOFat32 => native_slice(MachOFatFile32::parse(&cache).ok()?.arches())?,
        FileKind::MachOFat64 => native_slice(MachOFatFile64::parse(&cache).ok()?.arches())?,
        _ => return None,
    };
    if off.checked_add(size)? > len { return None; }
    let image = MachOFile64::<Endianness, _>::parse(cache.range(off, size)).ok()?;
    if image.architecture() != NATIVE || image.kind() != kind { return None; }
    if kind == ObjectKind::Dynamic {
        let required: [&[u8]; 3] = [b"_dk_send", b"_dk_read", b"_dk_pixels"];
        let endian = image.endian();
        let mut commands = image.macho_load_commands().ok()?;
        while let Some(command) = commands.next().ok()? {
            let (offset, len) = if command.cmd() == macho::LC_DYLD_EXPORTS_TRIE {
                let data: &macho::LinkeditDataCommand<Endianness> = command.data().ok()?;
                (data.dataoff.get(endian), data.datasize.get(endian))
            } else if let Some(info) = command.dyld_info().ok()? {
                (info.export_off.get(endian), info.export_size.get(endian))
            } else {
                continue;
            };
            if len > 0 {
                let trie = image.data().read_bytes_at(offset.into(), len.into()).ok()?;
                return required.iter().all(|name| has_export(trie, name).is_some()).then_some(());
            }
        }
        let exports = image.exports().ok()?;
        return required.iter().all(|name| exports.iter().any(|e| e.name() == *name)).then_some(());
    }
    Some(())
}

pub(super) fn inspect(bundle: &Path, executable: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let root = bundle.canonicalize().map_err(|_| "无法读取安装包中的应用")?;
    let bin = root.join("Contents/MacOS");
    if bin.canonicalize().ok().as_ref() != Some(&bin)
        || Path::new(executable).file_name().and_then(|n| n.to_str()) != Some(executable) {
        return Err("安装包中的程序路径无效".into());
    }
    let entry = bin.join(executable);
    if !fs::symlink_metadata(&entry).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        || loadable(&entry, ObjectKind::Executable).is_none() {
        return Err("安装包中的主程序无法用于这台 Mac".into());
    }
    let engine = bin.join("libdk_engine.dylib");
    if !fs::symlink_metadata(&engine).is_ok_and(|m| m.is_file())
        || loadable(&engine, ObjectKind::Dynamic).is_none() {
        return Err("安装包中的远控引擎缺失或与这台 Mac 不兼容，请重新获取完整安装包".into());
    }
    Ok(())
}
