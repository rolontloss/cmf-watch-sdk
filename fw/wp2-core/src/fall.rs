//! Hard-fall detector over the accelerometer's samples (25 a second, mg, the stock's watch axes). The background
//! fall watch (the resident, fw/wp2-resident) runs it on every stock batch; the Fall alert app ships the same logic
//! for its foreground watch (fmctools/apps, apps/fall-alert/src/detect.rs). Keep the two in step.
//!
//! Samples come 25 a second. A hard fall is four things in a row:
//!
//! 1. **Free fall**: the acceleration's size drops under [`FREE_MG`] for at least [`FREE_SAMPLES`] samples in a row.
//! 2. **Impact**: within [`IMPACT_SAMPLES`] after the free fall ends, a sample of at least [`IMPACT_MG`].
//! 3. **Stillness**: after [`SETTLE_SAMPLES`] without another impact, [`STILL_SAMPLES`] samples in a row stay within
//!    [`STILL_MG`] of 1 g, each axis within [`DRIFT_MG`] of where the stillness began. Moving again (getting up,
//!    walking on) clears it.
//! 4. **A new posture**: gravity, seen from the watch, points at least 40 degrees away from where it pointed
//!    the last time the wrist was calm before the free fall. A jump ends standing the way it started, a watch dropped
//!    face up lands face up; someone on the floor has the arm in another position.
//!
//! Known limits, covered by the tests: a watch that is not worn, dropped from a height and landing in another
//! position, looks like a fall (the countdown is there for that). A fall without a free fall (sliding down a wall,
//! a slow collapse), a soft one, and one after which the person keeps moving are not detected.

/// Under this, the watch is falling freely (1 g = 1000 mg).
pub const FREE_MG: i32 = 600;
/// That long at least: 120 ms.
pub const FREE_SAMPLES: u16 = 3;
/// The impact: 2.5 g or more.
pub const IMPACT_MG: i32 = 2500;
/// The impact comes within 1 s after the free fall.
pub const IMPACT_SAMPLES: u16 = 25;
/// Bounces and the arm settling: 1 s after the last impact.
pub const SETTLE_SAMPLES: u16 = 25;
/// Then 2 s without moving.
pub const STILL_SAMPLES: u16 = 50;
/// "Not moving": the size stays within this of 1 g (breathing, a twitch).
pub const STILL_MG: i32 = 300;
/// "Not moving": no axis moves further than this from the first still sample (an arm swinging while walking does).
pub const DRIFT_MG: i32 = 400;
/// "Calm" for the posture before the fall: within this of 1 g.
const CALM_MG: i32 = 150;
/// Least change of posture: cos(40°) × 1000.
const TURN_COS_MILLI: i64 = 766;

/// The size of an acceleration in mg.
pub fn size(a: [i16; 3]) -> i32 {
    let sq: i64 = a.iter().map(|&v| i64::from(v) * i64::from(v)).sum();
    isqrt(sq as u64) as i32
}

fn isqrt(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = x.div_ceil(2);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// Waiting for a free fall.
    Idle,
    /// Under [`FREE_MG`] for `n` samples.
    Free { n: u16 },
    /// Free fall over; waiting `left` samples for the impact.
    Impact { left: u16 },
    /// Impact seen; `left` samples until the stillness check starts.
    Settle { left: u16 },
    /// Checking stillness: `n` still samples so far.
    Still { n: u16 },
}

/// Feed it every sample with [`Detector::feed`]; `true` once per hard fall.
#[derive(Clone, Copy, Debug)]
pub struct Detector {
    phase: Phase,
    /// Gravity while calm, 16 times the mean (a running average).
    calm: [i32; 3],
    calm_ok: bool,
    /// The calm gravity when the free fall began.
    before: [i32; 3],
    before_ok: bool,
    /// Sum of the still samples, and the first of them.
    after: [i32; 3],
    first: [i32; 3],
}

impl Default for Detector {
    fn default() -> Self {
        Detector::new()
    }
}

impl Detector {
    pub const fn new() -> Detector {
        Detector {
            phase: Phase::Idle,
            calm: [0; 3],
            calm_ok: false,
            before: [0; 3],
            before_ok: false,
            after: [0; 3],
            first: [0; 3],
        }
    }

