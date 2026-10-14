//! A small iterative radix-2 FFT (complex, in place) with precomputed twiddle factors.

/// FFT plan for a fixed power-of-two size.
#[derive(Debug, Clone)]
pub struct Fft {
    n: usize,
    cos: Vec<f32>,
    sin: Vec<f32>,
    bitrev: Vec<u32>,
}

impl Fft {
    /// Plans an FFT of size `n`; sizes that are not a power of two are rounded up (minimum 2).
    #[must_use]
    pub fn new(n: usize) -> Self {
        let n = n.max(2).next_power_of_two();
        let bits = n.trailing_zeros();
        let bitrev = (0..n as u32).map(|i| i.reverse_bits() >> (32 - bits)).collect();
        let (cos, sin) = (0..n / 2)
            .map(|k| {
                let a = -2.0 * std::f64::consts::PI * k as f64 / n as f64;
                (a.cos() as f32, a.sin() as f32)
            })
            .unzip();
        Self { n, cos, sin, bitrev }
    }

    /// The transform size.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.n
    }

    /// Always false (an FFT has at least two points).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        false
    }

    /// Forward transform of `re`/`im` (both of length [`Self::len`]) in place.
    pub fn forward(&self, re: &mut [f32], im: &mut [f32]) {
        let n = self.n;
        if re.len() != n || im.len() != n {
            return;
        }
        for i in 0..n {
            let j = self.bitrev[i] as usize;
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut size = 2;
        while size <= n {
            let half = size / 2;
            let step = n / size;
            for start in (0..n).step_by(size) {
                for k in 0..half {
                    let (wr, wi) = (self.cos[k * step], self.sin[k * step]);
                    let (a, b) = (start + k, start + k + half);
                    let tr = re[b] * wr - im[b] * wi;
                    let ti = re[b] * wi + im[b] * wr;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            size *= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Naive DFT for comparison.
    fn dft(x: &[f32]) -> Vec<(f32, f32)> {
        let n = x.len();
        (0..n)
            .map(|k| {
                let (mut r, mut i) = (0.0f64, 0.0f64);
                for (t, v) in x.iter().enumerate() {
                    let a = -2.0 * std::f64::consts::PI * (k * t) as f64 / n as f64;
                    r += f64::from(*v) * a.cos();
                    i += f64::from(*v) * a.sin();
                }
                (r as f32, i as f32)
            })
            .collect()
    }

    #[test]
    fn matches_naive_dft() {
        let fft = Fft::new(64);
        let x: Vec<f32> = (0..64).map(|i| ((i * 7 % 13) as f32 - 6.0) / 6.0).collect();
        let mut re = x.clone();
        let mut im = vec![0.0; 64];
        fft.forward(&mut re, &mut im);
        for (k, (r, i)) in dft(&x).into_iter().enumerate() {
            assert!((re[k] - r).abs() < 1e-3 && (im[k] - i).abs() < 1e-3, "bin {k}");
        }
    }

    #[test]
    fn sizes_and_mismatched_buffers() {
        assert_eq!(Fft::new(1000).len(), 1024);
        assert_eq!(Fft::new(0).len(), 2);
        let fft = Fft::new(8);
        let mut re = vec![1.0; 4];
        let mut im = vec![0.0; 4];
        fft.forward(&mut re, &mut im); // ignored, must not panic
        assert_eq!(re, vec![1.0; 4]);
    }
}
