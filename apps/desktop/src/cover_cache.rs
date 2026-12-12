// Only authenticated directory sessions create a worker. The disk queue owns the
// encryption key and serializes pruning, writes and reads across peer changes.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use gpui::RenderImage;
use ring::{
    aead, hmac,
    rand::{SecureRandom, SystemRandom},
};
use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
};

const MAX: usize = 262144;
type Picture = (String, Arc<RenderImage>);
enum Job {
    Directory(HashSet<String>),
    Save(String, Vec<u8>),
    Read(String),
}
pub struct Cache {
    jobs: Option<mpsc::SyncSender<Job>>,
    replies: mpsc::Receiver<Picture>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Cache {
    pub fn start(root: &Path, token: &str) -> Option<Self> {
        if !super::valid_token(token.as_bytes()) {
            return None;
        }
        let folder = root.join("covers-v1");
        let key = hmac::Key::new(hmac::HMAC_SHA256, token.as_bytes());
        let (jobs, rx) = mpsc::sync_channel(8);
        let (tx, replies) = mpsc::sync_channel(8);
        let worker = thread::Builder::new()
            .name("cover-cache".into())
            .spawn(move || {
                let mut store = Store {
                    folder,
                    key,
                    ids: HashSet::new(),
                };
                while let Ok(job) = rx.recv() {
                    match job {
                        Job::Directory(ids) => store.retain(ids),
                        Job::Save(id, data) => store.save(&id, &data),
                        Job::Read(id) => {
                            if let Some(pic) = store.read(&id) {
                                let _ = tx.try_send((id, pic));
                            }
                        }
                    }
                }
            })
            .ok()?;
        Some(Self {
            jobs: Some(jobs),
            replies,
            worker: Some(worker),
        })
    }
    pub fn retain(&self, ids: impl Iterator<Item = String>) {
        let _ = self
            .jobs
            .as_ref()
            .unwrap()
            .send(Job::Directory(ids.collect()));
    }
    pub fn save(&self, id: &str, bytes: Vec<u8>) {
        let _ = self
            .jobs
            .as_ref()
            .unwrap()
            .try_send(Job::Save(id.to_owned(), bytes));
    }
    pub fn read(&self, id: &str) {
        let _ = self
            .jobs
            .as_ref()
            .unwrap()
            .try_send(Job::Read(id.to_owned()));
    }
    pub fn next(&self) -> Option<Picture> {
        self.replies.try_recv().ok()
    }
}

impl Drop for Cache {
    fn drop(&mut self) {
        self.jobs.take();
        if let Some(t) = self.worker.take() {
            let _ = t.join();
        }
    }
}

fn owned_files(folder: &Path) -> Vec<PathBuf> {
    if !fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir()) {
        return vec![];
    }
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let stem = path.file_stem()?.to_str()?;
            let ext = path.extension()?.to_str()?;
            let owned = match ext {
                "dkc" => stem.len() == 43,
                "part" => stem.len() == 16,
                _ => false,
            };
            (owned
                && stem
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                && e.file_type().ok()?.is_file())
            .then_some(path)
        })
        .collect()
}

pub fn clear(root: &Path) {
    for file in owned_files(&root.join("covers-v1")) {
        let _ = fs::remove_file(file);
    }
}

