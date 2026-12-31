use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};
#[cfg(not(feature="lab"))]
pub const NAME: &[u8] = b"Local\\C1Studio.Audio.48000.v1\0";
#[cfg(feature="lab")]
pub const NAME: &[u8] = b"Local\\C1Studio.IsolatedTest.48000.v1\0";
#[repr(C)]
pub struct Frame {
    pub sequence: AtomicU64,
    pub timestamp: AtomicU64,
    pub samples: [AtomicU32; 480],
}
#[repr(C)]
pub struct Bus {
    pub published: AtomicU64,
    pub frames: [Frame; 32],
}
impl Bus {
    pub fn write(&self, input: &[f32; 480], now: u64) {
        let seq = self.published.load(SeqCst).wrapping_add(1);
        let f = &self.frames[seq as usize % 32];
        f.sequence.store(0, SeqCst);
        f.timestamp.store(now, SeqCst);
        for (dst, x) in f.samples.iter().zip(input) {
            dst.store(x.to_bits(), SeqCst);
        }
        f.sequence.store(seq, SeqCst);
        self.published.store(seq, SeqCst);
    }
    pub fn read(&self, last: &mut u64, now: u64) -> Option<[f32; 480]> {
        let head = self.published.load(SeqCst);
        if head <= *last {
            return None;
        }
        if *last == 0 || head - *last > 6 {
            *last = head - 1;
        }
        *last += 1;
        let f = &self.frames[*last as usize % 32];
        if f.sequence.load(SeqCst) != *last || now.saturating_sub(f.timestamp.load(SeqCst)) > 150 {
            return None;
        }
        let data = std::array::from_fn(|i| f.samples[i].load(SeqCst));
        if f.sequence.load(SeqCst) != *last {
            return None;
        }
        Some(data.map(f32::from_bits))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_reader_overrun_and_restart() {
        let bus: Box<Bus> = unsafe { Box::new_zeroed().assume_init() };
        let mut cursor = 0;
        for i in 1..=65 {
            bus.write(&[i as f32; 480], i);
        }
        assert_eq!(bus.read(&mut cursor, 65), Some([65.; 480]));
        assert!(bus.read(&mut cursor, 65).is_none());
        bus.write(&[1.; 480], 66);
        assert!(bus.read(&mut cursor, 500).is_none());
        bus.write(&[2.; 480], 501);
        assert_eq!(bus.read(&mut cursor, 502), Some([2.; 480]));
        for _ in 0..40 {
            bus.write(&[3.; 480], 503);
        }
        assert_eq!(bus.read(&mut cursor, 503), Some([3.; 480]));
    }
}