    #[cfg(test)]
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Samples were lost (the app was paused, a batch missed): drop a fall in progress, keep the posture.
    pub fn gap(&mut self) {
        self.phase = Phase::Idle;
    }

    /// One sample; `true` when it completes a hard fall.
    pub fn feed(&mut self, a: [i16; 3]) -> bool {
        let g = size(a);
        let v = [i32::from(a[0]), i32::from(a[1]), i32::from(a[2])];
        self.phase = match self.phase {
            Phase::Idle | Phase::Free { .. } if g < FREE_MG => {
                let n = match self.phase {
                    Phase::Free { n } => n.saturating_add(1),
                    _ => {
                        self.before = self.calm;
                        self.before_ok = self.calm_ok;
                        1
                    }
                };
                Phase::Free { n }
            }
            Phase::Free { n } if n >= FREE_SAMPLES => {
                if g >= IMPACT_MG {
                    Phase::Settle { left: SETTLE_SAMPLES }
                } else {
                    Phase::Impact { left: IMPACT_SAMPLES - 1 }
                }
            }
            Phase::Free { .. } => Phase::Idle,
            Phase::Impact { .. } if g >= IMPACT_MG => Phase::Settle { left: SETTLE_SAMPLES },
            // a second dip before the impact: still the same fall
            Phase::Impact { left } if left > 0 => Phase::Impact { left: left - 1 },
            Phase::Impact { .. } => Phase::Idle,
            Phase::Settle { .. } if g >= IMPACT_MG => Phase::Settle { left: SETTLE_SAMPLES },
            Phase::Settle { left } if left > 1 => Phase::Settle { left: left - 1 },
            Phase::Settle { .. } => {
                self.after = [0; 3];
                Phase::Still { n: 0 }
            }
            Phase::Still { n } => {
                if n == 0 {
                    self.first = v;
                }
                let drift = v.iter().zip(self.first).any(|(x, f)| (x - f).abs() > DRIFT_MG);
                if (g - 1000).abs() > STILL_MG || drift {
                    Phase::Idle
                } else {
                    for (s, x) in self.after.iter_mut().zip(v) {
                        *s += x;
                    }
                    if n + 1 >= STILL_SAMPLES {
                        let fell = self.turned();
                        self.phase = Phase::Idle;
                        return fell;
                    }
                    Phase::Still { n: n + 1 }
                }
            }
            Phase::Idle => Phase::Idle,
        };
        if self.phase == Phase::Idle && (g - 1000).abs() <= CALM_MG {
            if self.calm_ok {
                for (c, x) in self.calm.iter_mut().zip(v) {
                    // 16 × mean, 1/8 of the new sample
                    *c += (16 * x - *c) / 8;
                }
            } else {
                self.calm = v.map(|x| 16 * x);
                self.calm_ok = true;
            }
        }
        false
    }

