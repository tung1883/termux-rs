//! Byte-scan kernels for the terminal hot path.
//!
//! * [`find_special`]: index of first byte that is a C0 control (<0x20), DEL (0x7F) or >= 0x80.
//!   Everything before it is printable ASCII.
//! * [`find_control`]: index of first C0 control or DEL (bytes >= 0x80 are *not* special).
//!
//! Scalar versions (`*_scalar`) are the correctness oracle.

#[inline(always)]
fn special(b: u8) -> bool {
    !(0x20..0x7F).contains(&b)
}
#[inline(always)]
fn control(b: u8) -> bool {
    b < 0x20 || b == 0x7F
}

pub fn find_special_scalar(buf: &[u8]) -> usize {
    buf.iter().position(|&b| special(b)).unwrap_or(buf.len())
}
pub fn find_control_scalar(buf: &[u8]) -> usize {
    buf.iter().position(|&b| control(b)).unwrap_or(buf.len())
}

#[inline]
pub fn find_special(buf: &[u8]) -> usize {
    scan::<true>(buf)
}
#[inline]
pub fn find_control(buf: &[u8]) -> usize {
    scan::<false>(buf)
}

#[inline]
fn scan<const HIGH: bool>(buf: &[u8]) -> usize {
    #[cfg(feature = "force-scalar")]
    {
        return if HIGH { find_special_scalar(buf) } else { find_control_scalar(buf) };
    }
    #[cfg(all(target_arch = "x86_64", not(feature = "force-scalar")))]
    {
        if is_x86_feature_detected!("avx2") {
            return unsafe { x86::avx2::<HIGH>(buf) };
        }
        return unsafe { x86::sse2::<HIGH>(buf) };
    }
    #[cfg(all(target_arch = "aarch64", not(feature = "force-scalar")))]
    {
        return unsafe { arm::neon::<HIGH>(buf) };
    }
    #[allow(unreachable_code)]
    {
        if HIGH { find_special_scalar(buf) } else { find_control_scalar(buf) }
    }
}

#[cfg(target_arch = "x86_64")]
mod x86 {
    use super::*;
    use core::arch::x86_64::*;

    #[target_feature(enable = "avx2")]
    pub unsafe fn avx2<const HIGH: bool>(buf: &[u8]) -> usize {
        let p = buf.as_ptr();
        let n = buf.len();
        let mut i = 0;
        let c20 = _mm256_set1_epi8(0x20);
        let c1f = _mm256_set1_epi8(0x1F);
        let c7f = _mm256_set1_epi8(0x7F);
        while i + 32 <= n {
            let x = _mm256_loadu_si256(p.add(i) as *const __m256i);
            let lt = if HIGH {
                _mm256_cmpgt_epi8(c20, x) // signed: also true for >= 0x80
            } else {
                _mm256_cmpeq_epi8(_mm256_min_epu8(x, c1f), x) // unsigned x <= 0x1F
            };
            let m = _mm256_movemask_epi8(_mm256_or_si256(lt, _mm256_cmpeq_epi8(x, c7f))) as u32;
            if m != 0 {
                return i + m.trailing_zeros() as usize;
            }
            i += 32;
        }
        i + sse2::<HIGH>(&buf[i..])
    }

    #[target_feature(enable = "sse2")]
    pub unsafe fn sse2<const HIGH: bool>(buf: &[u8]) -> usize {
        let p = buf.as_ptr();
        let n = buf.len();
        let mut i = 0;
        let c20 = _mm_set1_epi8(0x20);
        let c1f = _mm_set1_epi8(0x1F);
        let c7f = _mm_set1_epi8(0x7F);
        while i + 16 <= n {
            let x = _mm_loadu_si128(p.add(i) as *const __m128i);
            let lt = if HIGH {
                _mm_cmpgt_epi8(c20, x)
            } else {
                _mm_cmpeq_epi8(_mm_min_epu8(x, c1f), x)
            };
            let m = _mm_movemask_epi8(_mm_or_si128(lt, _mm_cmpeq_epi8(x, c7f))) as u32;
            if m != 0 {
                return i + m.trailing_zeros() as usize;
            }
            i += 16;
        }
        while i < n {
            let b = *p.add(i);
            if (HIGH && special(b)) || (!HIGH && control(b)) {
                return i;
            }
            i += 1;
        }
        n
    }
}

#[cfg(target_arch = "aarch64")]
mod arm {
    use super::*;
    use core::arch::aarch64::*;

    #[target_feature(enable = "neon")]
    pub unsafe fn neon<const HIGH: bool>(buf: &[u8]) -> usize {
        let p = buf.as_ptr();
        let n = buf.len();
        let mut i = 0;
        let c20 = vdupq_n_u8(0x20);
        let c7f = vdupq_n_u8(0x7F);
        let c80 = vdupq_n_u8(0x80);
        while i + 16 <= n {
            let x = vld1q_u8(p.add(i));
            let mut m = vorrq_u8(vcltq_u8(x, c20), vceqq_u8(x, c7f));
            if HIGH {
                m = vorrq_u8(m, vcgeq_u8(x, c80));
            }
            let nib = vshrn_n_u16::<4>(vreinterpretq_u16_u8(m));
            let bits = vget_lane_u64::<0>(vreinterpret_u64_u8(nib));
            if bits != 0 {
                return i + (bits.trailing_zeros() / 4) as usize;
            }
            i += 16;
        }
        while i < n {
            let b = *p.add(i);
            if (HIGH && special(b)) || (!HIGH && control(b)) {
                return i;
            }
            i += 1;
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545F4914F6CDD1D)
        }
    }

    #[test]
    fn matches_scalar_every_position_and_class() {
        // plain printable buffer with one "interesting" byte at every position
        for len in 0..140 {
            for &odd in &[0x00u8, 0x1B, 0x1F, 0x7F, 0x80, 0xC3, 0xFF, 0x20, 0x7E] {
                for pos in 0..len {
                    let mut v = vec![b'a'; len];
                    v[pos] = odd;
                    assert_eq!(find_special(&v), find_special_scalar(&v), "len={len} pos={pos} b={odd:#x}");
                    assert_eq!(find_control(&v), find_control_scalar(&v), "len={len} pos={pos} b={odd:#x}");
                }
            }
            let v = vec![b'z'; len];
            assert_eq!(find_special(&v), len);
            assert_eq!(find_control(&v), len);
        }
    }

    #[test]
    fn matches_scalar_random_and_unaligned() {
        let mut r = Rng(1234567);
        let data: Vec<u8> = (0..4096).map(|_| r.next() as u8).collect();
        for off in 0..40 {
            for end in (off..data.len()).step_by(37) {
                let s = &data[off..end];
                assert_eq!(find_special(s), find_special_scalar(s));
                assert_eq!(find_control(s), find_control_scalar(s));
            }
        }
    }
}
