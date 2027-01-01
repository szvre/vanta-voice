use crate::dynamics::{Compressor, LoudnessMatch};
use crate::filter::Biquad;
use crate::fx::{Breath, Chorus, Drive, Echo, Radio, Reverb};
use crate::motion::{Crush, Dropout, Flanger, Stutter, Wah, Water, Wobble};
use crate::params::{VoiceParams, EQ_FREQS};
use crate::psola::{Analyzer, Shape, Synth};
use crate::vocoder::Vocoder;
use crate::{db, semis, tc, SR};

const STEP: usize = 48;
const N_EQ: usize = 17;
/// Measured against recordings of real women, see examples/buzz.rs
const AIR: f32 = 0.65;

/// One complete voice: pitch and formants, character, tone, dynamics, space.
pub struct VoiceChain {
    an: Analyzer,
    main: Synth,
    l1: Synth,
    l2: Synth,
    l1_on: bool,
    l2_on: bool,
    target: VoiceParams,
    /// 0..1 how far to go to the target pitch
    aim: f32,
    cur: VoiceParams,
    fresh: bool,
    fade: f32,
    shifting: bool,
    ring_ph: f32,
    voc: Vocoder,
    air: Vocoder,
    crush: Crush,
    water: Water,
    wobble: Wobble,
    wah: Wah,
    flanger: Flanger,
    dropout: Dropout,
    stutter: Stutter,
    eq: [Biquad; N_EQ],
    eq_on: [bool; N_EQ],
    /// Removes what is left of a low speaker under a high voice
    low: [Biquad; 2],
    low_on: bool,
    ess: Biquad,
    ess_h: f32,
    ess_f: f32,
    comp: Compressor,
    drive: Drive,
    dc: Biquad,
    radio: Radio,
    breath: Breath,
    chorus: Chorus,
    echo: Echo,
    reverb: Reverb,
    tail: u32,
    loud: LoudnessMatch,
    c_att: f32,
    c_rel: f32,
    wet: [f32; STEP],
}

impl VoiceChain {
    pub fn new(min_f0: f32) -> Self {
        let an = Analyzer::new(min_f0);
        let mut dc = Biquad::identity();
        dc.highpass(35.0, 0.707);
        let mut ess = Biquad::identity();
        ess.highpass(5200.0, 0.707);
        Self {
            main: Synth::new(&an, 11),
            l1: Synth::new(&an, 23),
            l2: Synth::new(&an, 37),
            an,
            l1_on: false,
            l2_on: false,
            target: VoiceParams::default(),
            aim: 1.0,
            cur: VoiceParams::default(),
            fresh: true,
            fade: 0.0,
            shifting: false,
            ring_ph: 0.0,
            voc: Vocoder::new(),
            air: Vocoder::new(),
            crush: Crush::default(),
            water: Water::default(),
            wobble: Wobble::default(),
            wah: Wah::default(),
            flanger: Flanger::default(),
            dropout: Dropout::default(),
            stutter: Stutter::default(),
            eq: [Biquad::identity(); N_EQ],
            eq_on: [false; N_EQ],
            low: [Biquad::identity(); 2],
            low_on: false,
            ess,
            ess_h: 0.0,
            ess_f: 0.0,
            comp: Compressor::default(),
            drive: Drive::default(),
            dc,
            radio: Radio::default(),
            breath: Breath::default(),
            chorus: Chorus::default(),
            echo: Echo::default(),
            reverb: Reverb::default(),
            tail: 0,
            loud: LoudnessMatch::default(),
            c_att: tc(0.004),
            c_rel: tc(0.12),
            wet: [0.0; STEP],
        }
    }

    pub fn set(&mut self, p: &VoiceParams) {
        let p = p.sanitized().feminised();
        self.aim = p.aim();
        self.target = p.scaled();
        if self.fresh {
            self.cur = self.target;
            self.fresh = false;
            self.tune();
        }
    }

