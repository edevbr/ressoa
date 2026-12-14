//! Linear interleaved f32 FIFO for the real-time thread: contiguous readable data (what the resampler wants),
//! compaction instead of wrap-around, fixed capacity, no allocation after `new`.

pub struct Fifo {
    buf: Vec<f32>,
    start: usize,
    end: usize,
    channels: usize,
}

impl Fifo {
    pub fn new(channels: usize, capacity_frames: usize) -> Fifo {
        Fifo {
            buf: vec![0.0; channels * capacity_frames],
            start: 0,
            end: 0,
            channels,
        }
    }

    pub fn frames(&self) -> usize {
        (self.end - self.start) / self.channels
    }

    pub fn data(&self) -> &[f32] {
        &self.buf[self.start..self.end]
    }

    pub fn consume(&mut self, frames: usize) {
        self.start = (self.start + frames * self.channels).min(self.end);
        if self.start == self.end {
            self.clear();
        }
    }

    pub fn clear(&mut self) {
        self.start = 0;
        self.end = 0;
    }

    /// Writable tail with room for `frames` frames. Compacts first; if the FIFO is too full, drops the oldest
    /// frames to make room and returns true (overrun).
    pub fn tail(&mut self, frames: usize) -> (&mut [f32], bool) {
        let need = frames * self.channels;
        let mut overrun = false;
        if self.end + need > self.buf.len() {
            let excess = (self.end - self.start + need).saturating_sub(self.buf.len());
            overrun = excess > 0;
            self.start =
                (self.start + excess.div_ceil(self.channels) * self.channels).min(self.end);
            self.buf.copy_within(self.start..self.end, 0);
            self.end -= self.start;
            self.start = 0;
        }
        let end = (self.end + need).min(self.buf.len());
        (&mut self.buf[self.end..end], overrun)
    }

    /// Commit `frames` frames written into the slice returned by `tail`.
    pub fn commit(&mut self, frames: usize) {
        self.end = (self.end + frames * self.channels).min(self.buf.len());
    }
}

#[cfg(test)]
mod tests {
    use super::Fifo;

    #[test]
    fn keeps_order_across_compaction_and_drops_oldest_on_overrun() {
        let mut f = Fifo::new(1, 4);
        let (t, o) = f.tail(3);
        t.copy_from_slice(&[1.0, 2.0, 3.0]);
        assert!(!o);
        f.commit(3);
        f.consume(2);
        let (t, o) = f.tail(2);
        t.copy_from_slice(&[4.0, 5.0]);
        assert!(!o);
        f.commit(2);
        assert_eq!(f.data(), &[3.0, 4.0, 5.0]);
        let (t, o) = f.tail(3);
        t.copy_from_slice(&[6.0, 7.0, 8.0]);
        assert!(o);
        f.commit(3);
        assert_eq!(f.data(), &[5.0, 6.0, 7.0, 8.0]);
    }
}
