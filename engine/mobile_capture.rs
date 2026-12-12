// Included in the isolated Android scrap backend. Pixels belong to one system grant
// and one surface size. Android can close/reuse its Image as soon as submit returns.
use std::sync::Mutex;

#[derive(Default)]
struct Slot {
    generation: i64,
    size: Option<(usize, usize)>,
    pixels: Vec<u8>,
    ready: bool,
}
static SLOT: Mutex<Slot> = Mutex::new(Slot {
    generation: 0, size: None, pixels: Vec::new(), ready: false,
});

impl Slot {
    fn begin(&mut self, w: usize, h: usize) -> Option<i64> {
        if w == 0 || h == 0 || w > 16384 || h > 16384 || w.checked_mul(h)? > 16_777_216 {
            return None;
        }
        self.generation = self.generation.checked_add(1)?;
        self.size = Some((w, h));
        self.pixels.clear();
        self.ready = false;
        Some(self.generation)
    }
    fn submit(&mut self, owner: i64, stride: usize, data: &[u8]) -> Option<()> {
        let (w,h) = self.size?;
        let row = w * 4;
        if owner != self.generation || stride < row || (h-1).checked_mul(stride)?.checked_add(row)? > data.len() {
            return None;
        }
        self.pixels.resize(row*h, 0);
        if stride == row {
            self.pixels.copy_from_slice(&data[..row*h]);
        } else {
            for (dst,src) in self.pixels.chunks_exact_mut(row).zip(data.chunks(stride)) {
                dst.copy_from_slice(&src[..row]);
            }
        }
        self.ready = true;
        Some(())
    }
    fn take(&mut self, owner: i64, size: (usize,usize), out: &mut Vec<u8>) -> bool {
        if !self.ready || self.generation != owner || self.size != Some(size) { return false; }
        self.ready = false;
        std::mem::swap(out, &mut self.pixels);
        true
    }
    fn end(&mut self, owner: i64) {
        if self.generation == owner {
            self.size = None;
            self.pixels = Vec::new();
            self.ready = false;
        }
    }
}
pub fn begin(w: usize,h: usize) -> Option<i64> { SLOT.lock().ok()?.begin(w,h) }
pub fn submit(owner:i64,stride:usize,bytes:&[u8]) -> Option<()> { SLOT.lock().ok()?.submit(owner,stride,bytes) }
pub fn layout() -> Option<(i64,(usize,usize))> {
    let slot = SLOT.lock().ok()?;
    Some((slot.generation,slot.size?))
}
pub fn take(owner:i64,size:(usize,usize),out:&mut Vec<u8>) -> bool {
    SLOT.lock().map(|mut s|s.take(owner,size,out)).unwrap_or(false)
}
pub fn end(owner:i64) { if let Ok(mut s)=SLOT.lock(){s.end(owner)} }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn padding_and_short_final_row() {
        let mut s=Slot::default();
        let id=s.begin(1,2).unwrap();
        let mut out=Vec::new();
        assert!(s.submit(id,8,&[1,2,3,4,0,0,0,0,5,6,7,8]).is_some());
        assert!(s.take(id,(1,2),&mut out));
        assert_eq!(out,[1,2,3,4,5,6,7,8]);
        assert!(!s.take(id,(1,2),&mut out));
    }
    #[test]
    fn resize_or_stop_invalidates_old_producer_and_consumer() {
        let mut s=Slot::default();
        let one=s.begin(1,1).unwrap();
        s.submit(one,4,&[1;4]).unwrap();
        let two=s.begin(1,1).unwrap();
        s.end(one);
        assert!(s.submit(one,4,&[2;4]).is_none());
        s.submit(two,4,&[3;4]).unwrap();
        let mut out=Vec::new();
        assert!(!s.take(one,(1,1),&mut out));
        s.end(two);
        assert!(!s.take(two,(1,1),&mut out));
        assert!(s.submit(two,4,&[4;4]).is_none());
    }
    #[test]
    fn incomplete_and_oversized_buffers() {
        let mut s=Slot::default();
        assert!(s.begin(16384,16384).is_none());
        let id=s.begin(2,2).unwrap();
        for (stride,len) in [(7,16),(8,15),(usize::MAX,0)] {
            assert!(s.submit(id,stride,&vec![0;len]).is_none());
        }
    }
}
