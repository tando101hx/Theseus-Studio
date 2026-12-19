//! USB only. Process the existing two actuator channels, never the speaker.
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::HSTRING;

const DEFAULT_DB: f32 = 9.0;

fn startup_db() -> f32 {
    std::env::current_exe()
        .ok()
        .and_then(|p| Some(p.parent()?.join("DualSense-USB.txt")))
        .and_then(|p| {
            let m = p.metadata().ok()?;
            if !m.is_file() || m.len() > 64 {
                return None;
            }
            std::fs::read_to_string(p).ok()
        })
        .and_then(|s| s.trim_start_matches('\u{feff}').trim().parse::<f32>().ok())
        .filter(|n| (0.0..=10.0).contains(n))
        .unwrap_or(DEFAULT_DB)
}

#[derive(Default)]
struct Levels {
    samples: u64,
    active: u64,
    lifted: u64,
    before: f64,
    after: f64,
    peak_in: f32,
    peak_out: f32,
    raw: f32,
    motors: u16,
    full: u64,
}

pub(super) struct Detail {
    envelope: f32,
    decay: f32,
    fast: f32,
    fast_decay: f32,
    wide: f32,
    wide_target: f32,
    wide_step: f32,
    extra: f32,
    target: f32,
    step: f32,
    ramp: usize,
    levels: Levels,
    metering: bool,
}

fn extra(db: f32) -> f32 {
    10f32.powf(db.clamp(0.0, 10.0) / 20.0) - 1.0
}

impl Detail {
    pub(super) fn new(db: f32, rate: u32) -> Self {
        let a = extra(db);
        let wide = if db > 8.0 { 1.0 } else { 0.0 };
        Self {
            envelope: 0.0,
            decay: (-1.0 / (0.045 * rate.max(1) as f32)).exp(),
            fast: 0.0,
            fast_decay: (-1.0 / (0.012 * rate.max(1) as f32)).exp(),
            wide,
            wide_target: wide,
            wide_step: 0.0,
            extra: a,
            target: a,
            step: 0.0,
            ramp: 0,
            levels: Levels::default(),
            metering: false,
        }
    }
    fn switch(&mut self, db: f32) {
        self.target = extra(db);
        self.ramp = 480;
        self.wide_target = if db > 8.0 { 1.0 } else { 0.0 };
        self.wide_step = (self.wide_target - self.wide) / self.ramp as f32;
        self.step = (self.target - self.extra) / self.ramp as f32;
        self.levels = Levels::default();
    }
    pub(super) fn reset(&mut self) {
        self.envelope = 0.0;
        self.fast = 0.0;
        self.wide = self.wide_target;
        self.ramp = 0;
        self.extra = self.target;
    }
    // Distinguish missing PadHaptics from missing motor requests. No raw samples are retained.
    pub(super) fn sources(&mut self, frames: &[[f32; 2]], motors: (u16, u16)) {
        if !self.metering {
            return;
        }
        self.levels.motors = self.levels.motors.max(motors.0).max(motors.1);
        for &[left, right] in frames {
            self.levels.raw = self.levels.raw.max(left.abs()).max(right.abs());
        }
    }
    pub(super) fn apply(&mut self, channels: usize, out: &mut [f32]) {
        if channels < 4 || (self.extra == 0.0 && self.ramp == 0 && !self.metering) {
            return;
        }
        for frame in out.chunks_exact_mut(channels) {
            let pair = &mut frame[2..4];
            for v in pair.iter_mut() {
                if !v.is_finite() {
                    *v = 0.0;
                }
            }
            let peak = pair[0].abs().max(pair[1].abs());
            // Linked peak follower. Respond to impact peaks immediately, release over 45 ms.
            self.envelope = peak.max(self.envelope * self.decay);
            if self.envelope < 1e-8 {
                self.envelope = 0.0;
            }
            // The legacy peak follower can mask a whole stroke after a splash.
            // Keep both detectors hot for comparison switches, never use lookahead.
            self.fast = peak.max(self.fast * self.fast_decay);
            if self.fast < 1e-8 {
                self.fast = 0.0;
            }
            if self.ramp > 0 {
                self.ramp -= 1;
                self.wide = if self.ramp == 0 {
                    self.wide_target
                } else {
                    (self.wide + self.wide_step).clamp(0.0, 1.0)
                };
                self.extra = if self.ramp == 0 {
                    self.target
                } else {
                    self.extra + self.step
                };
            }
            // Profiles 0..8 retain R3 exactly. In 9/10 the unity point moves
            // from .32 to 1.0. For a <= 2.163, x(1+a(1-x)^2) is increasing
            // on [0,1] since its minimum slope is 1-a/3. The linked envelope
            // is >= x, so this also bounds the gain without hard clipping.
            let shape = |e: f32, t: f32| {
                let floor = ((e - 0.0005) * 400.0).clamp(0.0, 1.0);
                self.extra * floor * t * t
            };
            let legacy = shape(self.envelope, (1.0 - self.envelope / 0.32).max(0.0));
            let wide = shape(self.fast, (1.0 - self.fast).max(0.0));
            let gain = 1.0 + ((1.0 - self.wide) * legacy + self.wide * wide);
            if self.metering {
                let l = &mut self.levels;
                l.samples += 1;
                l.full += u64::from(peak >= 0.9999);
                l.active += u64::from(peak > 0.0005);
                l.lifted += u64::from(peak > 0.0005 && gain > 1.01);
                l.peak_in = l.peak_in.max(peak);
                l.peak_out = l.peak_out.max(peak * gain);
                let power = (pair[0] * pair[0] + pair[1] * pair[1]) as f64;
                l.before += power;
                l.after += power * f64::from(gain).powi(2);
            }
            pair[0] *= gain;
            pair[1] *= gain;
        }
    }
}