    /// Delay of the chosen voice while talking, also when the chain is resting.
    pub fn latency_samples(&self) -> usize {
        if self.target.needs_shift() {
            self.an.delay as usize
        } else {
            0
        }
    }

    fn tune(&mut self) {
        let p = &self.cur;
        let q = &mut self.eq;
        q[0].low_shelf(140.0, p.bass);
        q[1].peak(240.0, 0.8, p.warmth);
        q[2].low_shelf(700.0, -p.tone * 0.5);
        q[3].high_shelf(1400.0, p.tone * 0.5);
        q[4].peak(3600.0, 0.7, p.brightness);
        q[5].high_shelf(7500.0, p.treble);
        q[6].peak(p.resonance_hz, 2.2, p.resonance);
        for i in 0..8 {
            q[7 + i].peak(EQ_FREQS[i], 1.1, p.eq[i]);
        }
        // A blocked nose: a honk at 1 kHz and a hole above it
        q[15].peak(1000.0, 1.4, p.nasal * 13.0);
        q[16].peak(2600.0, 0.9, -p.nasal * 12.0);
        let on = [p.bass, p.warmth, p.tone, p.tone, p.brightness, p.treble, p.resonance];
        for i in 0..N_EQ {
            let g = if i < 7 { on[i] } else if i < 15 { p.eq[i - 7] } else { p.nasal * 12.0 };
            let now = g.abs() > 0.05;
            if now && !self.eq_on[i] {
                q[i].reset();
            }
            self.eq_on[i] = now;
        }
        self.radio.update(p.radio);
        let edge = if p.target_hz > 150.0 { p.target_hz * 0.66 * (p.intensity * self.aim).max(0.3) } else { 0.0 };
        self.low_on = edge > 60.0;
        if self.low_on {
            self.low[0].highpass(edge, 0.541);
            self.low[1].highpass(edge, 1.307);
        }
    }

    fn shapes(&self) -> (Shape, Shape, Shape) {
        let p = &self.cur;
        let mut st = p.pitch;
        let mut fm = p.formant;
        if p.target_hz > 0.0 {
            let base = if self.an.mean_log_f0 > 0.0 {
                2f32.powf(self.an.mean_log_f0)
            } else {
                125.0
            };
            let k = self.target.intensity * self.aim;
            let want = 12.0 * (p.target_hz / base).log2() * k;
            // Presets are designed for a 120 Hz speaker.
            let nominal = 12.0 * (p.target_hz / 120.0).log2() * k;
            fm *= if p.target_hz > 150.0 {
                // Pitch says little about size: a man who talks high still has a man's
                // throat. Only somebody who already sounds like the target needs less.
                (((p.target_hz / base).log2() - 0.05) / ((p.target_hz / 175.0).log2().max(0.12) - 0.05)).clamp(0.0, 1.0)
            } else if nominal.abs() > 2.0 {
                (want / nominal).clamp(0.0, 1.25)
            } else {
                1.0
            };
            st = (st + want).clamp(-24.0, 24.0);
        }
        let main = Shape {
            ratio: semis(st),
            // The further the voice moves up, the more often each cycle is used.
            air: ((st.max(0.0) + fm.max(0.0) * 0.6) / 11.0).min(AIR),
            intonation: p.intonation,
            // Women and children rarely drop into the range where men talk.
            floor: if p.target_hz > 150.0 { 0.45 / self.aim.max(0.01) } else { 0.0 },
            fixed_hz: if p.robot > 0.02 { p.robot_hz } else { 0.0 },
            quantise: p.pitch_snap,
            formant: semis(fm),
            jitter: p.roughness,
            tremor: p.tremor,
            tremor_hz: p.tremor_hz,
        };
        let layer = |dp: f32, df: f32| Shape {
            ratio: semis(st + dp),
            fixed_hz: main.fixed_hz * semis(dp),
            formant: semis(fm + df),
            jitter: (p.roughness * 1.4 + 0.05).min(1.0),
            ..main
        };
        (main, layer(p.layer1_pitch, p.layer1_formant), layer(p.layer2_pitch, p.layer2_formant))
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        for c in buf.chunks_mut(STEP) {
            self.step(c);
        }
    }

