use serde::{Deserialize, Serialize};

pub const EQ_FREQS: [f32; 8] = [60.0, 150.0, 400.0, 1000.0, 2400.0, 5000.0, 9000.0, 14000.0];

/// Everything that defines a voice. Plain numbers only, so it can be handed to
/// the audio thread without allocation, and saved as JSON as it is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct VoiceParams {
    /// semitones, -24..24
    pub pitch: f32,
    /// semitones of vocal tract size, -7..12
    pub formant: f32,
    /// More than 0: aim for this average pitch from whatever voice is speaking
    pub target_hz: f32,
    /// 0 monotone, 1 natural, 2 very lively
    pub intonation: f32,
    /// 0..1 snap to semitones
    pub pitch_snap: f32,
    pub breath: f32,
    pub roughness: f32,
    pub tremor: f32,
    /// Second and third voice under the main one
    pub layer1: f32,
    pub layer1_pitch: f32,
    pub layer1_formant: f32,
    pub layer2: f32,
    pub layer2_pitch: f32,
    pub layer2_formant: f32,
    /// 0..1 vocoder mix
    pub robot: f32,
    /// Vocoder and monotone pitch in Hz, 0 follows the speaker
    pub robot_hz: f32,
    pub ring: f32,
    pub ring_hz: f32,
    /// tone controls in dB
    pub bass: f32,
    pub warmth: f32,
    pub tone: f32,
    pub brightness: f32,
    pub treble: f32,
    /// dB at `resonance_hz`
    pub resonance: f32,
    pub resonance_hz: f32,
    pub eq: [f32; 8],
    pub compression: f32,
    pub de_ess: f32,
    pub distortion: f32,
    /// 0..1 narrows the band like a small loudspeaker
    pub radio: f32,
    pub radio_noise: f32,
    /// Squelch click and hiss at the end of a transmission
    pub squelch: bool,
    pub chorus: f32,
    pub echo: f32,
    pub echo_ms: f32,
    pub reverb: f32,
    pub reverb_size: f32,
    /// 0..1 towards a woman's voice, and what kind: average pitch, then
    /// 0..1 for smaller throat, melody, air and less chest (0.5 is typical)
    /// 0..1 how much like a child; the next four shape it
    pub kid: f32,
    pub kid_hz: f32,
    pub kid_size: f32,
    pub kid_lively: f32,
    pub kid_boyish: f32,
    pub feminine: f32,
    pub feminine_hz: f32,
    pub feminine_size: f32,
    pub feminine_melody: f32,
    pub feminine_soft: f32,
    pub feminine_chest: f32,
    /// 0..1 speaking without the vocal cords
    pub whisper: f32,
    /// Speed of the tremor
    pub tremor_hz: f32,
    pub nasal: f32,
    /// 0..1 coarser steps and a lower sample rate
    pub crush: f32,
    pub crush_rate: f32,
    pub wobble: f32,
    pub wobble_hz: f32,
    pub wah: f32,
    pub wah_hz: f32,
    pub flanger: f32,
    pub underwater: f32,
    pub dropout: f32,
    pub stutter: f32,
    pub stutter_ms: f32,
    pub echo_repeats: f32,
    /// 0..1 how far from the natural voice
    pub intensity: f32,
    /// dB
    pub output: f32,
}

impl Default for VoiceParams {
    fn default() -> Self {
        Self {
            pitch: 0.0,
            formant: 0.0,
            target_hz: 0.0,
            intonation: 1.0,
            pitch_snap: 0.0,
            breath: 0.0,
            roughness: 0.0,
            tremor: 0.0,
            layer1: 0.0,
            layer1_pitch: -12.0,
            layer1_formant: -3.0,
            layer2: 0.0,
            layer2_pitch: -5.0,
            layer2_formant: -2.0,
            robot: 0.0,
            robot_hz: 0.0,
            ring: 0.0,
            ring_hz: 60.0,
            bass: 0.0,
            warmth: 0.0,
            tone: 0.0,
            brightness: 0.0,
            treble: 0.0,
            resonance: 0.0,
            resonance_hz: 900.0,
            eq: [0.0; 8],
            compression: 0.0,
            de_ess: 0.0,
            distortion: 0.0,
            radio: 0.0,
            radio_noise: 0.0,
            squelch: false,
            chorus: 0.0,
            echo: 0.0,
            echo_ms: 180.0,
            reverb: 0.0,
            reverb_size: 0.5,
            kid: 0.0,
            kid_hz: 265.0,
            kid_size: 0.5,
            kid_lively: 0.5,
            kid_boyish: 0.5,
            feminine: 0.0,
            feminine_hz: 205.0,
            feminine_size: 0.5,
            feminine_melody: 0.5,
            feminine_soft: 0.5,
            feminine_chest: 0.5,
            whisper: 0.0,
            tremor_hz: 5.2,
            nasal: 0.0,
            crush: 0.0,
            crush_rate: 0.0,
            wobble: 0.0,
            wobble_hz: 5.0,
            wah: 0.0,
            wah_hz: 1.5,
            flanger: 0.0,
            underwater: 0.0,
            dropout: 0.0,
            stutter: 0.0,
            stutter_ms: 110.0,
            echo_repeats: 0.5,
            intensity: 1.0,
            output: 0.0,
        }
    }
}

