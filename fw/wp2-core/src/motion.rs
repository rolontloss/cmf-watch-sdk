//! Motion for apps (docs/abi-1.4.md, "Motion"): the stock's own accelerometer batches, and on the Watch 3 Pro its
//! gyroscope, in watch axes and integer units. The accelerometer always runs (the stock counts steps with it); the
//! loader only switches the gyroscope.
use crate::events::{Event, MOTION};
pub use crate::heart::Heart as Hold;

/// SENSOR record values (lvcmd::sensor).
pub const SENSOR_ACCEL: u8 = 3;
pub const SENSOR_GYRO: u8 = 4;
/// Samples in one stock batch: half of the driver's DMA ring, on both models.
pub const SAMPLES: usize = 5;
/// MOTION record payload: ms u32, count u8, gyro u8 (1 = the gyro values are real), 2 reserved, then SAMPLES times
/// ax ay az (mg) gx gy gz (0.1 deg/s), i16 (LE).
pub const LEN: usize = 8 + SAMPLES * 12;
/// The driver's batch descriptor: u32 HEADER, u16 sample size, u16 count, u32 samples, u32, u32 ms.
pub const DESC_LEN: usize = 0x14;
const HEADER: u32 = 0x0028_0100;

/// Where a batch lies and what it holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Desc {
    pub ptr: u32,
    /// bytes per sample: 6 = the Watch Pro 2's STK8321, 12 = the Watch 3 Pro's accelerometer and gyroscope
    pub size: usize,
    pub count: usize,
    pub ms: u32,
}

/// The descriptor's fields, or `None` before the first batch and for anything that is not a motion batch.
pub fn desc(raw: &[u8; DESC_LEN]) -> Option<Desc> {
    let w = |o: usize| u32::from_le_bytes([raw[o], raw[o + 1], raw[o + 2], raw[o + 3]]);
    let d = Desc { ptr: w(8), size: (w(4) & 0xFFFF) as usize, count: (w(4) >> 16) as usize, ms: w(16) };
    let ram = (0x2FF0_0000..0x3880_0000).contains(&d.ptr);
    (w(0) == HEADER && matches!(d.size, 6 | 12) && (1..=SAMPLES).contains(&d.count) && ram).then_some(d)
}

/// Raw samples to the record's payload. The axes and scales are those of the stock's own conversion (0x10102EF0 on
/// the Watch Pro 2, 0x10108120 on the Watch 3 Pro), `zero` its stored calibration there (accel x y z, gyro x y z, in
/// raw units). `gyro`: the gyroscope runs; otherwise its values are stale and the app gets 0.
pub fn payload(d: &Desc, raw: &[u8], zero: &[i16; 6], gyro: bool) -> [u8; LEN] {
    let mut out = [0u8; LEN];
    let gyro = gyro && d.size == 12;
    out[..4].copy_from_slice(&d.ms.to_le_bytes());
    out[5] = gyro.into();
    let mut n = 0;
    for (s, o) in raw.chunks_exact(d.size).take(d.count.min(SAMPLES)).zip(out[8..].chunks_exact_mut(12)) {
        let r = |i: usize| i32::from(i16::from_le_bytes([s[2 * i], s[2 * i + 1]]));
        let v = if d.size == 6 {
            // 12 bits, left-aligned, 4096 steps per g once aligned
            let mg = |i: usize| div(r(i) & !0xF, 1000, 4096);
            [mg(1), mg(0), -mg(2), 0, 0, 0]
        } else {
            let mg = |i: usize| div(r(3 + i) - i32::from(zero[i]), 244, 1000); // 0.244 mg per step
            let dps = |i: usize| if gyro { div(r(i) - i32::from(zero[3 + i]), 7, 10) } else { 0 }; // 0.07 deg/s
            [-mg(1), mg(0), mg(2), -dps(1), dps(0), dps(2)]
        };
        for (b, v) in o.chunks_exact_mut(2).zip(v) {
            b.copy_from_slice(&(v.clamp(i16::MIN.into(), i16::MAX.into()) as i16).to_le_bytes());
        }
        n += 1;
    }
    out[4] = n;
    out
}

/// v * num / den, rounded half away from zero.
fn div(v: i32, num: i32, den: i32) -> i32 {
    let p = v * num;
    (p + if p < 0 { -den / 2 } else { den / 2 }) / den
}