// Auto-reset events allow an in-scene comparison without keyboard hooks, file polling,
// new threads, or reinitialising the endpoint. A failed event never blocks playback.
struct Control(HANDLE, u8);
impl Drop for Control {
    fn drop(&mut self) {
        // SAFETY: owned exclusively by this object, created by CreateEventW.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub(super) struct Live {
    events: Vec<Control>,
    last: Instant,
    report: Instant,
    until: Option<Instant>,
    db: f32,
}
impl Live {
    pub(super) fn open(rate: u32) -> (Self, Detail) {
        let db = startup_db();
        let mut events = Vec::new();
        for value in [0, 3, 6, 8, 9, 10] {
            let name = HSTRING::from(format!("Local\\VODKA_DS4_{}_{}", std::process::id(), value));
            // SAFETY: no security attributes, name lives through this call.
            if let Ok(h) = unsafe { CreateEventW(None, false, false, &name) } {
                events.push(Control(h, value));
            }
        }
        let now = Instant::now();
        tracing::info!(
            detail_db = db,
            controls = events.len(),
            "DualSense USB detail R4"
        );
        (
            Self {
                events,
                last: now,
                report: now,
                until: None,
                db,
            },
            Detail::new(db, rate),
        )
    }
    pub(super) fn tick(&mut self, d: &mut Detail) {
        if self.last.elapsed() < Duration::from_millis(200) {
            return;
        }
        self.last = Instant::now();
        for c in &self.events {
            // SAFETY: handles stay open while this object exists. Never wait.
            if unsafe { WaitForSingleObject(c.0, 0) } == WAIT_OBJECT_0 {
                self.db = c.1 as f32;
                d.switch(self.db);
                d.metering = true;
                self.report = self.last;
                self.until = Some(self.last + Duration::from_secs(90));
                tracing::info!(detail_db = self.db, "DualSense USB detail R4 live");
            }
        }
        if d.metering && self.report.elapsed() >= Duration::from_secs(1) {
            let l = std::mem::take(&mut d.levels);
            let db = if l.before > 0.0 {
                10.0 * (l.after / l.before).log10()
            } else {
                0.0
            };
            tracing::info!(
                detail_db = self.db,
                pad_raw_peak = l.raw,
                motor_max = l.motors,
                full_in = l.full,
                frames = l.samples,
                active = l.active,
                lifted = l.lifted,
                peak_in = l.peak_in,
                peak_out = l.peak_out,
                rms_change_db = db,
                "DualSense USB detail R4 levels"
            );
            self.report = self.last;
            if self.until.is_some_and(|end| self.last >= end) {
                d.metering = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Band, RATE, RumbleSynth, interleave};
    use super::*;
    #[test]
    fn curve_is_monotone_and_cannot_clip() {
        for db in [0.0, 3.0, 6.0, 8.0, 9.0, 10.0] {
            let mut d = Detail::new(db, RATE);
            let mut last = 0.0;
            for i in 0..=100000 {
                let x = i as f32 / 100000.0;
                let mut y = [0.25, -0.35, x, -x * 0.5, 0.125];
                d.apply(5, &mut y);
                assert_eq!([y[0], y[1], y[4]], [0.25, -0.35, 0.125]);
                assert_eq!(y[3], -y[2] * 0.5);
                assert!(y[2] >= x && y[2] >= last && y[2] <= 1.0);
                if (db <= 8.0 && x >= 0.32) || x <= 0.0005 || db == 0.0 || x == 1.0 {
                    assert_eq!(y[2], x);
                }
                last = y[2];
            }
        }
    }
    #[test]
    fn silence_and_state_are_safe() {
        let mut d = Detail::new(6.0, RATE);
        let mut f = [0.2, -0.8, 0.9, 0.02];
        d.apply(4, &mut f);
        assert_eq!(f, [0.2, -0.8, 0.9, 0.02]);
        let mut pause = [0.0; 4096];
        d.apply(4, &mut pause);
        assert!(pause.iter().all(|&v| v == 0.0));
        let mut f = [0.0, 0.0, 0.03, -0.02];
        d.apply(4, &mut f);
        assert_eq!(f[2], 0.03);
        d.reset();
        d.apply(4, &mut f);
        assert!(f[2] > 0.053 && f[2] < 0.056);
        let mut bad = [0.0, 0.0, f32::NAN, f32::INFINITY];
        d.apply(4, &mut bad);
        assert_eq!(bad, [0.0; 4]);
    }
    #[test]
    fn pairs_are_independent_of_buffer_splits_and_bypass_is_exact() {
        let input: Vec<f32> = (0..24000)
            .map(|i| 0.05 * ((i as f32) * 0.004).sin())
            .collect();
        let mut a = input.clone();
        let mut b = input.clone();
        let mut c = input.clone();
        Detail::new(6.0, RATE).apply(4, &mut a);
        let mut d = Detail::new(6.0, RATE);
        for chunk in b.chunks_mut(127 * 4) {
            d.apply(4, chunk);
        }
        assert_eq!(a, b);
        d.switch(0.0);
        d.apply(4, &mut a);
        d.apply(4, &mut c);
        assert_eq!(input, c);
        d.metering = true;
        d.apply(4, &mut c);
        assert_eq!(input, c);
    }
    #[test]
    fn compare_real_mixer_paths_with_synthetic_waves() {
        let n = RATE as usize;
        for (source, motors) in [
            (0.0, (0, 0)),
            (0.00002, (0, 0)),
            (0.001, (0, 0)),
            (0.003, (0, 0)),
            (0.0, (1800, 1000)),
            (0.003, (1800, 1000)),
            (0.060, (0, 0)),
        ] {
            let src: Vec<_> = (0..n)
                .map(|i| {
                    let t = std::f32::consts::TAU * (i as f32 / RATE as f32);
                    [
                        source * (t * 86.0).sin(),
                        -source * 0.67 * (t * 143.0).sin(),
                    ]
                })
                .collect();
            let mut buf = vec![0.0f32; 4 * n];
            interleave(&src, &[], 10.0, 0.0, 4, &mut buf);
            RumbleSynth::default().add(motors, 4, &mut buf);
            Band::new().actuators(4, &mut buf);
            let mut d = Detail::new(6.0, RATE);
            d.metering = true;
            d.apply(4, &mut buf);
            let s = d.levels;
            let db = if s.before > 0.0 {
                10.0 * (s.after / s.before).log10()
            } else {
                0.0
            };
            eprintln!(
                "wave src={source} motors={motors:?} peak {:.5} -> {:.5} RMS delta={:.3} dB lifted={}",
                s.peak_in, s.peak_out, db, s.lifted
            );
            if source < 0.00004 && motors == (0, 0) {
                assert_eq!(s.lifted, 0);
                assert_eq!(s.peak_in, s.peak_out);
            } else if source < 0.01 {
                assert!(db > 3.4 && db < 6.01);
            } else {
                assert_eq!(s.peak_in, s.peak_out);
                assert!(db < 0.02);
            }
        }
    }
    #[test]
    fn live_event_roundtrip() {
        let (mut live, mut d) = Live::open(RATE);
        assert_eq!(live.events.len(), 6);
        for n in [0, 8, 9, 10, 3, 6] {
            let e = live.events.iter().find(|v| v.1 == n).unwrap();
            // SAFETY: object owns this event, tick is synchronous.
            unsafe {
                windows::Win32::System::Threading::SetEvent(e.0).unwrap();
            }
            std::thread::sleep(Duration::from_millis(215));
            live.tick(&mut d);
            d.apply(4, &mut [0.0; 2048]);
            assert_eq!(d.extra, extra(n as f32));
            assert_eq!(live.db, n as f32);
        }
    }
    #[test]
    #[ignore = "manual named-event integration test"]
    fn ds4_external_controls() {
        let (mut live, mut d) = Live::open(RATE);
        let start = Instant::now();
        eprintln!("DS4 ready pid={}", std::process::id());
        for n in [0, 8, 9, 10, 3, 6] {
            while live.db != n as f32 {
                assert!(start.elapsed() < Duration::from_secs(25));
                std::thread::sleep(Duration::from_millis(25));
                live.tick(&mut d);
            }
            eprintln!("Received {n}");
        }
    }

    #[test]
    fn hit_and_following_motion_do_not_mask_each_other() {
        // Synthetic: 1 full-scale transient followed by 3 moderate 90 Hz bursts.
        // No recorded pad, game or desktop audio. Compare the same input on all curves.
        for db in [8.0, 9.0, 10.0] {
            let mut d = Detail::new(db, RATE);
            d.metering = true;
            let mut signal = vec![0.0; 4 * RATE as usize / 2];
            let mut out_energy = 0.0;
            let mut in_energy = 0.0;
            let mut recovery = 0.0;
            for (i, f) in signal.chunks_exact_mut(4).enumerate() {
                let j = i % 8000;
                f[0] = 0.123;
                f[1] = -0.24;
                f[2] = if j == 0 {
                    1.0
                } else if j < 4800 {
                    0.31 * (std::f32::consts::TAU * 90.0 * j as f32 / RATE as f32).sin()
                } else {
                    0.0
                };
                f[3] = -f[2] * 0.35;
                let dry = f[2];
                d.apply(4, f);
                assert_eq!([f[0], f[1]], [0.123, -0.24]);
                assert!(f[2].abs() <= 1.0);
                if j == 0 || j >= 4800 {
                    assert_eq!(dry, f[2]);
                }
                if i == 960 {
                    recovery = f[2] / dry;
                }
                in_energy += dry * dry;
                out_energy += f[2] * f[2];
            }
            let delta = 10.0f32 * (out_energy / in_energy).log10();
            eprintln!(
                "R4 synthetic profile={db} dB={delta:.3} recovery20ms={recovery:.3} peak={} full_in={}",
                d.levels.peak_out, d.levels.full
            );
            assert_eq!(d.levels.full, 3);
            if db > 8.0 {
                assert!(recovery > 1.7 && delta > 4.0);
            } else {
                assert_eq!(recovery, 1.0);
                assert!(delta < 0.35);
            }
        }
    }
    #[test]
    fn r4_legacy_8_curve_comparison_and_live_transition() {
        let mut d = Detail::new(8.0, RATE);
        let mut env = 0.0;
        for i in 0..6000 {
            let x = (i as f32 * 0.072).sin() * 0.23;
            let mut frame = [0.0, 0.0, x, -x * 0.5];
            d.apply(4, &mut frame);
            env = x.abs().max(env * d.decay);
            let t = (1.0 - env / 0.32).max(0.0);
            let floor = ((env - 0.0005) * 400.0).clamp(0.0, 1.0);
            assert_eq!(frame[2], x * (1.0 + extra(8.0) * floor * t * t));
        }
        for target in [9.0, 8.0, 10.0, 0.0] {
            d.switch(target);
            let mut last = 0.0;
            for i in 0..1000 {
                let mut frame = [0.0, 0.0, 0.25, -0.125];
                d.apply(4, &mut frame);
                if i > 0 {
                    assert!((frame[2] - last).abs() < 0.002);
                }
                last = frame[2];
            }
            if target == 0.0 {
                assert_eq!(last, 0.25);
            }
        }
    }
    #[test]
    fn independent_source_meters_and_silent_speaker_only() {
        let mut d = Detail::new(9.0, RATE);
        d.metering = true;
        d.sources(&[[0.0, -0.003]], (5300, 800));
        assert_eq!(d.levels.raw, 0.003);
        assert_eq!(d.levels.motors, 5300);
        let mut f = [1.0, -1.0, 0.0, 0.0];
        d.apply(4, &mut f);
        assert_eq!(f, [1.0, -1.0, 0.0, 0.0]);
        assert_eq!(d.levels.active, 0);
    }
}
