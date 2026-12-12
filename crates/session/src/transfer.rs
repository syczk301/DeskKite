//! One user-approved file per transaction. Only the local UI supplies paths.
//! Each direction runs inside an authenticated connection. A packet is never a grant.
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const BLOCK: usize = 128 * 1024;
const PREFIX: usize = 4 + 1 + 16;
pub const MAX_PACKET: usize = PREFIX + 8 + BLOCK;
const OFFER: u8 = 1;
const ACK: u8 = 2;
const DATA: u8 = 3;
const FINISH: u8 = 4;
const RECEIPT: u8 = 5;
const CANCEL: u8 = 6;

fn guard(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(ErrorKind::InvalidData.into())
    }
}
pub fn valid_name(name: &str) -> bool {
    if name.is_empty() || name.len()>240 || name.trim()!=name || name.starts_with('.') || name.ends_with('.') ||
        name.chars().any(|c|c.is_control() || matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{feff}') || r#"<>:"/\|?*"#.contains(c)) {return false}
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) && !["COM", "LPT"].iter().any(|p| {
        stem.strip_prefix(p)
            .is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s))
    })
}
#[derive(Clone, PartialEq, Eq)]
pub struct Offer {
    id: [u8; 16],
    name: String,
    size: u64,
}
impl Offer {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn size(&self) -> u64 {
        self.size
    }
    pub fn parse(raw: &[u8]) -> io::Result<Self> {
        guard((PREFIX + 9..=PREFIX + 8 + 240).contains(&raw.len()) && &raw[..5] == b"DKF1\x01")?;
        let id = raw[5..PREFIX].try_into().unwrap();
        let size = u64::from_be_bytes(raw[PREFIX..PREFIX + 8].try_into().unwrap());
        let name = std::str::from_utf8(&raw[PREFIX + 8..]).map_err(|_| ErrorKind::InvalidData)?;
        guard(id != [0; 16] && valid_name(name) && size <= i64::MAX as u64)?;
        Ok(Self {
            id,
            name: name.to_owned(),
            size,
        })
    }
    fn packet(&self, kind: u8, body: &[u8]) -> Vec<u8> {
        let mut packet = Vec::with_capacity(PREFIX + body.len());
        packet.extend_from_slice(b"DKF1");
        packet.push(kind);
        packet.extend_from_slice(&self.id);
        packet.extend_from_slice(body);
        packet
    }
    pub fn request(&self) -> Vec<u8> {
        let mut bytes = self.packet(OFFER, &self.size.to_be_bytes());
        bytes.extend_from_slice(self.name.as_bytes());
        bytes
    }
    pub fn cancel(&self) -> Vec<u8> {
        self.packet(CANCEL, &[])
    }
    fn check<'a>(&self, raw: &'a [u8]) -> io::Result<(u8, &'a [u8])> {
        guard(
            (PREFIX..=MAX_PACKET).contains(&raw.len())
                && &raw[..4] == b"DKF1"
                && raw[5..PREFIX] == self.id,
        )?;
        if raw[4] == CANCEL && raw.len() == PREFIX {
            return Err(ErrorKind::ConnectionAborted.into());
        }
        Ok((raw[4], &raw[PREFIX..]))
    }
    // The peer never chooses this directory. Call only after explicit acceptance.
    pub fn accept(self, local_dir: &Path) -> io::Result<(Receiver, Vec<u8>)> {
        guard(local_dir.is_absolute() && fs::symlink_metadata(local_dir)?.is_dir())?;
        let dir = local_dir.canonicalize()?;
        let target = dir.join(&self.name);
        match target.symlink_metadata() {
            Ok(_) => return Err(ErrorKind::AlreadyExists.into()),
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
        let part = tempfile::Builder::new()
            .prefix(".deskkite-")
            .suffix(".part")
            .tempfile_in(&dir)?;
        let ack = self.packet(ACK, &0u64.to_be_bytes());
        Ok((
            Receiver {
                offer: self,
                part,
                target,
                offset: 0,
                hash: Sha256::new(),
            },
            ack,
        ))
    }
}

pub struct Sender {
    offer: Offer,
    file: File,
    offset: u64,
    hash: Sha256,
    final_hash: Option<[u8; 32]>,
}
impl Sender {
    pub fn open(path: &Path) -> io::Result<Self> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(ErrorKind::InvalidInput)?;
        guard(path.is_absolute() && valid_name(name) && fs::symlink_metadata(path)?.is_file())?;
        let file = File::open(path)?;
        let meta = file.metadata()?;
        guard(meta.is_file() && meta.len() <= i64::MAX as u64)?;
        let mut id = [0; 16];
        getrandom::getrandom(&mut id).map_err(|_| ErrorKind::Other)?;
        guard(id != [0; 16])?;
        Ok(Self {
            offer: Offer {
                id,
                name: name.to_owned(),
                size: meta.len(),
            },
            file,
            offset: 0,
            hash: Sha256::new(),
            final_hash: None,
        })
    }
    pub fn offer(&self) -> &Offer {
        &self.offer
    }
    pub fn sent(&self) -> u64 {
        self.offset
    }
    // No file bytes leave before ACK(0). Completion requires the peer's post-commit receipt.
    pub fn advance(mut self, raw: &[u8]) -> io::Result<Option<(Self, Vec<u8>)>> {
        let (kind, body) = self.offer.check(raw)?;
        if let Some(hash) = self.final_hash {
            guard(kind == RECEIPT && body == hash)?;
            return Ok(None);
        }
        guard(kind == ACK && body == self.offset.to_be_bytes())?;
        let count = (self.offer.size - self.offset).min(BLOCK as u64) as usize;
        if count == 0 {
            guard(self.file.read(&mut [0])? == 0)?;
            let digest: [u8; 32] = self.hash.clone().finalize().into();
            self.final_hash = Some(digest);
            let packet = self.offer.packet(FINISH, &digest);
            return Ok(Some((self, packet)));
        }
        let mut packet = self.offer.packet(DATA, &self.offset.to_be_bytes());
        packet.resize(PREFIX + 8 + count, 0);
        let chunk = &mut packet[PREFIX + 8..];
        self.file.read_exact(chunk)?;
        self.hash.update(chunk);
        self.offset += count as u64;
        Ok(Some((self, packet)))
    }
}

