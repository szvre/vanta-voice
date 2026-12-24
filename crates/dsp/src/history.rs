/// Ring buffer written twice, so any recent window reads as one plain slice.
pub struct History {
    buf: Vec<f32>,
    n: usize,
    pub head: u64,
}

impl History {
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two());
        // Start one full buffer in, so "the past" always exists as silence.
        Self { buf: vec![0.0; n * 2], n, head: n as u64 }
    }

    #[inline]
    pub fn push(&mut self, x: f32) {
        let i = (self.head as usize) & (self.n - 1);
        self.buf[i] = x;
        self.buf[i + self.n] = x;
        self.head += 1;
    }

    #[inline]
    pub fn slice(&self, start: u64, len: usize) -> &[f32] {
        debug_assert!(len <= self.n);
        debug_assert!(start + len as u64 <= self.head && start + self.n as u64 >= self.head);
        let i = (start as usize) & (self.n - 1);
        &self.buf[i..i + len]
    }
}
