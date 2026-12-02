//! Band-limited resampling to the acoustic model's 16 kHz input.
//!
//! wav2vec2 was trained on 16 kHz speech, so anything above 8 kHz has to be
//! removed before the signal reaches the model. Linear interpolation is a
//! two-tap filter with no stopband: a 44.1 kHz MP3 folds its 8–22 kHz content
//! back onto the formants, and the model then hears a different word from the
//! one on the recording. That is the bug this module replaces.
//!
//! The filter is a Kaiser-windowed sinc, evaluated once per reduced output
//! phase and convolved as a polyphase FIR. For 44.1 kHz the ratio reduces to
//! 441/160, so there are 160 phase rows and 65 taps each: a 600 s window costs
//! ~0.6 G multiply-adds, which stays far below a second. A rate whose reduced
//! phase count is unhelpfully large falls back to evaluating the same kernel
//! per output instead of building an enormous table; phone rates never do.
//!
//! 16 kHz input is returned untouched, not filtered and re-quantised: the
//! clean fixture and any already-correct decode must stay bit-identical.

use std::f64::consts::PI;

/// Taps per phase. Odd so one tap sits on the sample nearest the output
/// position and the window is symmetric there. 65 gives a ~700 Hz transition
/// for 44.1 kHz into 16 kHz, comfortably below the 8 kHz stopband; halving the
/// tap count halved the cost for no sentence-start change on the fixtures.
const TAPS: usize = 65;

/// Kaiser shape. 8 puts the stopband below -80 dB, well under the acoustic
/// model's own noise floor.
const BETA: f64 = 8.0;

/// Keep the passband below the lower Nyquist instead of exactly on it, so the
/// transition band cannot straddle 8 kHz and fold its own skirt back in.
const CUTOFF: f64 = 0.95;

/// Above this many reduced phases the exact table is larger than the audio it
/// filters; a 1024-phase table plus linear phase selection is used instead.
const MAX_PHASES: usize = 4096;
/// Phases in the interpolation fallback. A 1024th of an input sample is far
/// below one output frame and the position stays exact, so there is no drift.
const FALLBACK_PHASES: usize = 1024;

/// Resample `samples` from `sample_rate` to 16 kHz.
pub(super) fn to_16k(samples: &[f32], sample_rate: u32) -> Vec<f32> {
    if sample_rate == 16_000 {
        return samples.to_vec();
    }
    if sample_rate == 0 || samples.is_empty() {
        return Vec::new();
    }
    let divisor = gcd(sample_rate as u64, 16_000);
    let phases = (16_000 / divisor) as usize;
    let step = sample_rate as u64 / divisor;
    let length = ((samples.len() as u64 * phases as u64 + step / 2) / step) as usize;
    let mut output = Vec::with_capacity(length);

    // Cycles per input sample. Downsampling keeps a guard band below the new
    // Nyquist; upsampling only has to remove images, which do not exist above
    // the input's own Nyquist.
    let cutoff = if sample_rate <= 16_000 {
        0.5
    } else {
        0.5 * 16_000.0 / sample_rate as f64 * CUTOFF
    };
    let half = TAPS as f64 / 2.0;
    let window_denominator = bessel_i0(BETA);

    if phases <= MAX_PHASES {
        let table = phase_table(phases, cutoff, half, window_denominator);
        for index in 0..length {
            let position = index as u64 * step;
            let base = position / phases as u64;
            let phase = (position % phases as u64) as usize;
            let coefficients = &table[phase * TAPS..(phase + 1) * TAPS];
            output.push(convolve(samples, base, coefficients));
        }
    } else {
        // An exotic rate (a prime sample rate, say) reduces to too many phases
        // to tabulate. Keep the exact position in f64 and pick the nearest
        // 1/1024 row: the phase error is under a thousandth of a sample and
        // does not accumulate.
        let table = phase_table(FALLBACK_PHASES, cutoff, half, window_denominator);
        for index in 0..length {
            let position = index as f64 * step as f64 / phases as f64;
            let base = position.floor() as u64;
            let fraction = position - base as f64;
            let phase =
                ((fraction * FALLBACK_PHASES as f64).round() as usize).min(FALLBACK_PHASES - 1);
            let coefficients = &table[phase * TAPS..(phase + 1) * TAPS];
            output.push(convolve(samples, base, coefficients));
        }
    }
    output
}

/// One coefficient row per possible fraction of an input sample.
///
/// Every row is normalised to unity DC gain: the truncation is not perfectly
/// symmetric at every phase, and an uncorrected row would modulate the signal
/// at the output rate. The step is also the resampler's gain, so exactness
/// matters more than it would for a display filter.
fn phase_table(phases: usize, cutoff: f64, half: f64, window_denominator: f64) -> Vec<f32> {
    let mut table = vec![0.0f32; phases * TAPS];
    for phase in 0..phases {
        let fraction = phase as f64 / phases as f64;
        let row = &mut table[phase * TAPS..(phase + 1) * TAPS];
        for (tap, coefficient) in row.iter_mut().enumerate() {
            *coefficient = kernel(
                tap as f64 - (TAPS as f64 - 1.0) / 2.0 - fraction,
                cutoff,
                half,
                window_denominator,
            ) as f32;
        }
        normalise(row);
    }
    table
}

/// One windowed-sinc tap at `offset` input samples from the output position.
fn kernel(offset: f64, cutoff: f64, half: f64, window_denominator: f64) -> f64 {
    let ratio = offset / half;
    if ratio <= -1.0 || ratio >= 1.0 {
        return 0.0;
    }
    let window = bessel_i0(BETA * (1.0 - ratio * ratio).max(0.0).sqrt()) / window_denominator;
    2.0 * cutoff * sinc(2.0 * cutoff * offset) * window
}

