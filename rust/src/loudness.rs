// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Loudness-matched playout: the integrated loudness of one decoded cart file, and the gain that brings it to the target.
//!
//! The measurement is ITU-R BS.1770 with the gates of EBU (European Broadcasting Union) Tech 3341, from the
//! `wbs-fault-detectors` crate. The target is that of EBU R 128: -23 LUFS (Loudness Units relative to Full Scale). A gain
//! never takes the sample peak of the file over -1 dBFS (decibels relative to full scale); it is not a true-peak limiter.
//!
//! Why a separate file: the measurement is one job. Used by: player.rs (a decode thread measures each file once).

use wbs_fault_detectors::loudness::{ProgrammeLoudness, Weighting};

/// The loudness that a matched cart plays at, LUFS.
pub(crate) const TARGET_LOUDNESS: f64 = -23.0;
/// The highest sample peak of a matched cart, dBFS.
const PEAK_CEILING_DECIBELS: f64 = -1.0;

/// The integrated loudness of interleaved stereo `samples` at `rate` hertz, LUFS. None for a file shorter than one
/// gating block (400 milliseconds), or with no block over the absolute gate (silence).
pub(crate) fn integrated_loudness(samples: &[f32], rate: u32) -> Option<f64> {
    let block_frames = rate as usize / 10;
    let mut filters = [Weighting::new(rate as f64), Weighting::new(rate as f64)];
    let mut programme = ProgrammeLoudness::default();
    for block in samples.chunks_exact(block_frames * 2) {
        let mut sum = 0.0;
        for frame in block.chunks_exact(2) {
            for (filter, sample) in filters.iter_mut().zip(frame) {
                let weighted = filter.step(*sample as f64);
                sum += weighted * weighted;
            }
        }
        programme.block(sum / block_frames as f64);
    }
    programme.integrated()
}

/// The gain, in decibels, that brings a file of `loudness` to the target, held so that the peak of `samples` stays at
/// or under the ceiling. A file with no loudness (too short, or silent) keeps its level.
pub(crate) fn match_gain_decibels(samples: &[f32], loudness: Option<f64>) -> f64 {
    let Some(loudness) = loudness else { return 0.0 };
    let peak = samples.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    if peak <= 0.0 {
        return 0.0;
    }
    (TARGET_LOUDNESS - loudness).min(PEAK_CEILING_DECIBELS - 20.0 * (peak as f64).log10())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four seconds of a 997 hertz sine in both channels, with its peak at `decibels` dBFS.
    fn sine(decibels: f64) -> Vec<f32> {
        let amplitude = 10f64.powf(decibels / 20.0);
        (0..48_000 * 4).flat_map(|frame| [(amplitude * (std::f64::consts::TAU * 997.0 * frame as f64 / 48_000.0).sin()) as f32; 2]).collect()
    }

    /// EBU Tech 3341: a stereo 997 hertz sine at -23 dBFS reads -23 LUFS, so a sine at another level reads its peak.
    #[test]
    fn a_sine_reads_its_level_and_is_brought_to_the_target() {
        for decibels in [-33.0, -23.0, -6.0] {
            let samples = sine(decibels);
            let loudness = integrated_loudness(&samples, 48_000).unwrap();
            assert!((loudness - decibels).abs() < 0.1, "{decibels}: {loudness}");
            let gain = match_gain_decibels(&samples, Some(loudness));
            assert!((loudness + gain - TARGET_LOUDNESS).abs() < 1e-9, "{decibels}: {gain}");
        }
    }

    /// A quiet file with one high peak is raised only to the ceiling.
    #[test]
    fn a_boost_stops_at_the_peak_ceiling() {
        let mut samples = sine(-40.0);
        samples[100] = 0.5; // -6.02 dBFS
        let gain = match_gain_decibels(&samples, integrated_loudness(&samples, 48_000));
        assert!((gain - 5.02).abs() < 0.01, "{gain}");
    }

    #[test]
    fn silence_and_a_very_short_file_keep_their_level() {
        assert_eq!(integrated_loudness(&vec![0.0; 96_000], 48_000), None);
        assert_eq!(integrated_loudness(&sine(-6.0)[..9_600], 48_000), None);
        assert_eq!(match_gain_decibels(&[0.5, 0.5], None), 0.0);
    }
}
