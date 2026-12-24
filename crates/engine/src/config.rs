use vv_dsp::params::VoiceParams;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Latency {
    Low,
    Balanced,
    Safe,
}

impl Latency {
    /// (device period in frames, spare frames in each ring, lowest voice pitch)
    pub fn plan(self) -> (Option<u32>, usize, f32) {
        match self {
            Self::Low => (Some(128), 96, 95.0),
            Self::Balanced => (Some(240), 240, 78.0),
            Self::Safe => (None, 720, 68.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AudioConfig {
    /// Device ids; empty follows the Windows default
    pub input: String,
    /// Empty finds an installed virtual cable by itself
    pub virtual_out: String,
    pub monitor: String,
    pub mic_volume: f32,
    pub output_volume: f32,
    pub monitor_volume: f32,
    pub monitor_voice: bool,
    pub gate: bool,
    pub gate_db: f32,
    pub noise_reduction: f32,
    /// Lifts the treble of a dull microphone
    pub clarity: bool,
    pub echo_cancel: bool,
    pub muted: bool,
    pub push_to_talk: bool,
    /// Whether the voice of the editor is used
    pub voice_on: bool,
    pub voice: VoiceParams,
    pub sound_volume: f32,
    pub sound_monitor_volume: f32,
    pub sounds_to_mic: bool,
    pub latency: Latency,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            input: String::new(),
            virtual_out: String::new(),
            monitor: String::new(),
            mic_volume: 0.0,
            output_volume: 0.0,
            monitor_volume: 0.0,
            monitor_voice: false,
            gate: true,
            gate_db: -48.0,
            noise_reduction: 0.85,
            clarity: true,
            echo_cancel: false,
            muted: false,
            push_to_talk: false,
            voice_on: true,
            voice: VoiceParams::default(),
            sound_volume: -3.0,
            sound_monitor_volume: -6.0,
            sounds_to_mic: true,
            latency: Latency::Balanced,
        }
    }
}

impl AudioConfig {
    pub fn sanitized(mut self) -> Self {
        for (v, lo, hi, d) in [
            (&mut self.mic_volume, -60.0, 24.0, 0.0),
            (&mut self.output_volume, -60.0, 12.0, 0.0),
            (&mut self.monitor_volume, -60.0, 12.0, 0.0),
            (&mut self.gate_db, -80.0, -10.0, -48.0),
            (&mut self.noise_reduction, 0.0, 1.0, 0.85),
            (&mut self.sound_volume, -60.0, 12.0, -3.0),
            (&mut self.sound_monitor_volume, -60.0, 12.0, -6.0),
        ] {
            *v = if v.is_finite() { v.clamp(lo, hi) } else { d };
        }
        self.voice = self.voice.sanitized();
        self
    }
}