    fn step(&mut self, x: &mut [f32]) {
        let n = x.len();
        // One broken sample from a driver would stay in the filters for good.
        x.iter_mut().filter(|s| !s.is_finite()).for_each(|s| *s = 0.0);
        let t = self.target;
        if self.cur.glide(&t, 0.08) {
            self.tune();
        }
        let dry = x.iter().map(|v| v * v).sum::<f32>() / n as f32;
        let want_shift = self.cur.needs_shift();
        if want_shift && !self.shifting && self.fade == 0.0 {
            let l = self.an.delay;
            self.main.resync(&self.an);
            // Old audio must not come back: run silence through first.
            for _ in 0..l {
                self.an.push(0.0);
                self.main.tick(&self.an, &Shape::default());
            }
        }
        self.shifting = want_shift;
        let p = self.cur;

        if want_shift || self.fade > 0.0 {
            let (s0, s1, s2) = self.shapes();
            for (on, amt, sy) in [(&mut self.l1_on, p.layer1, &mut self.l1), (&mut self.l2_on, p.layer2, &mut self.l2)] {
                let want = amt > 0.003;
                if want && !*on {
                    sy.resync(&self.an);
                }
                *on = want;
            }
            let norm = 1.0 / (1.0 + p.layer1 * p.layer1 + p.layer2 * p.layer2).sqrt();
            for i in 0..n {
                self.an.push(x[i]);
                let mut y = self.main.tick(&self.an, &s0);
                if self.l1_on {
                    y += self.l1.tick(&self.an, &s1) * p.layer1;
                }
                if self.l2_on {
                    y += self.l2.tick(&self.an, &s2) * p.layer2;
                }
                self.fade = (self.fade + if want_shift { 1.0 } else { -1.0 } / 480.0).clamp(0.0, 1.0);
                self.wet[i] = x[i] * (1.0 - self.fade) + y * norm * self.fade;
            }
        } else {
            self.wet[..n].copy_from_slice(x);
            if p.robot > 0.0 {
                x.iter().for_each(|&s| self.an.push(s));
            }
        }

        let w = &mut self.wet[..n];
        if self.low_on {
            for s in w.iter_mut() {
                let v = self.low[0].tick(*s);
                *s = self.low[1].tick(v);
            }
        }
        if p.breath > 0.001 {
            w.iter_mut().for_each(|s| *s = self.breath.tick(*s, p.breath));
        }
        if p.whisper > 0.001 {
            for s in w.iter_mut() {
                *s = *s * (1.0 - p.whisper) + self.air.whisper(*s) * p.whisper;
            }
        }
        if p.robot > 0.001 {
            let hz = if p.robot_hz > 0.0 { p.robot_hz } else if self.main.out_f0 > 0.0 { self.main.out_f0 } else { 110.0 };
            let v = self.an.is_voiced();
            for s in w.iter_mut() {
                let y = self.voc.tick(*s, hz, v);
                *s = *s * (1.0 - p.robot) + y * p.robot;
            }
        }
        if p.ring > 0.001 {
            for s in w.iter_mut() {
                self.ring_ph = (self.ring_ph + p.ring_hz / SR).fract();
                let c = crate::psola::fast_cos((self.ring_ph - 0.5) * std::f32::consts::TAU);
                *s *= 1.0 - p.ring + p.ring * c * 1.41;
            }
        }
        for i in 0..N_EQ {
            if self.eq_on[i] {
                let mut q = self.eq[i];
                w.iter_mut().for_each(|s| *s = q.tick(*s));
                self.eq[i] = q;
            }
        }
        if p.de_ess > 0.001 {
            for s in w.iter_mut() {
                let h = self.ess.tick(*s);
                self.ess_h += (h.abs() - self.ess_h) * 0.01;
                self.ess_f += (s.abs() - self.ess_f) * 0.004;
                let r = self.ess_h / (self.ess_f + 1e-4);
                *s -= h * (p.de_ess * ((r - 0.35) * 2.0).clamp(0.0, 0.85));
            }
        }
        if p.compression > 0.001 {
            for s in w.iter_mut() {
                *s = self.comp.tick(*s, p.compression, self.c_att, self.c_rel);
            }
        }
        if p.distortion > 0.001 {
            for s in w.iter_mut() {
                let y = self.drive.tick(*s * 2.0, p.distortion) * 0.5;
                *s = self.dc.tick(y);
            }
        }
        if p.crush > 0.001 || p.crush_rate > 0.001 {
            w.iter_mut().for_each(|s| *s = self.crush.tick(*s, p.crush, p.crush_rate));
        }
        if p.underwater > 0.001 {
            self.water.process(w, p.underwater);
        }
        if p.radio > 0.001 || p.radio_noise > 0.001 {
            w.iter_mut().for_each(|s| *s = self.radio.tick(*s, p.radio_noise, p.squelch));
        }
        self.loud.process(dry, w);
        // After the loudness match, which would even these out again.
        if p.wah > 0.001 {
            self.wah.process(w, p.wah, p.wah_hz);
        }
        if p.flanger > 0.001 {
            w.iter_mut().for_each(|s| *s = self.flanger.tick(*s, p.flanger));
        }
        if p.wobble > 0.001 {
            w.iter_mut().for_each(|s| *s = self.wobble.tick(*s, p.wobble, p.wobble_hz));
        }
        if p.stutter > 0.001 || self.stutter.busy() {
            w.iter_mut().for_each(|s| *s = self.stutter.tick(*s, p.stutter, p.stutter_ms));
        } else {
            self.stutter.rest();
        }
        if p.dropout > 0.001 {
            w.iter_mut().for_each(|s| *s = self.dropout.tick(*s, p.dropout));
        }
        if p.chorus > 0.001 {
            w.iter_mut().for_each(|s| *s = self.chorus.tick(*s, p.chorus));
        }
        // Echo and reverb stop costing anything once their tail has died away.
        if p.echo > 0.001 || p.reverb > 0.001 {
            self.tail = 1;
            for s in w.iter_mut() {
                if p.echo > 0.001 {
                    *s = self.echo.tick(*s, p.echo, p.echo_ms, p.echo_repeats);
                }
                if p.reverb > 0.001 {
                    *s = self.reverb.tick(*s, p.reverb, p.reverb_size);
                }
            }
        } else if self.tail > 0 {
            self.tail = 0;
            self.echo.clear();
            self.reverb.clear();
        }
        let g = db(p.output);
        for (o, s) in x.iter_mut().zip(w.iter()) {
            // One broken value must never poison the filters for good.
            *o = if s.is_finite() { s * g } else { 0.0 };
        }
        if !x.iter().all(|v| v.abs() < 50.0) || !w.iter().all(|v| v.is_finite()) {
            self.recover();
            x.fill(0.0);
        }
    }

    fn recover(&mut self) {
        for q in &mut self.eq {
            q.reset();
        }
        self.low.iter_mut().for_each(Biquad::reset);
        self.dc.reset();
        self.ess.reset();
        self.ess_h = 0.0;
        self.ess_f = 0.0;
        self.comp = Compressor::default();
        self.loud = LoudnessMatch::default();
        self.drive = Drive::default();
        self.voc = Vocoder::new();
        self.air = Vocoder::new();
        self.water = Water::default();
        self.wah = Wah::default();
        self.flanger = Flanger::default();
        self.stutter = Stutter::default();
        self.echo.clear();
        self.reverb.clear();
        self.fresh = true;
        let t = self.target;
        self.cur = t;
        self.tune();
        self.fresh = false;
    }
}