    /// The posture changed by at least 40 degrees. Without a calm posture before (just opened, moving all along)
    /// a fall counts: a missed fall is worse than a question.
    fn turned(&self) -> bool {
        if !self.before_ok {
            return true;
        }
        let a = self.before.map(i64::from);
        let b = self.after.map(i64::from);
        let dot: i64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
        let len = |v: [i64; 3]| isqrt(v.iter().map(|x| (x * x) as u64).sum()) as i64;
        let (la, lb) = (len(a), len(b));
        if la == 0 || lb == 0 {
            return true;
        }
        // cos < cos(40°), in i128 so the product of three sums of 50 samples cannot overflow
        i128::from(dot) * 1000 < i128::from(TURN_COS_MILLI) * i128::from(la) * i128::from(lb)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Samples per second.
    const RATE: u32 = 25;

    /// A fake sensor: deterministic noise on top of what the scenario says.
    struct Stream {
        out: Vec<[i16; 3]>,
        seed: u32,
    }

    impl Stream {
        fn new(seed: u32) -> Stream {
            Stream { out: Vec::new(), seed }
        }

        fn noise(&mut self, mg: i32) -> i32 {
            self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if mg == 0 { 0 } else { (self.seed >> 8) as i32 % (2 * mg + 1) - mg }
        }

        /// `n` samples around `v`, `mg` of noise on each axis.
        fn hold(&mut self, v: [i32; 3], n: usize, mg: i32) -> &mut Self {
            for _ in 0..n {
                let s = [0, 1, 2].map(|i| (v[i] + self.noise(mg)).clamp(-8000, 8000) as i16);
                self.out.push(s);
            }
            self
        }

        /// One sample each, exactly as given.
        fn seq(&mut self, vs: &[[i32; 3]]) -> &mut Self {
            for v in vs {
                self.hold(*v, 1, 0);
            }
            self
        }

        /// Walking: 1 g along `g` with the arm swinging, about 2 steps a second.
        fn walk(&mut self, g: [i32; 3], seconds: usize) -> &mut Self {
            for i in 0..seconds * RATE as usize {
                let swing = [0, 250, 400, 250, 0, -250, -400, -250, 0, 150, 300, 150][i % 12];
                self.hold([g[0] + swing / 2, g[1] + swing, g[2] - swing / 3], 1, 60);
            }
            self
        }

        fn falls(&self) -> usize {
            let mut d = Detector::new();
            self.out.iter().filter(|&&a| d.feed(a)).count()
        }
    }

    /// Standing, arm down: gravity along the arm.
    const HANGING: [i32; 3] = [60, -980, 150];
    /// The forearm flat on the floor, face up.
    const ON_FLOOR_UP: [i32; 3] = [50, 120, 990];
    /// On the side, the arm under the body.
    const ON_SIDE: [i32; 3] = [-950, 100, -250];
    /// Looking at the watch: face up.
    const LOOKING: [i32; 3] = [0, 150, 990];

    #[test]
    fn size_is_the_length() {
        assert_eq!(size([0, 0, 1000]), 1000);
        assert_eq!(size([300, 400, 0]), 500);
        assert_eq!(size([-8000, -8000, -8000]), 13856);
    }

    #[test]
    fn trip_forward_onto_the_floor() {
        let mut s = Stream::new(1);
        s.walk(HANGING, 4)
            // stumble, then the wrist falls with the body: 360 ms well under 1 g
            .seq(&[[300, -1300, 400], [200, -700, 300]])
            .seq(&[[100, -350, 200], [50, -250, 150], [0, -200, 200], [0, -150, 250], [50, -150, 300],
                   [50, -200, 250], [0, -250, 200], [30, -300, 200], [40, -350, 250]])
            // the hand hits the floor, one bounce
            .seq(&[[800, 1500, 4100], [300, 600, 2600], [100, 200, 1400], [50, 150, 900]])
            .hold(ON_FLOOR_UP, 6 * RATE as usize, 40);
        assert_eq!(s.falls(), 1);
    }

    #[test]
    fn sideways_fall_short_free_fall() {
        let mut s = Stream::new(2);
        s.walk(HANGING, 3)
            .seq(&[[-200, -500, 200], [-300, -450, 150], [-250, -500, 100], [-350, -550, 100]])
            .seq(&[[-3100, 300, -600], [-1500, 200, -300]])
            .hold(ON_SIDE, 5 * RATE as usize, 50);
        assert_eq!(s.falls(), 1);
    }

    #[test]
    fn fall_from_a_ladder() {
        let mut s = Stream::new(3);
        // reaching up: arm raised, then gravity the other way along the arm
        s.hold([0, 980, 150], 5 * RATE as usize, 30)
            .hold([0, 30, 20], 12, 30)
            .seq(&[[5000, -4000, 8000], [2000, -1000, 3000], [400, 300, 1500]])
            .hold(ON_SIDE, 5 * RATE as usize, 40);
        assert_eq!(s.falls(), 1);
    }

    #[test]
    fn fall_then_lying_and_breathing() {
        let mut s = Stream::new(4);
        s.walk(HANGING, 3).hold([0, -300, 200], 6, 40).seq(&[[1200, 2000, 3500]]);
        // a slow swell of 150 mg on top of the posture, about 15 breaths a minute
        for i in 0..8 * RATE as i32 {
            let breath = [0, 60, 120, 150, 120, 60, 0, -60, -120, -150, -120, -60][(i / 8 % 12) as usize];
            s.hold([ON_FLOOR_UP[0], ON_FLOOR_UP[1], ON_FLOOR_UP[2] + breath], 1, 30);
        }
        assert_eq!(s.falls(), 1);
    }

    #[test]
    fn right_after_opening_the_app() {
        // no calm posture seen yet: a fall still counts
        let mut s = Stream::new(5);
        s.hold([0, -200, 100], 5, 30).seq(&[[2000, 2000, 3000]]).hold(ON_SIDE, 4 * RATE as usize, 30);
        assert_eq!(s.falls(), 1);
    }

    #[test]
    fn one_alert_per_fall() {
        let mut s = Stream::new(6);
        s.walk(HANGING, 3).hold([0, -300, 200], 6, 40).seq(&[[1200, 2000, 3500]])
            .hold(ON_FLOOR_UP, 30 * RATE as usize, 30);
        assert_eq!(s.falls(), 1, "lying still for 30 s is one fall");
    }

    #[test]
    fn sitting_down_hard() {
        let mut s = Stream::new(10);
        s.walk(HANGING, 3)
            // dropping into the chair: lighter, but not free
            .hold([50, -620, 200], 6, 40)
            .seq(&[[300, -1900, 600], [200, -1500, 500], [100, -1100, 300]])
            // hands in the lap, still
            .hold([200, -300, 950], 6 * RATE as usize, 30);
        assert_eq!(s.falls(), 0);
    }

    #[test]
    fn plopping_onto_a_sofa() {
        // a real short free fall onto something soft: no impact of 2.5 g
        let mut s = Stream::new(11);
        s.walk(HANGING, 3).hold([0, -350, 100], 6, 40).seq(&[[300, -2100, 700], [100, -1300, 300]])
            .hold([200, -300, 950], 6 * RATE as usize, 30);
        assert_eq!(s.falls(), 0);
    }

    #[test]
    fn clapping() {
        let mut s = Stream::new(12);
        s.walk(HANGING, 2);
        // hands in front, palms together about 3 times a second: each clap is a sharp stop after a fast swing
        for _ in 0..30 {
            s.seq(&[[900, -200, 400], [1300, -300, 500], [450, -100, 200], [6200, -800, 1500], [2400, -400, 800],
                     [1100, -200, 400], [700, -300, 600], [900, -400, 500]]);
        }
        // and the arms back down
        s.hold(HANGING, 5 * RATE as usize, 30);
        assert_eq!(s.falls(), 0);
    }

    #[test]
    fn clapping_then_holding_the_hands_together() {
        let mut s = Stream::new(13);
        s.walk(HANGING, 2);
        for _ in 0..30 {
            s.seq(&[[900, -200, 400], [1300, -300, 500], [450, -100, 200], [6200, -800, 1500], [2400, -400, 800],
                     [1100, -200, 400], [700, -300, 600], [900, -400, 500]]);
        }
        s.hold([980, -100, 150], 5 * RATE as usize, 30);
        assert_eq!(s.falls(), 0, "a clap's dip is one sample, not a free fall");
    }

    #[test]
    fn a_jump() {
        let mut s = Stream::new(14);
        s.hold(HANGING, 3 * RATE as usize, 30)
            // crouch, push off, in the air for 320 ms, land, stand
            .hold([100, -1400, 200], 4, 40)
            .seq(&[[200, -2300, 300]])
            .hold([20, -80, 30], 8, 30)
            .seq(&[[500, -4800, 900], [200, -2100, 400], [100, -1200, 200]])
            .hold(HANGING, 6 * RATE as usize, 30);
        assert_eq!(s.falls(), 0);
    }

    #[test]
    fn jumping_jacks() {
        let mut s = Stream::new(15);
        s.hold(HANGING, 2 * RATE as usize, 30);
        for _ in 0..20 {
            s.hold([0, 900, 100], 3, 60).hold([0, 100, 50], 4, 40).seq(&[[0, -3200, 400], [0, -1500, 200]])
                .hold(HANGING, 4, 60);
        }
        s.hold(HANGING, 5 * RATE as usize, 30);
        assert_eq!(s.falls(), 0);
    }

    #[test]
    fn running_then_stopping() {
        let mut s = Stream::new(16);
        s.hold(HANGING, 2 * RATE as usize, 30);
        // 3 strides a second: a light flight phase, a 3 g landing, the arm pumping
        for _ in 0..90 {
            s.hold([300, -400, 300], 3, 80).seq(&[[600, -3100, 800], [400, -1700, 500]]).hold([-300, -1200, 100], 3, 80);
        }
        s.hold(HANGING, 6 * RATE as usize, 30);
        assert_eq!(s.falls(), 0);
    }

    #[test]
    fn watch_dropped_on_a_table_face_up() {
        // taken off, held face up, slips from 1 m: real free fall, a hard knock, then dead still face up
        let mut s = Stream::new(17);
        s.hold(LOOKING, 3 * RATE as usize, 40)
            .hold([0, 0, 0], 11, 15)
            .seq(&[[400, -900, 7800], [100, 200, 1900], [0, 100, 600], [0, 50, 1300], [0, 0, 1050]])
            .hold([0, 0, 1000], 6 * RATE as usize, 4);
        assert_eq!(s.falls(), 0);
    }

    #[test]
    fn watch_put_down_on_a_table() {
        let mut s = Stream::new(18);
        s.hold(LOOKING, 3 * RATE as usize, 40).hold([0, 0, 400], 2, 20).seq(&[[0, 0, 2100], [0, 0, 900]])
            .hold([0, 0, 1000], 6 * RATE as usize, 4);
        assert_eq!(s.falls(), 0);
    }

    #[test]
    fn known_limit_dropped_watch_lands_face_down() {
        // not worn, and it turned over on the way down: this asks "Are you OK?" (a tap cancels)
        let mut s = Stream::new(19);
        s.hold(LOOKING, 3 * RATE as usize, 40)
            .hold([0, 0, 0], 11, 15)
            .seq(&[[400, -900, -7800], [100, 200, -1900]])
            .hold([0, 0, -1000], 6 * RATE as usize, 4);
        assert_eq!(s.falls(), 1);
    }

    #[test]
    fn known_limit_getting_up_at_once() {
        let mut s = Stream::new(20);
        s.walk(HANGING, 3).hold([0, -300, 200], 6, 40).seq(&[[1200, 2000, 3500]]).hold(ON_FLOOR_UP, RATE as usize, 30)
            .walk(HANGING, 5);
        assert_eq!(s.falls(), 0, "moving again within 3 s of the impact: no alert");
    }

    #[test]
    fn known_limit_slow_collapse() {
        let mut s = Stream::new(21);
        s.walk(HANGING, 3);
        for i in 0..40 {
            s.hold([i * 25, -980 + i * 27, 150 + i * 20], 1, 30);
        }
        s.hold(ON_FLOOR_UP, 6 * RATE as usize, 30);
        assert_eq!(s.falls(), 0, "no free fall, no impact: not a hard fall");
    }

    #[test]
    fn stumble_caught_on_a_railing() {
        // a real dip and a hard knock, but then walking on with the hand on the rail: moving, not lying still
        let mut s = Stream::new(23);
        s.walk(HANGING, 3).hold([0, -300, 200], 5, 40).seq(&[[2600, -1200, 900], [1500, -800, 500]])
            .walk([900, -300, 300], 6);
        assert_eq!(s.falls(), 0);
    }

    #[test]
    fn lying_down_in_bed() {
        let mut s = Stream::new(22);
        s.walk(HANGING, 3).hold([300, -700, 600], 10, 50).seq(&[[200, 300, 1400]]).hold(ON_FLOOR_UP, 8 * RATE as usize, 20);
        assert_eq!(s.falls(), 0);
    }

    #[test]
    fn a_gap_drops_a_fall_in_progress() {
        let mut d = Detector::new();
        for _ in 0..4 {
            d.feed([0, -200, 100]);
        }
        assert!(matches!(d.phase(), Phase::Free { .. }));
        d.gap();
        assert_eq!(d.phase(), Phase::Idle);
    }
}