struct Store {
    folder: PathBuf,
    key: hmac::Key,
    ids: HashSet<String>,
}
impl Store {
    fn path(&self, id: &str) -> PathBuf {
        let name = hmac::sign(&self.key, format!("cover-name-v1\0{id}").as_bytes());
        self.folder
            .join(format!("{}.dkc", URL_SAFE_NO_PAD.encode(name.as_ref())))
    }
    fn cipher(&self) -> aead::LessSafeKey {
        let derived = hmac::sign(&self.key, b"cover-key-v1");
        aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, derived.as_ref()).unwrap())
    }
    fn retain(&mut self, ids: HashSet<String>) {
        let keep: HashSet<_> = ids.iter().map(|id| self.path(id)).collect();
        self.ids = ids;
        for p in owned_files(&self.folder) {
            if !keep.contains(&p) {
                let _ = fs::remove_file(p);
            }
        }
    }
    fn save(&self, id: &str, jpeg: &[u8]) {
        if !self.ids.contains(id) || !(1..=MAX).contains(&jpeg.len()) {
            return;
        }
        let mut iv = [0u8; 12];
        if SystemRandom::new().fill(&mut iv).is_err() {
            return;
        }
        let mut bytes = jpeg.to_vec();
        if self
            .cipher()
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(iv),
                aead::Aad::from(id.as_bytes()),
                &mut bytes,
            )
            .is_err()
        {
            return;
        }
        let _ = fs::create_dir(&self.folder);
        if !fs::symlink_metadata(&self.folder).is_ok_and(|m| m.is_dir()) {
            return;
        }
        let tmp = self
            .folder
            .join(format!("{}.part", URL_SAFE_NO_PAD.encode(iv)));
        let target = self.path(id);
        let mut opts = fs::OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let Ok(mut f) = opts.create_new(true).write(true).open(&tmp) else {
            return;
        };
        let write = f.write_all(&iv).and_then(|_| f.write_all(&bytes));
        drop(f);
        if write.is_err() || fs::rename(&tmp, &target).is_err() {
            let _ = fs::remove_file(tmp);
            return;
        }
        let mut files = owned_files(&self.folder);
        files.retain(|p| p != &target && p.extension().is_some_and(|e| e == "dkc"));
        files.sort_by_cached_key(|p| {
            std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok())
        });
        for p in files.into_iter().skip(7) {
            let _ = fs::remove_file(p);
        }
    }
    fn read(&self, id: &str) -> Option<Arc<RenderImage>> {
        if !self.ids.contains(id) || !fs::symlink_metadata(&self.folder).ok()?.is_dir() {
            return None;
        }
        let path = self.path(id);
        if !fs::symlink_metadata(&path).ok()?.is_file() {
            return None;
        }
        let f = fs::File::open(&path).ok()?;
        let mut bytes = Vec::new();
        f.take((MAX + 29) as u64).read_to_end(&mut bytes).ok()?;
        let picture = (|| {
            if !(29..=MAX + 28).contains(&bytes.len()) {
                return None;
            }
            let iv = aead::Nonce::try_assume_unique_for_key(&bytes[..12]).ok()?;
            let jpeg = self
                .cipher()
                .open_in_place(iv, aead::Aad::from(id.as_bytes()), &mut bytes[12..])
                .ok()?;
            super::decode_wallpaper(jpeg)
        })();
        if picture.is_none() {
            let _ = fs::remove_file(path);
        }
        picture
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let dir = std::env::temp_dir()
                .join(format!("dk-cover-{}", dk_core::Identity::generate().device));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
        fn store(&self, token: u8) -> Store {
            Store {
                folder: self.0.join("covers-v1"),
                key: hmac::Key::new(hmac::HMAC_SHA256, &[token; 43]),
                ids: (0..10).map(|n| n.to_string()).collect(),
            }
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn jpeg() -> Vec<u8> {
        let mut data = vec![];
        image::codecs::jpeg::JpegEncoder::new(&mut data)
            .encode_image(&image::RgbImage::new(1200, 480))
            .unwrap();
        data
    }
    #[test]
    fn authenticated_session_and_peer_binding() {
        let root = Temp::new();
        let a = root.store(1);
        let mut b = root.store(2);
        let bytes = jpeg();
        a.save("0", &bytes);
        let path = a.path("0");
        let first = fs::read(&path).unwrap();
        assert_eq!(first.len(), bytes.len() + 28);
        assert_ne!(&first[12..12 + bytes.len()], &bytes);
        assert!(a.read("0").is_some() && b.read("0").is_none());
        a.save("0", &bytes);
        assert_ne!(first, fs::read(&path).unwrap());
        fs::write(a.path("1"), &first).unwrap();
        assert!(a.read("1").is_none() && !a.path("1").exists());
        let mut bad = first;
        bad[16] ^= 1;
        fs::write(&path, bad).unwrap();
        assert!(a.read("0").is_none() && !path.exists());
        a.save("0", &bytes);
        b.retain(b.ids.clone());
        assert!(!path.exists());
    }
    #[test]
    fn bounded_eviction_and_scoped_cleanup() {
        let root = Temp::new();
        let mut store = root.store(1);
        let bytes = jpeg();
        for n in 0..10 {
            store.save(&n.to_string(), &bytes);
        }
        assert_eq!(owned_files(&store.folder).len(), 8);
        assert!(store.read("9").is_some());
        store.retain(HashSet::from(["9".to_owned()]));
        store.save("1", &bytes);
        assert_eq!(owned_files(&store.folder), vec![store.path("9")]);
        fs::write(store.path("9"), vec![0; MAX + 29]).unwrap();
        assert!(store.read("9").is_none());
        store.save("9", &[1, 2, 3]);
        assert!(store.read("9").is_none());
        store.save("9", &bytes);
        let other = store.folder.join("unrelated.txt");
        fs::write(&other, "keep").unwrap();
        clear(&root.0);
        assert!(other.exists() && owned_files(&store.folder).is_empty());
    }
    #[test]
    fn queue_drains_before_logout() {
        let root = Temp::new();
        let token = "x".repeat(43);
        let bytes = jpeg();
        assert!(Cache::start(&root.0, "bad").is_none());
        let queue = Cache::start(&root.0, &token).unwrap();
        queue.retain(["0".to_owned()].into_iter());
        queue.save("0", bytes.clone());
        drop(queue);
        let queue = Cache::start(&root.0, &token).unwrap();
        queue.retain(["0".to_owned()].into_iter());
        queue.read("0");
        assert_eq!(
            queue
                .replies
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap()
                .0,
            "0"
        );
        queue.retain(std::iter::empty());
        queue.save("0", bytes);
        drop(queue);
        assert!(owned_files(&root.0.join("covers-v1")).is_empty());
    }
}