impl VoiceParams {
    /// Safe ranges. Settings files can be edited or damaged, so nothing in
    /// them may produce NaN, silence bugs or ear-splitting levels.
    pub fn sanitized(mut self) -> Self {
        let d = Self::default();
        fn c(v: &mut f32, lo: f32, hi: f32, d: f32) {
            *v = if v.is_finite() { v.clamp(lo, hi) } else { d };
        }
        c(&mut self.pitch, -24.0, 24.0, d.pitch);
        c(&mut self.formant, -7.0, 12.0, d.formant);
        c(&mut self.target_hz, 0.0, 500.0, 0.0);
        if self.target_hz > 0.0 && self.target_hz < 50.0 {
            self.target_hz = 50.0;
        }
        c(&mut self.intonation, 0.0, 2.0, 1.0);
        for v in [&mut self.pitch_snap, &mut self.breath, &mut self.roughness, &mut self.tremor, &mut self.layer1, &mut self.layer2,
            &mut self.robot, &mut self.ring, &mut self.compression, &mut self.de_ess, &mut self.distortion, &mut self.radio,
            &mut self.radio_noise, &mut self.chorus, &mut self.echo, &mut self.reverb, &mut self.reverb_size,
            &mut self.kid, &mut self.kid_size, &mut self.kid_lively, &mut self.kid_boyish,
            &mut self.feminine, &mut self.feminine_size, &mut self.feminine_melody, &mut self.feminine_soft, &mut self.feminine_chest,
            &mut self.whisper, &mut self.nasal, &mut self.crush, &mut self.crush_rate, &mut self.wobble, &mut self.wah, &mut self.flanger,
            &mut self.underwater, &mut self.dropout, &mut self.stutter, &mut self.echo_repeats] {
            c(v, 0.0, 1.0, 0.0);
        }
        c(&mut self.intensity, 0.0, 1.0, 1.0);
        for v in [&mut self.layer1_pitch, &mut self.layer2_pitch] {
            c(v, -24.0, 24.0, 0.0);
        }
        for v in [&mut self.layer1_formant, &mut self.layer2_formant] {
            c(v, -7.0, 12.0, 0.0);
        }
        c(&mut self.robot_hz, 0.0, 400.0, 0.0);
        c(&mut self.ring_hz, 5.0, 2000.0, 60.0);
        for v in [&mut self.bass, &mut self.warmth, &mut self.tone, &mut self.brightness, &mut self.treble, &mut self.resonance] {
            c(v, -15.0, 15.0, 0.0);
        }
        c(&mut self.resonance_hz, 150.0, 6000.0, 900.0);
        for v in self.eq.iter_mut() {
            c(v, -15.0, 15.0, 0.0);
        }
        c(&mut self.kid_hz, 220.0, 380.0, d.kid_hz);
        c(&mut self.feminine_hz, 160.0, 280.0, d.feminine_hz);
        c(&mut self.tremor_hz, 1.0, 14.0, d.tremor_hz);
        c(&mut self.wobble_hz, 0.3, 20.0, d.wobble_hz);
        c(&mut self.wah_hz, 0.1, 8.0, d.wah_hz);
        c(&mut self.stutter_ms, 30.0, 220.0, d.stutter_ms);
        c(&mut self.echo_ms, 20.0, 600.0, 180.0);
        c(&mut self.output, -24.0, 12.0, 0.0);
        self
    }

    /// How far to go to the pitch of a woman or a child
    pub fn aim(&self) -> f32 {
        if self.kid > 0.0 { self.kid } else if self.feminine > 0.0 { self.feminine } else { 1.0 }
    }

    /// Work the kid settings into the others: a small throat, a lively melody, and
    /// for a boy less air and more edge than for a girl.
    fn childlike(mut self) -> Self {
        let (f, b) = (self.kid, self.kid_boyish);
        self.target_hz = self.kid_hz;
        self.formant = (self.formant + f * (3.6 + 4.4 * self.kid_size)).min(12.0);
        self.intonation = (self.intonation * (1.0 + f * 0.5 * self.kid_lively)).min(2.0);
        self.breath = (self.breath + f * 0.22 * (1.0 - b)).min(1.0);
        self.roughness = (self.roughness + f * 0.10 * b).min(1.0);
        self.bass -= f * 4.0;
        self.warmth += f * 1.5 * b;
        self.treble -= f * 1.5 * b;
        self.compression = (self.compression + f * 0.2).min(1.0);
        self.de_ess = (self.de_ess + f * 0.5).min(1.0);
        self
    }

