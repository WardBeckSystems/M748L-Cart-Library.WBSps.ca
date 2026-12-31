// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Decodes a cart file into 48 kilohertz stereo (symphonia: WAV (Waveform Audio File Format), AIFF (Audio Interchange File Format),
//! FLAC (Free Lossless Audio Codec), MP3 (MPEG-1 Audio Layer III), AAC (Advanced Audio Coding) / M4A (MPEG-4 Audio),
//! ALAC (Apple Lossless Audio Codec), Ogg Vorbis), and reads
//! its length without a decode (for the list of the library).
//!
//! Why a separate file: the codecs are one job, and only this file uses symphonia. Used by: store.rs, player.rs.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// The file extensions that the library lists. Why: the scan skips other files.
pub const EXTENSIONS: [&str; 10] = ["wav", "wave", "aif", "aiff", "flac", "mp3", "m4a", "aac", "ogg", "oga"];

/// Opens a file and probes its container. Why: `seconds` and `decode` both need the format reader.
fn open(path: &Path) -> Result<Box<dyn FormatReader>, String> {
    let file = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    probe(Box::new(file), path)
}

/// Probes the container of `source`; `path` gives the extension and names the file in an error.
fn probe(source: Box<dyn MediaSource>, path: &Path) -> Result<Box<dyn FormatReader>, String> {
    let media_source = MediaSourceStream::new(source, Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = path.extension().and_then(|extension| extension.to_str()) {
        hint.with_extension(extension);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, media_source, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(probed.format)
}

/// Gives the length in seconds from the container, or 0 when the container does not give it.
///
/// Why: the library lists the length of each file without a full decode.
pub fn seconds(path: &Path) -> f64 {
    let Ok(format) = open(path) else { return 0.0 };
    let Some(track) = format.default_track() else { return 0.0 };
    let parameters = &track.codec_params;
    match (parameters.n_frames, parameters.sample_rate) {
        (Some(frames), Some(rate)) if rate > 0 => frames as f64 / rate as f64,
        _ => 0.0,
    }
}

/// Decodes the whole file into interleaved stereo f32 at `rate`. Mono goes to both sides. With more than two channels,
/// it keeps the first two.
///
/// Why: a cart plays from memory, so that the write loop never waits for the disk.
pub fn decode(path: &Path, rate: u32) -> Result<Vec<f32>, String> {
    decode_reader(open(path)?, path, rate)
}

/// Decodes a file that is in memory (a sample track), as `decode` does.
pub fn decode_bytes(file: Arc<Vec<u8>>, path: &Path, rate: u32) -> Result<Vec<f32>, String> {
    decode_reader(probe(Box::new(Cursor::new(Shared(file))), path)?, path, rate)
}

/// The bytes of a shared file, for a Cursor. Why: a decode reads the one copy in memory.
struct Shared(Arc<Vec<u8>>);
impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// Reads all the audio of `format`.
fn decode_reader(mut format: Box<dyn FormatReader>, path: &Path, rate: u32) -> Result<Vec<f32>, String> {
    let track = format.tracks().iter().find(|candidate| candidate.codec_params.codec != CODEC_TYPE_NULL).ok_or("no audio track")?;
    let id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let mut source_rate = track.codec_params.sample_rate.unwrap_or(rate);
    let mut out: Vec<f32> = Vec::new();
    let mut buffer: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(Error::IoError(error)) if error.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(Error::ResetRequired) => break,
            Err(error) => return Err(format!("{}: {error}", path.display())),
        };
        if packet.track_id() != id {
            continue;
        }
        let audio = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(Error::DecodeError(_)) => continue, // Skip a bad packet.
            Err(error) => return Err(format!("{}: {error}", path.display())),
        };
        let specification = *audio.spec();
        source_rate = specification.rate;
        let channel_count = specification.channels.count().max(1);
        let samples = buffer.get_or_insert_with(|| SampleBuffer::new(audio.capacity() as u64, specification));
        if samples.capacity() < audio.capacity() * channel_count {
            *samples = SampleBuffer::new(audio.capacity() as u64, specification);
        }
        samples.copy_interleaved_ref(audio);
        for frame in samples.samples().chunks(channel_count) {
            let left = frame[0];
            let right = if channel_count > 1 { frame[1] } else { left };
            out.push(left);
            out.push(right);
        }
    }
    if !RATES.contains(&source_rate) {
        return Err(format!("{}: a sample rate of {source_rate} Hz is not played", path.display()));
    }
    Ok(if source_rate == rate { out } else { resample(&out, source_rate, rate) })
}

