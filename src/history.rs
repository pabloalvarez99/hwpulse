/// Fixed-size ring buffer for sparkline charts.
#[derive(Clone, Debug)]
pub struct Ring {
    data: Vec<f32>,
    cap: usize,
    head: usize,
    len: usize,
}

impl Ring {
    pub fn new(cap: usize) -> Self {
        Self {
            data: vec![0.0; cap],
            cap: cap.max(1),
            head: 0,
            len: 0,
        }
    }

    pub fn push(&mut self, v: f32) {
        self.data[self.head] = v;
        self.head = (self.head + 1) % self.cap;
        if self.len < self.cap {
            self.len += 1;
        }
    }

    pub fn as_ordered(&self) -> Vec<f32> {
        if self.len == 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(self.len);
        let start = if self.len < self.cap {
            0
        } else {
            self.head
        };
        for i in 0..self.len {
            out.push(self.data[(start + i) % self.cap]);
        }
        out
    }

    pub fn last(&self) -> Option<f32> {
        if self.len == 0 {
            None
        } else {
            let idx = if self.head == 0 {
                self.cap - 1
            } else {
                self.head - 1
            };
            Some(self.data[idx])
        }
    }
}
