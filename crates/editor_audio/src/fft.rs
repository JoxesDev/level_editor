//! Small in-place radix-2 FFT shared by the audio analyses.

#[derive(Clone, Copy, Default)]
pub struct Complex {
    pub re: f32,
    pub im: f32,
}

/// `values.len()` must be a power of two and `roots` hold half as many
/// factors `exp(-2πi·k/n)`.
pub fn transform(values: &mut [Complex], roots: &[Complex]) {
    let n = values.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            values.swap(i, j);
        }
    }
    let mut size = 2;
    while size <= n {
        let half = size / 2;
        let stride = n / size;
        for base in (0..n).step_by(size) {
            for k in 0..half {
                let a = values[base + k];
                let b = values[base + k + half];
                let w = roots[k * stride];
                let re = b.re * w.re - b.im * w.im;
                let im = b.re * w.im + b.im * w.re;
                values[base + k] = Complex {
                    re: a.re + re,
                    im: a.im + im,
                };
                values[base + k + half] = Complex {
                    re: a.re - re,
                    im: a.im - im,
                };
            }
        }
        size *= 2;
    }
}