/// The sample rates of a file that is played, in hertz.
///
/// Why: a file is made longer by the ratio of the rates, in memory. a header that says 1 hertz makes a file of some megabytes
/// 48000 times as long, and that ends the whole Tap.
const RATES: std::ops::RangeInclusive<u32> = 4_000..=768_000;

/// The files that are being decoded now. Why: `claim`.
static DECODING: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// The right to decode one file, until it is dropped. Why: see `claim`.
pub struct Claim(PathBuf);

/// Gives the right to decode `path`, or None while another thread has it.
///
/// Why: each request of a page looks for the tracks that are not decoded yet. Without this, each request during a long
/// decode started the same decode again.
pub fn claim(path: PathBuf) -> Option<Claim> {
    let mut decoding = DECODING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // (a closure: a Claim that is made and not given would take the right from the other thread)
    decoding.insert(path.clone()).then(|| Claim(path))
}

impl Claim {
    /// Gives the file. Why: the thread decodes the file that it has the right to.
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Claim {
    /// Gives the right back, also after a panic in the decoder.
    fn drop(&mut self) {
        DECODING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(&self.0);
    }
}

/// Changes the rate of interleaved stereo from `from` to `to`, with linear interpolation.
///
/// Why: files at 44.1 kilohertz and other rates must play at 48 kilohertz.
fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    let frame_count = input.len() / 2;
    if frame_count == 0 {
        return Vec::new();
    }
    let output_frames = (frame_count as u64 * to as u64 / from.max(1) as u64) as usize;
    let step = from as f64 / to as f64;
    let mut output = Vec::with_capacity(output_frames * 2);
    for output_frame in 0..output_frames {
        let position = output_frame as f64 * step;
        let before = (position as usize).min(frame_count - 1);
        let after = (before + 1).min(frame_count - 1);
        let fraction = (position - before as f64) as f32;
        for side in 0..2 {
            output.push(input[before * 2 + side] * (1.0 - fraction) + input[after * 2 + side] * fraction);
        }
    }
    output
}

#[cfg(test)]
mod tests {
    /// One file is decoded by one thread at a time.
    #[test]
    fn a_file_is_claimed_once() {
        let path = std::path::PathBuf::from("claimed-once.wav");
        let first = super::claim(path.clone()).unwrap();
        assert!(super::claim(path.clone()).is_none());
        assert!(super::claim("another.wav".into()).is_some());
        drop(first);
        assert!(super::claim(path).is_some());
    }

    /// A file that says it has a rate no audio has is refused before it is made longer.
    #[test]
    fn a_file_with_no_real_rate_is_refused() {
        let wav = |rate: u32| {
            let (samples, mut bytes) = ([0u8; 9_600], Vec::new());
            for part in [&b"RIFF"[..], &(36 + samples.len() as u32).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &1u16.to_le_bytes(), &rate.to_le_bytes(), &(rate.saturating_mul(2)).to_le_bytes(), &2u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &(samples.len() as u32).to_le_bytes(), &samples] {
                bytes.extend_from_slice(part);
            }
            let path = std::env::temp_dir().join(format!("wbs-decode-rate-carts-{}-{rate}.wav", std::process::id()));
            std::fs::write(&path, bytes).unwrap();
            let decoded = super::decode(&path, 48_000);
            let _ = std::fs::remove_file(&path);
            decoded
        };
        assert!(wav(44_100).is_ok());
        for rate in [1, 100, 3_999] {
            assert!(wav(rate).is_err_and(|error| error.contains("sample rate")), "{rate}");
        }
    }

    #[test]
    fn resamples_to_length() {
        let input = vec![0.0f32; 44_100 * 2];
        assert_eq!(super::resample(&input, 44_100, 48_000).len(), 48_000 * 2);
    }
}
