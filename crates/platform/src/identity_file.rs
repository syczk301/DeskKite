use super::Identity;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::{Builder, NamedTempFile};

const PRIMARY: &str = "identity.json";
const BACKUP: &str = "identity.backup.json";
const MAX_BYTES: u64 = 4096;

fn invalid() -> io::Error {
    io::Error::new(ErrorKind::InvalidData, "Device identity unavailable")
}

fn metadata(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(invalid());
                }
            }
            if meta.is_symlink() {
                return Err(invalid());
            }
            Ok(Some(meta))
        }
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

fn directory(root: &Path) -> io::Result<()> {
    if metadata(root)?.is_some_and(|m| m.is_dir()) {
        Ok(())
    } else {
        Err(invalid())
    }
}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let Some(meta) = metadata(path)? else {
        return Ok(None);
    };
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(invalid());
    }
    let mut data = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_BYTES {
        return Err(invalid());
    }
    Ok(Some(data))
}

fn parse(data: &[u8]) -> Option<Identity> {
    let id: Identity = serde_json::from_slice(data).ok()?;
    (id.id.len() == 10
        && id.id.bytes().all(|c| c.is_ascii_digit())
        && id.device.len() == 64
        && id
            .device
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f')))
    .then_some(id)
}

// Serialize creation and repair across processes. The OS releases this lock on exit.
fn guard(root: &Path) -> io::Result<File> {
    directory(root)?;
    let path = root.join(".identity.guard");
    if metadata(&path)?.is_some_and(|m| !m.is_file()) {
        return Err(invalid());
    }
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    file.try_lock()?;
    Ok(file)
}

fn stage(root: &Path, prefix: &str, bytes: &[u8]) -> io::Result<NamedTempFile> {
    let mut tmp = Builder::new()
        .prefix(prefix)
        .suffix(".json")
        .tempfile_in(root)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    Ok(tmp)
}

fn publish(root: &Path, name: &str, bytes: &[u8], expected: Option<&[u8]>) -> io::Result<()> {
    let tmp = stage(root, ".identity-writing-", bytes)?;
    let path = root.join(name);
    if read(&path)?.as_deref() != expected {
        return Err(invalid());
    }
    if expected.is_none() {
        tmp.persist_noclobber(path).map_err(|e| e.error)?;
    } else {
        tmp.persist(path).map_err(|e| e.error)?;
    }
    Ok(())
}

impl Identity {
    pub fn load(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        directory(root)?;
        let primary = root.join(PRIMARY);
        if let Some(data) = read(&primary)? {
            let id = parse(&data).ok_or_else(invalid)?;
            // A read-only profile must still work. Never replace an existing backup implicitly.
            if matches!(metadata(&root.join(BACKUP)), Ok(None)) {
                if let Ok(_lock) = guard(root) {
                    if read(&primary)?.as_ref() != Some(&data) {
                        return Err(invalid());
                    }
                    let _ = publish(root, BACKUP, &data, None);
                }
            }
            return Ok(id);
        }
        let previously_used = metadata(&root.join(".identity.guard"))?.is_some();
        let _lock = guard(root)?;
        if let Some(data) = read(&primary)? {
            return parse(&data).ok_or_else(invalid);
        }
        // A missing primary with a surviving copy is a recovery, not a new device.
        if previously_used || metadata(&root.join(BACKUP))?.is_some() {
            return Err(invalid());
        }
        let id = Self::try_generate()?;
        let data = serde_json::to_vec(&id)?;
        publish(root, PRIMARY, &data, None)?;
        let _ = publish(root, BACKUP, &data, None);
        Ok(id)
    }
}

// Do not derive Debug: the files contain a private per-device token.
pub struct IdentityRecovery {
    root: PathBuf,
    original: Option<Vec<u8>>,
    backup: Option<Vec<u8>>,
}

impl IdentityRecovery {
    pub fn inspect(root: &Path) -> io::Result<Self> {
        directory(root)?;
        let original = read(&root.join(PRIMARY))?;
        let backup = read(&root.join(BACKUP))?;
        if original.as_deref().and_then(parse).is_some() {
            return Err(invalid());
        }
        Ok(Self {
            root: root.to_owned(),
            original,
            backup,
        })
    }

    pub fn backup_id(&self) -> Option<String> {
        self.backup.as_deref().and_then(parse).map(|id| id.id)
    }

    // The UI must confirm this exact snapshot. Never silently change a valid identity.
    pub fn apply(self) -> io::Result<Identity> {
        let root = &self.root;
        let _lock = guard(root)?;
        let now = Self::inspect(root)?;
        if now.original != self.original || now.backup != self.backup {
            return Err(invalid());
        }
        let preserve = |value: Option<&[u8]>| -> io::Result<()> {
            if let Some(data) = value {
                stage(root, "identity.damaged-", data)?
                    .keep()
                    .map_err(|e| e.error)?;
            }
            Ok(())
        };
        preserve(self.original.as_deref())?;
        let data = if let Some(valid) = self.backup.as_deref().filter(|b| parse(b).is_some()) {
            valid.to_vec()
        } else {
            preserve(self.backup.as_deref())?;
            let generated = serde_json::to_vec(&Identity::try_generate()?)?;
            // An interrupted repair can resume with the copy, without generating another ID.
            publish(root, BACKUP, &generated, self.backup.as_deref())?;
            generated
        };
        if read(&root.join(BACKUP))?.as_ref() != Some(&data) {
            return Err(invalid());
        }
        publish(root, PRIMARY, &data, self.original.as_deref())?;
        Identity::load(root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn preserved(dir: &Path) -> Vec<Vec<u8>> {
        let mut result: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(Result::unwrap)
            .filter(|p| {
                p.file_name()
                    .to_string_lossy()
                    .starts_with("identity.damaged-")
            })
            .map(|p| fs::read(p.path()).unwrap())
            .collect();
        result.sort();
        result
    }

    #[test]
    fn primary_and_backup_are_independent_and_private() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        let id = Identity::load(root).unwrap();
        assert_eq!(id.id, Identity::load(root).unwrap().id);
        let primary = root.join(PRIMARY);
        let backup = root.join(BACKUP);
        let data = fs::read(&primary).unwrap();
        assert!(fs::read(&backup).unwrap() == data);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for p in [&primary, &backup] {
                assert_eq!(fs::metadata(p).unwrap().permissions().mode() & 0o077, 0);
            }
        }
        fs::write(&primary, b"{").unwrap();
        assert!(Identity::load(root).is_err());
        let plan = IdentityRecovery::inspect(root).unwrap();
        assert_eq!(plan.backup_id().as_ref(), Some(&id.id));
        assert_eq!(fs::read(&primary).unwrap(), b"{");
        let recovered = plan.apply().unwrap();
        assert!(recovered.id == id.id && recovered.device == id.device);
        assert!(fs::read(&primary).unwrap() == data);
        assert_eq!(preserved(root), [b"{".to_vec()]);
    }

    #[test]
    fn missing_primary_does_not_rotate_device() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        let id = Identity::load(root).unwrap();
        fs::remove_file(root.join(PRIMARY)).unwrap();
        assert!(Identity::load(root).is_err());
        assert!(!root.join(PRIMARY).exists());
        let recovered = IdentityRecovery::inspect(root).unwrap().apply().unwrap();
        assert!(id.device == recovered.device && id.id == recovered.id);
        assert!(preserved(root).is_empty());
    }

    #[test]
    fn legacy_install_keeps_exact_bytes_and_initializes_backup_once() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        let id = Identity::generate();
        let original = serde_json::to_vec_pretty(&id).unwrap();
        fs::write(root.join(PRIMARY), &original).unwrap();
        assert!(Identity::load(root).unwrap().device == id.device);
        assert!(fs::read(root.join(BACKUP)).unwrap() == original);
        assert!(fs::read(root.join(PRIMARY)).unwrap() == original);
        fs::write(root.join(BACKUP), b"foreign").unwrap();
        assert!(Identity::load(root).unwrap().device == id.device);
        assert_eq!(fs::read(root.join(BACKUP)).unwrap(), b"foreign");
        assert!(IdentityRecovery::inspect(root).is_err());
    }

    #[test]
    fn rebuilding_without_backup_preserves_damaged_files() {
        for second in [None, Some(b"bad-2")] {
            let tmp = tempdir().unwrap();
            let root = tmp.path();
            fs::write(root.join(PRIMARY), b"bad-1").unwrap();
            if let Some(bytes) = second {
                fs::write(root.join(BACKUP), bytes).unwrap();
            }
            let plan = IdentityRecovery::inspect(root).unwrap();
            assert!(plan.backup_id().is_none());
            assert!(preserved(root).is_empty());
            let id = plan.apply().unwrap();
            let mut expected = vec![b"bad-1".to_vec()];
            if let Some(bytes) = second {
                expected.push(bytes.to_vec());
            }
            assert_eq!(preserved(root), expected);
            assert!(id.device == Identity::load(root).unwrap().device);
            assert!(fs::read(root.join(PRIMARY)).unwrap() == fs::read(root.join(BACKUP)).unwrap());
        }
    }

    #[test]
    fn changed_files_or_another_writer_cancel_repair() {
        for name in [PRIMARY, BACKUP] {
            let tmp = tempdir().unwrap();
            let root = tmp.path();
            Identity::load(root).unwrap();
            fs::write(root.join(PRIMARY), b"bad").unwrap();
            let plan = IdentityRecovery::inspect(root).unwrap();
            let lock = guard(root).unwrap();
            assert!(plan.apply().is_err());
            drop(lock);
            let plan = IdentityRecovery::inspect(root).unwrap();
            fs::write(root.join(name), b"updated").unwrap();
            assert!(plan.apply().is_err());
            assert_eq!(fs::read(root.join(name)).unwrap(), b"updated");
            assert!(preserved(root).is_empty());
        }
    }

    #[test]
    fn invalid_fields_never_enter_the_engine() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        for (id, device) in [
            ("12", "a".repeat(64)),
            ("123456789x", "a".repeat(64)),
            ("1234567890", "g".repeat(64)),
            ("1234567890", "a".repeat(63)),
        ] {
            let data = serde_json::to_vec(&Identity {
                id: id.into(),
                device,
            })
            .unwrap();
            fs::write(root.join(PRIMARY), &data).unwrap();
            assert!(Identity::load(root).is_err());
            assert!(!root.join(BACKUP).exists());
        }
    }

    #[test]
    fn refuses_oversized_and_nonregular_files() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        let primary = root.join(PRIMARY);
        fs::write(&primary, vec![0; MAX_BYTES as usize + 1]).unwrap();
        assert!(Identity::load(root).is_err());
        assert!(IdentityRecovery::inspect(root).is_err());
        fs::remove_file(&primary).unwrap();
        fs::create_dir(&primary).unwrap();
        assert!(IdentityRecovery::inspect(root).is_err());
        assert!(Identity::load(root).is_err());
        #[cfg(unix)]
        {
            fs::remove_dir(&primary).unwrap();
            let victim = root.join("untouched");
            fs::write(&victim, b"other").unwrap();
            std::os::unix::fs::symlink(&victim, &primary).unwrap();
            assert!(Identity::load(root).is_err());
            assert!(IdentityRecovery::inspect(root).is_err());
            assert_eq!(fs::read(&victim).unwrap(), b"other");
        }
    }

    #[test]
    fn retry_after_removing_both_files_requires_explicit_creation() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        Identity::load(root).unwrap();
        for name in [PRIMARY, BACKUP] {
            fs::remove_file(root.join(name)).unwrap();
        }
        assert!(Identity::load(root).is_err());
        let plan = IdentityRecovery::inspect(root).unwrap();
        assert!(plan.backup_id().is_none());
        assert!(plan.apply().is_ok());
    }
}