    /// Work the feminine or kid settings into the others. Pitch alone sounds like a
    /// man talking high; the throat, the melody and the chest matter as much.
    pub fn feminised(mut self) -> Self {
        if self.kid > 0.0 {
            return self.childlike();
        }
        let f = self.feminine;
        if f > 0.0 {
            self.target_hz = self.feminine_hz;
            self.formant = (self.formant + f * (1.6 + 4.2 * self.feminine_size)).min(12.0);
            self.intonation = (self.intonation * (1.0 + f * 0.4 * self.feminine_melody)).min(2.0);
            self.breath = (self.breath + f * 0.24 * self.feminine_soft).min(1.0);
            self.bass -= f * 6.0 * self.feminine_chest;
            self.warmth += f * 0.5;
            self.treble += f;
            self.compression = (self.compression + f * 0.3).min(1.0);
            self.de_ess = (self.de_ess + f * 0.45).min(1.0);
        }
        self
    }

    /// Fade the whole voice towards the natural one.
    pub fn scaled(&self) -> Self {
        let k = self.intensity;
        if k >= 0.999 {
            return *self;
        }
        let mut p = *self;
        p.intonation = 1.0 + (p.intonation - 1.0) * k;
        for v in [&mut p.pitch, &mut p.formant, &mut p.pitch_snap, &mut p.breath, &mut p.roughness, &mut p.tremor, &mut p.layer1,
            &mut p.layer2, &mut p.robot, &mut p.ring, &mut p.bass, &mut p.warmth, &mut p.tone, &mut p.brightness, &mut p.treble,
            &mut p.resonance, &mut p.compression, &mut p.de_ess, &mut p.distortion, &mut p.radio, &mut p.radio_noise,
            &mut p.chorus, &mut p.echo, &mut p.reverb, &mut p.whisper, &mut p.nasal, &mut p.crush, &mut p.crush_rate, &mut p.wobble,
            &mut p.wah, &mut p.flanger, &mut p.underwater, &mut p.dropout, &mut p.stutter] {
            *v *= k;
        }
        p.eq.iter_mut().for_each(|v| *v *= k);
        p
    }

    pub fn needs_shift(&self) -> bool {
        self.pitch.abs() > 0.01
            || self.formant.abs() > 0.01
            || self.target_hz > 0.0
            || (self.intonation - 1.0).abs() > 0.01
            || self.pitch_snap > 0.0
            || self.roughness > 0.0
            || self.tremor > 0.0
            || self.layer1 > 0.0
            || self.layer2 > 0.0
            || (self.robot > 0.0 && self.robot_hz > 0.0)
    }
}

macro_rules! glide {
    ($s:ident, $t:ident, $k:ident, $($f:ident),*) => {{
        let mut moved = false;
        $(
            let d = $t.$f - $s.$f;
            if d != 0.0 {
                moved = true;
                if d.abs() < 1e-4 * (1.0 + $t.$f.abs()) { $s.$f = $t.$f } else { $s.$f += d * $k }
            }
        )*
        moved
    }};
}

impl VoiceParams {
    /// Move every value a step towards `t`; true while something still changes.
    pub fn glide(&mut self, t: &Self, k: f32) -> bool {
        let s = self;
        s.squelch = t.squelch;
        let mut m = glide!(s, t, k, pitch, formant, intonation, pitch_snap, breath, roughness, tremor, layer1, layer1_pitch,
            layer1_formant, layer2, layer2_pitch, layer2_formant, robot, ring, ring_hz, bass, warmth, tone, brightness,
            treble, resonance, resonance_hz, compression, de_ess, distortion, radio, radio_noise, chorus, echo, reverb,
            reverb_size, output, whisper, tremor_hz, nasal, crush, crush_rate, wobble, wobble_hz, wah, wah_hz, flanger, underwater,
            dropout, stutter, echo_repeats);
        // Values that would whoop or click when glided change at once.
        s.target_hz = t.target_hz;
        s.robot_hz = t.robot_hz;
        s.echo_ms = t.echo_ms;
        s.stutter_ms = t.stutter_ms;
        for (a, b) in s.eq.iter_mut().zip(&t.eq) {
            if *a != *b {
                m = true;
                *a = if (*b - *a).abs() < 0.01 { *b } else { *a + (*b - *a) * k };
            }
        }
        m
    }
}