fn normalise(coefficients: &mut [f32]) {
    let sum: f32 = coefficients.iter().sum();
    if sum.abs() > 1e-12 {
        for coefficient in coefficients.iter_mut() {
            *coefficient /= sum;
        }
    }
}

/// Multiply one phase row over the input samples around `base`.
fn convolve(samples: &[f32], base: u64, coefficients: &[f32]) -> f32 {
    let first = base as isize - (TAPS as isize - 1) / 2;
    let end = first + TAPS as isize;
    let mut sum = 0.0f32;
    if first >= 0 && end <= samples.len() as isize {
        let window = &samples[first as usize..end as usize];
        // Four independent accumulators so the compiler can vectorise the
        // multiply-adds; one running sum serialises them. This is the hot loop
        // for a 44.1 kHz decode.
        let mut sums = [0.0f32; 4];
        let mut tap = 0usize;
        while tap + 4 <= TAPS {
            sums[0] += window[tap] * coefficients[tap];
            sums[1] += window[tap + 1] * coefficients[tap + 1];
            sums[2] += window[tap + 2] * coefficients[tap + 2];
            sums[3] += window[tap + 3] * coefficients[tap + 3];
            tap += 4;
        }
        sum = (sums[0] + sums[1]) + (sums[2] + sums[3]);
        while tap < TAPS {
            sum += window[tap] * coefficients[tap];
            tap += 1;
        }
        return sum;
    }
    // Only the first and last output samples run off the edge; a zero there is
    // a short fade-in, not a word the model needs.
    for (tap, coefficient) in coefficients.iter().enumerate() {
        let index = first + tap as isize;
        if index >= 0 && index < samples.len() as isize {
            sum += samples[index as usize] * coefficient;
        }
    }
    sum
}

fn sinc(value: f64) -> f64 {
    if value.abs() < 1e-9 {
        1.0
    } else {
        (PI * value).sin() / (PI * value)
    }
}

/// Zeroth-order modified Bessel function, enough terms for `BETA = 8`.
fn bessel_i0(value: f64) -> f64 {
    let squared = value * value / 4.0;
    let mut sum = 1.0;
    let mut term = 1.0;
    for order in 1..=24 {
        term *= squared / (order * order) as f64;
        sum += term;
    }
    sum
}

fn gcd(mut left: u64, mut right: u64) -> u64 {
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    left.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, hertz: f64, seconds: f64) -> Vec<f32> {
        let length = (rate as f64 * seconds) as usize;
        (0..length)
            .map(|index| (2.0 * PI * hertz * index as f64 / rate as f64).sin() as f32)
            .collect()
    }

    fn rms(samples: &[f32]) -> f64 {
        let sum: f64 = samples.iter().map(|value| (*value as f64).powi(2)).sum();
        (sum / samples.len().max(1) as f64).sqrt()
    }

    #[test]
    fn sixteen_kilohertz_is_returned_untouched() {
        let samples = sine(16_000, 440.0, 0.25);
        let output = to_16k(&samples, 16_000);
        assert_eq!(output, samples);
    }

    #[test]
    fn a_phone_and_a_wav_rate_keep_the_duration_and_the_tone() {
        for rate in [8_000, 22_050, 44_100, 48_000] {
            let input = sine(rate, 1_000.0, 0.5);
            let output = to_16k(&input, rate);
            let expected = (rate as f64 * 0.5 * 16_000.0 / rate as f64).round() as usize;
            assert!(
                output.len().abs_diff(expected) <= 1,
                "{rate} Hz produced {} samples, expected {expected}",
                output.len()
            );
            // Skip the filter's edges; the passband level is what the model
            // cares about.
            let middle = &output[output.len() / 8..output.len() * 7 / 8];
            let level = rms(middle);
            assert!(
                (level - 0.707).abs() < 0.02,
                "{rate} Hz: 1 kHz came through at {level}"
            );
        }
    }

    #[test]
    fn content_above_the_new_nyquist_is_removed_not_folded_back() {
        // 12 kHz is above 8 kHz. Without a low-pass it aliases to 4 kHz at
        // nearly full level, which is the bug the linear path had.
        let input = sine(44_100, 12_000.0, 0.5);
        let output = to_16k(&input, 44_100);
        let middle = &output[output.len() / 8..output.len() * 7 / 8];
        let level = rms(middle);
        assert!(level < 0.0005, "12 kHz aliased through at {level}");
    }

    #[test]
    fn an_exotic_rate_uses_the_interpolated_phases_and_keeps_the_tone() {
        // 44101 and 16000 are coprime, so the exact phase table would have
        // 16000 rows; this exercises the 1024-row fallback.
        let input = sine(44_101, 1_000.0, 0.25);
        let output = to_16k(&input, 44_101);
        assert!((output.len() as f64 - 4_000.0).abs() <= 1.0);
        let middle = &output[output.len() / 8..output.len() * 7 / 8];
        let level = rms(middle);
        assert!(
            (level - 0.707).abs() < 0.02,
            "1 kHz came through at {level}"
        );
    }

    #[test]
    #[ignore = "host timing; deliberately allocates ten minutes of 44.1 kHz"]
    fn ten_minutes_costs_well_under_a_second() {
        let input = sine(44_100, 440.0, 600.0);
        let started = std::time::Instant::now();
        let output = to_16k(&input, 44_100);
        let elapsed = started.elapsed().as_secs_f64();
        println!(
            "600 s of 44.1 kHz -> {} samples in {elapsed:.3} s",
            output.len()
        );
        assert!(elapsed < 1.0, "ten minutes took {elapsed:.3} s");
    }
}
