//! Writes finished audio: WAV by hand, FLAC, MP3 and AAC with the encoders
//! that are part of Windows.
use crate::devices::{com, wide};
use crate::stream::Frame;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Media::MediaFoundation::*;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Wav,
    Flac,
    Mp3,
    M4a,
}
impl Format {
    pub fn ext(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Flac => "flac",
            Self::Mp3 => "mp3",
            Self::M4a => "m4a",
        }
    }
}

pub enum Encoder {
    Wav { f: BufWriter<File>, bytes: u64, since: usize },
    Mf(MfWriter),
}

pub struct MfWriter {
    w: IMFSinkWriter,
    stream: u32,
    frames: i64,
    wide: bool,
    buf: Vec<u8>,
}
unsafe impl Send for MfWriter {}

fn pcm24(v: f32) -> [u8; 3] {
    let b = ((v.clamp(-1.0, 1.0) * 8_388_607.0) as i32).to_le_bytes();
    [b[0], b[1], b[2]]
}

impl Encoder {
    /// `kbps` only matters for MP3 and M4A.
    pub fn create(path: &Path, fmt: Format, kbps: u32) -> Result<Self, String> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("The folder {} can't be used: {e}", d.display()))?;
        }
        if fmt == Format::Wav {
            let f = File::create(path).map_err(|e| format!("The recording can't be saved: {e}"))?;
            let mut e = Self::Wav { f: BufWriter::with_capacity(1 << 16, f), bytes: 0, since: 0 };
            e.header().map_err(|e| e.to_string())?;
            return Ok(e);
        }
        com();
        mf(path, fmt, kbps).map(Self::Mf).map_err(|e| format!("Windows couldn't start its {} encoder: {}", fmt.ext().to_uppercase(), e.message()))
    }

    fn header(&mut self) -> std::io::Result<()> {
        if let Self::Wav { f, bytes, .. } = self {
            let n = (*bytes).min(u32::MAX as u64 - 64) as u32;
            f.seek(SeekFrom::Start(0))?;
            f.write_all(b"RIFF")?;
            f.write_all(&(n + 36).to_le_bytes())?;
            f.write_all(b"WAVEfmt ")?;
            for (v, l) in [(16u32, 4), (1, 2), (2, 2), (48_000, 4), (288_000, 4), (6, 2), (24, 2)] {
                f.write_all(&v.to_le_bytes()[..l])?;
            }
            f.write_all(b"data")?;
            f.write_all(&n.to_le_bytes())?;
            f.seek(SeekFrom::End(0))?;
            f.flush()?;
        }
        Ok(())
    }

    pub fn write(&mut self, x: &[Frame]) -> Result<(), String> {
        match self {
            Self::Wav { f, bytes, since } => {
                let r = x.iter().try_for_each(|s| {
                    f.write_all(&pcm24(s[0]))?;
                    f.write_all(&pcm24(s[1]))
                });
                r.map_err(|e| format!("The recording stopped: {e}"))?;
                *bytes += x.len() as u64 * 6;
                *since += x.len();
                if *since > 48_000 * 5 {
                    // A valid header every few seconds: a crash loses 5 s at most.
                    *since = 0;
                    self.header().map_err(|e| format!("The recording stopped: {e}"))?;
                }
                Ok(())
            }
            Self::Mf(m) => m.write(x).map_err(|e| format!("The recording stopped: {}", e.message())),
        }
    }

    pub fn finish(mut self) -> Result<(), String> {
        self.header().map_err(|e| format!("The recording couldn't be finished: {e}"))?;
        if let Self::Mf(m) = &self {
            unsafe { m.w.Finalize().map_err(|e| format!("The recording couldn't be finished: {}", e.message()))? };
        }
        Ok(())
    }
}

fn mf(path: &Path, fmt: Format, kbps: u32) -> windows::core::Result<MfWriter> {
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        let sub = match fmt {
            Format::Mp3 => MFAudioFormat_MP3,
            Format::M4a => MFAudioFormat_AAC,
            _ => MFAudioFormat_FLAC,
        };
        let types = MFTranscodeGetAudioOutputAvailableTypes(&sub, MFT_ENUM_FLAG_ALL.0 as u32, None)?;
        let want_bits = if fmt == Format::Flac { 24 } else { 16 };
        let mut best: Option<(i64, IMFMediaType)> = None;
        for i in 0..types.GetElementCount()? {
            let t: IMFMediaType = windows::core::Interface::cast(&types.GetElement(i)?)?;
            if t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)? != 48_000 || t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? != 2 {
                continue;
            }
            if fmt == Format::M4a && t.GetUINT32(&MF_MT_AAC_PAYLOAD_TYPE).unwrap_or(0) != 0 {
                continue;
            }
            let rate = t.GetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND).unwrap_or(0) as i64 * 8 / 1000;
            let bits = t.GetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE).unwrap_or(16);
            let score = if fmt == Format::Flac { -((bits as i64 - want_bits as i64).abs()) } else { -(rate - kbps as i64).abs() };
            if best.as_ref().is_none_or(|b| score > b.0) {
                best = Some((score, t));
            }
        }
        let (_, out) = best.ok_or_else(|| windows::core::Error::from(MF_E_TRANSCODE_NO_MATCHING_ENCODER))?;
        let wide24 = fmt == Format::Flac && out.GetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE).unwrap_or(16) == 24;
        let p = wide(&path.to_string_lossy());
        let w = MFCreateSinkWriterFromURL(PCWSTR(p.as_ptr()), None, None)?;
        let stream = w.AddStream(&out)?;
        let bits = if wide24 { 24 } else { 16 };
        let i = MFCreateMediaType()?;
        i.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        i.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        i.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, bits)?;
        i.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
        i.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        i.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, bits / 4)?;
        i.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 48_000 * bits / 4)?;
        i.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        w.SetInputMediaType(stream, &i, None)?;
        w.BeginWriting()?;
        Ok(MfWriter { w, stream, frames: 0, wide: wide24, buf: Vec::new() })
    }
}

impl MfWriter {
    fn write(&mut self, x: &[Frame]) -> windows::core::Result<()> {
        for x in x.chunks(9600) {
            self.buf.clear();
            for v in x.iter().flatten() {
                if self.wide {
                    self.buf.extend_from_slice(&pcm24(*v));
                } else {
                    self.buf.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
                }
            }
            unsafe {
                let b = MFCreateMemoryBuffer(self.buf.len() as u32)?;
                let mut p = std::ptr::null_mut();
                b.Lock(&mut p, None, None)?;
                std::ptr::copy_nonoverlapping(self.buf.as_ptr(), p, self.buf.len());
                b.Unlock()?;
                b.SetCurrentLength(self.buf.len() as u32)?;
                let s = MFCreateSample()?;
                s.AddBuffer(&b)?;
                s.SetSampleTime(self.frames * 10_000_000 / 48_000)?;
                s.SetSampleDuration(x.len() as i64 * 10_000_000 / 48_000)?;
                self.w.WriteSample(self.stream, &s)?;
            }
            self.frames += x.len() as i64;
        }
        Ok(())
    }
}