pub struct Receiver {
    offer: Offer,
    part: NamedTempFile,
    target: PathBuf,
    offset: u64,
    hash: Sha256,
}
pub enum Received {
    Continue(Receiver, Vec<u8>),
    Complete(PathBuf, Vec<u8>),
}
impl Receiver {
    pub fn received(&self) -> u64 {
        self.offset
    }
    pub fn offer(&self) -> &Offer {
        &self.offer
    }
    // A malformed packet, cancellation or disconnect consumes the handle and removes the part.
    pub fn advance(mut self, raw: &[u8]) -> io::Result<Received> {
        let (kind, body) = self.offer.check(raw)?;
        if kind == DATA {
            guard(body.len() > 8 && body[..8] == self.offset.to_be_bytes())?;
            let chunk = &body[8..];
            guard(chunk.len() as u64 <= self.offer.size - self.offset)?;
            self.part.write_all(chunk)?;
            self.hash.update(chunk);
            self.offset += chunk.len() as u64;
            let ack = self.offer.packet(ACK, &self.offset.to_be_bytes());
            return Ok(Received::Continue(self, ack));
        }
        guard(
            kind == FINISH
                && self.offset == self.offer.size
                && body == self.hash.finalize().as_slice(),
        )?;
        self.part.as_file().sync_all()?;
        self.part
            .persist_noclobber(&self.target)
            .map_err(|e| e.error)?;
        Ok(Received::Complete(
            self.target,
            self.offer.packet(RECEIPT, body),
        ))
    }
}

// Recovery stays outside Sender::advance and Receiver::advance. Those still
// reject replays and check every byte that can advance or commit a transfer.
// Kind 7 wraps the receiver's most recent ACK verbatim. An older peer drops
// this unfamiliar type instead of treating it as a second ordinary ACK.
const RETRY_ACK: u8 = 7;
const POSITION: usize = PREFIX + 8;
const MAX_REPEATS: u8 = 4;

#[derive(Default)]
pub struct BlockRecovery {
    last: Vec<u8>,
    repeats: u8,
}

#[derive(Debug, PartialEq, Eq)]
pub enum BlockAction {
    Deliver,
    DeliverAck(Vec<u8>),
    Resend(Vec<u8>),
    Ignore,
}

impl BlockRecovery {
    /// Call only for a new locally generated record, never for a retransmission.
    pub fn sent(&mut self, record: &[u8]) {
        self.last.clear();
        self.repeats = 0;
        if (PREFIX..=MAX_PACKET).contains(&record.len())
            && &record[..4] == b"DKF1"
            && matches!(record[4], OFFER | ACK | DATA | FINISH)
        {
            self.last.extend_from_slice(record);
        }
    }

    /// Only a receiver that has already accepted the offer can have an ACK.
    pub fn retry_ack(&mut self) -> Option<Vec<u8>> {
        if self.last.len() != POSITION || self.last[4] != ACK || self.repeats >= MAX_REPEATS {
            return None;
        }
        self.repeats += 1;
        let mut retry = self.last[..PREFIX].to_vec();
        retry[4] = RETRY_ACK;
        retry.extend_from_slice(&self.last);
        Some(retry)
    }

    pub fn incoming(&mut self, wire: &[u8]) -> BlockAction {
        use BlockAction::*;
        let last = &self.last;
        if !(PREFIX..=MAX_PACKET).contains(&wire.len()) || last.len() < PREFIX
            || &wire[..4] != b"DKF1" || wire[5..PREFIX] != last[5..PREFIX] {
            return Ignore;
        }
        let offset = |packet: &[u8]| u64::from_be_bytes(packet[PREFIX..POSITION].try_into().unwrap());
        match wire[4] {
            RETRY_ACK => {
                let ack = &wire[PREFIX..];
                if ack.len() != POSITION || &ack[..5] != b"DKF1\x02" || ack[5..PREFIX] != last[5..PREFIX] {
                    return Ignore;
                }
                let wanted = offset(ack);
                match last[4] {
                    OFFER if wanted == 0 => DeliverAck(ack.to_vec()),
                    DATA if last.len() > POSITION => {
                        let start = offset(last);
                        if start.checked_add((last.len() - POSITION) as u64) == Some(wanted) {
                            // The block arrived, only its acknowledgement was lost.
                            DeliverAck(ack.to_vec())
                        } else if wanted == start && self.repeats < MAX_REPEATS {
                            // The block itself was lost. Never read a possibly
                            // modified source again or hash it a second time.
                            self.repeats += 1;
                            Resend(last.clone())
                        } else {
                            Ignore
                        }
                    }
                    _ => Ignore,
                }
            }
            // A delayed original may arrive after recovery. Do not count
            // it as progress or let it extend the current peer deadline.
            ACK if wire.len() == POSITION && (last[4] == FINISH
                || last[4] == DATA && last.len() > POSITION && offset(wire) <= offset(last)) => Ignore,
            DATA if wire.len() > POSITION && last[4] == ACK && last.len() == POSITION
                && offset(wire) < offset(last) => Ignore,
            _ => Deliver,
        }
    }
}