/// MOTION event: the newest sample's acceleration, `x` `y` `delta` = X Y Z in mg.
pub fn event(p: &[u8; LEN]) -> Event {
    let o = 8 + 12 * usize::from(p[4].saturating_sub(1));
    let v = |i: usize| i16::from_le_bytes([p[o + i], p[o + i + 1]]);
    Event { kind: MOTION, x: v(0), y: v(2), delta: v(4), ..Event::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn descriptor(size: u16, count: u16, ptr: u32, ms: u32) -> [u8; DESC_LEN] {
        let mut r = [0u8; DESC_LEN];
        r[..4].copy_from_slice(&HEADER.to_le_bytes());
        r[4..6].copy_from_slice(&size.to_le_bytes());
        r[6..8].copy_from_slice(&count.to_le_bytes());
        r[8..12].copy_from_slice(&ptr.to_le_bytes());
        r[16..20].copy_from_slice(&ms.to_le_bytes());
        r
    }

    fn raw(v: &[i16]) -> Vec<u8> {
        v.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn batch(p: &[u8; LEN]) -> cmf_wp2_app::Motion {
        cmf_wp2_app::Motion::from_bytes(p)
    }

    #[test]
    fn descriptor_is_checked() {
        let d = desc(&descriptor(12, 5, 0x2FF1_A208, 86506)).unwrap();
        assert_eq!(d, Desc { ptr: 0x2FF1_A208, size: 12, count: 5, ms: 86506 });
        assert_eq!(desc(&[0; DESC_LEN]), None, "before the first batch");
        for bad in [descriptor(8, 5, 0x2FF1_A208, 1), descriptor(6, 6, 0x2FF1_A208, 1), descriptor(6, 0, 0x2FF1_A208, 1),
                    descriptor(6, 5, 0x1000_0000, 1)] {
            assert_eq!(desc(&bad), None);
        }
    }

    #[test]
    fn watch_pro_2_batch() {
        // the emulator's raw values for `a 100 -200 1000` and `a 500 300 -800`, and the stock's own result for them
        let d = desc(&descriptor(6, 2, 0x2FF1_87AC, 7)).unwrap();
        let p = payload(&d, &raw(&[-816, 400, -4096, 1216, 2048, 3264]), &[0; 6], true);
        let m = batch(&p);
        assert_eq!((m.ms, m.gyro, m.samples().len()), (7, false, 2), "no gyroscope on this watch");
        assert_eq!(m.samples()[0].accel, [98, -199, 1000]);
        assert_eq!(m.samples()[1].accel, [500, 297, -797]);
        assert_eq!(event(&p), Event { kind: MOTION, x: 500, y: 297, delta: -797, ..Event::default() });
    }

    #[test]
    fn watch_3_pro_batch() {
        // the emulator's raw values for `w 10000 20000 -30000`, `a 100 -200 1000`; stock: -19.95 9.94 -29.96 deg/s
        let d = desc(&descriptor(12, 1, 0x2FF1_A208, 9)).unwrap();
        let r = raw(&[142, 285, -428, 409, -819, 4098]);
        let m = batch(&payload(&d, &r, &[0; 6], true));
        assert_eq!(m.samples(), [cmf_wp2_app::MotionSample { accel: [200, 100, 1000], gyro: [-200, 99, -300] }]);
        assert!(m.gyro);
        let off = batch(&payload(&d, &r, &[0; 6], false));
        assert_eq!((off.gyro, off.samples()[0].gyro, off.samples()[0].accel), (false, [0; 3], [200, 100, 1000]));
        let zeroed = batch(&payload(&d, &r, &[409, -819, 0, 142, 285, -428], true));
        assert_eq!(zeroed.samples()[0], cmf_wp2_app::MotionSample { accel: [0, 0, 1000], gyro: [0; 3] });
    }

    #[test]
    fn extremes_fit() {
        let d = desc(&descriptor(12, 5, 0x2FF1_A208, 9)).unwrap();
        let m = batch(&payload(&d, &raw(&[i16::MIN; 30]), &[i16::MAX; 6], true));
        assert_eq!(m.samples()[4].accel, [15991, -15991, -15991]);
        assert_eq!(m.samples()[4].gyro[0], i16::MAX);
    }

    #[test]
    fn layout_matches_sdk() {
        assert_eq!((LEN, SAMPLES, MOTION), (cmf_wp2_app::MOTION_LEN, cmf_wp2_app::MOTION_SAMPLES, cmf_wp2_app::MOTION));
        assert_eq!(event(&[0; LEN]), Event { kind: MOTION, ..Event::default() });
    }
}
