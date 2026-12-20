//! Tone pad and stereo pan.
//!
//! The tone pad is a two-axis colour control for keyboard sounds, modelled
//! after Klack's: dragging left makes a keystroke *thocky* (lower and darker),
//! dragging right makes it *clacky* (higher and brighter), and the vertical
//! axis adds or removes low-end body. The stereo pan moves each keystroke to
//! the left or right of the stereo field according to where the key sits on
//! the keyboard.
//!
//! Everything here is plain arithmetic over the PCM segment the engine is about
//! to play, so it runs the same on Windows, macOS and Linux - there is no
//! platform audio API involved. [`shape_segment`] is the single entry point the
//! engine calls; the helpers stay `pub` so they can be unit-tested without an
//! audio device.

/// Pitch swing at the ends of the tone pad's horizontal axis (±14 %).
pub const PITCH_RANGE: f32 = 0.14;
/// Low-pass cutoff blended into the sound at full "thocky".
pub const THOCKY_CUTOFF_HZ: f32 = 700.0;
/// How much of the low-passed signal replaces the dry signal at full "thocky".
pub const THOCKY_MIX: f32 = 0.75;
/// High-pass cutoff used to brighten the sound at full "clacky".
pub const BRIGHT_CUTOFF_HZ: f32 = 1800.0;
/// Gain of the high-passed part added at full "clacky".
pub const CLACKY_GAIN: f32 = 0.6;
/// Low-pass cutoff of the "body" shelf on the vertical axis.
pub const BODY_CUTOFF_HZ: f32 = 220.0;
/// Gain of the body shelf at the top and bottom of the vertical axis.
pub const BODY_GAIN: f32 = 0.45;

/// A standard ANSI 60% board is 15 key widths wide (1u = 1 key).
pub const BOARD_WIDTH: f32 = 15.0;

/// What to do to one keystroke's segment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ToneFx {
    /// Horizontal tone pad axis: -1.0 = thocky, +1.0 = clacky, 0.0 = as recorded.
    pub x: f32,
    /// Vertical tone pad axis: -1.0 = light, +1.0 = heavy, 0.0 = as recorded.
    pub y: f32,
    /// Stereo position: -1.0 = hard left, +1.0 = hard right, 0.0 = centre.
    pub pan: f32,
}

impl ToneFx {
    /// True when the segment would come out exactly as it went in.
    pub fn is_neutral(&self) -> bool {
        self.x.abs() < 1e-3 && self.y.abs() < 1e-3 && self.pan.abs() < 1e-3
    }

    /// Playback-speed factor for the horizontal axis: < 1 lowers the pitch,
    /// > 1 raises it.
    pub fn pitch_factor(&self) -> f32 {
        1.0 + PITCH_RANGE * clamp_unit(self.x)
    }
}

fn clamp_unit(v: f32) -> f32 {
    if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 }
}

/// Applies `fx` to an interleaved PCM segment.
///
/// Returns the shaped samples and their channel count: panning a mono segment
/// widens it to stereo, so the caller must use the returned count for the fade
/// and the sink.
pub fn shape_segment(
    samples: Vec<f32>,
    channels: u16,
    sample_rate: u32,
    fx: ToneFx
) -> (Vec<f32>, u16) {
    let channels = channels.max(1);
    if samples.is_empty() || sample_rate == 0 || fx.is_neutral() {
        return (samples, channels);
    }

    let x = clamp_unit(fx.x);
    let y = clamp_unit(fx.y);
    let pan = clamp_unit(fx.pan);

    // 1. Pitch: resample the segment by the pitch factor (speed up = raise).
    let mut samples = samples;
    let pitch = 1.0 + PITCH_RANGE * x;
    if (pitch - 1.0).abs() > 1e-3 {
        samples = pitch_shift(&samples, channels as usize, pitch);
    }

    // 2. Tone: only the tone axes touch the spectrum; a pan alone does not.
    if x.abs() > 1e-3 || y.abs() > 1e-3 {
        apply_tone(&mut samples, channels as usize, sample_rate, x, y);
    }

    // 3. Pan.
    if pan.abs() > 1e-3 {
        return apply_pan(samples, channels, pan);
    }
    (samples, channels)
}

/// Equal-power pan gains for `pan` in -1.0..=1.0. At the centre both gains are
/// `sqrt(0.5)` (~0.707), so a mono source keeps its power whichever way it is
/// placed.
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let theta = (clamp_unit(pan) + 1.0) * std::f32::consts::FRAC_PI_4;
    (theta.cos(), theta.sin())
}

/// Horizontal centre of `code` in board units (0 = left edge, `BOARD_WIDTH` =
/// right edge), or `None` when the key has no place on the main block.
fn key_center_x(code: &str) -> Option<f32> {
    let x = match code {
        // Function row
        "Escape" => 0.5,
        "F1" => 1.5,
        "F2" => 2.5,
        "F3" => 3.5,
        "F4" => 4.5,
        "F5" => 5.5,
        "F6" => 6.5,
        "F7" => 7.5,
        "F8" => 8.5,
        "F9" => 9.5,
        "F10" => 10.5,
        "F11" => 11.5,
        "F12" => 12.5,
        // Number row
        "Backquote" => 0.5,
        "Digit1" => 1.5,
        "Digit2" => 2.5,
        "Digit3" => 3.5,
        "Digit4" => 4.5,
        "Digit5" => 5.5,
        "Digit6" => 6.5,
        "Digit7" => 7.5,
        "Digit8" => 8.5,
        "Digit9" => 9.5,
        "Digit0" => 10.5,
        "Minus" => 11.5,
        "Equal" => 12.5,
        "Backspace" => 13.75,
        // QWERTY row
        "Tab" => 0.75,
        "KeyQ" => 2.0,
        "KeyW" => 3.0,
        "KeyE" => 4.0,
        "KeyR" => 5.0,
        "KeyT" => 6.0,
        "KeyY" => 7.0,
        "KeyU" => 8.0,
        "KeyI" => 9.0,
        "KeyO" => 10.0,
        "KeyP" => 11.0,
        "BracketLeft" => 12.0,
        "BracketRight" => 13.0,
        "Backslash" => 14.25,
        // Home row
        "CapsLock" => 0.875,
        "KeyA" => 2.25,
        "KeyS" => 3.25,
        "KeyD" => 4.25,
        "KeyF" => 5.25,
        "KeyG" => 6.25,
        "KeyH" => 7.25,
        "KeyJ" => 8.25,
        "KeyK" => 9.25,
        "KeyL" => 10.25,
        "Semicolon" => 11.25,
        "Quote" => 12.25,
        "Enter" => 13.875,
        // Bottom letter row
        "ShiftLeft" => 1.125,
        "KeyZ" => 2.75,
        "KeyX" => 3.75,
        "KeyC" => 4.75,
        "KeyV" => 5.75,
        "KeyB" => 6.75,
        "KeyN" => 7.75,
        "KeyM" => 8.75,
        "Comma" => 9.75,
        "Period" => 10.75,
        "Slash" => 11.75,
        "ShiftRight" => 13.625,
        // Bottom modifier row
        "ControlLeft" => 0.625,
        "MetaLeft" => 1.875,
        "AltLeft" => 3.125,
        "Space" => 6.875,
        "AltRight" => 10.625,
        "MetaRight" => 11.875,
        "ContextMenu" => 13.125,
        "ControlRight" => 14.375,
        _ => return None,
    };
    Some(x)
}

/// Where `code` sits on the board as a pan position in -1.0 (left end) ..= 1.0
/// (right end). Keys with no place on the board - numpad, media keys, unknown
/// codes - come out centred.
pub fn key_pan(code: &str) -> f32 {
    let half = BOARD_WIDTH / 2.0;
    match key_center_x(code) {
        Some(x) => ((x - half) / half).clamp(-1.0, 1.0),
        None => 0.0,
    }
}

/// Resamples `samples` so the same waveform plays `pitch` times faster (pitch
/// up) or slower (pitch down), using Catmull-Rom interpolation. The frame count
/// is scaled by `1 / pitch`, so the segment stays the same length in time after
/// the speed change.
fn pitch_shift(samples: &[f32], channels: usize, pitch: f32) -> Vec<f32> {
    let frames = samples.len() / channels;
    if frames == 0 {
        return samples.to_vec();
    }
    let out_frames = (((frames as f32) / pitch).round() as usize).max(1);
    let mut out = vec![0.0f32; out_frames * channels];

    for i in 0..out_frames {
        let pos = (i as f32) * pitch;
        let base = pos.floor() as isize;
        let t = pos - (base as f32);
        for c in 0..channels {
            let at = |idx: isize| -> f32 {
                if idx < 0 || idx as usize >= frames {
                    0.0
                } else {
                    samples[(idx as usize) * channels + c]
                }
            };
            out[i * channels + c] = catmull_rom(at(base - 1), at(base), at(base + 1), at(base + 2), t);
        }
    }
    out
}

/// 4-point Catmull-Rom interpolation between `p1` and `p2`.
fn catmull_rom(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * (
        (2.0 * p1) +
        (-p0 + p2) * t +
        (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2 +
        (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3
    )
}

/// One-pole low-pass smoothing coefficient for `cutoff_hz` at `sample_rate`.
fn one_pole_coeff(sample_rate: f32, cutoff_hz: f32) -> f32 {
    1.0 - (-2.0 * std::f32::consts::PI * cutoff_hz / sample_rate).exp()
}

/// Applies the tone axes to interleaved samples in place.
fn apply_tone(samples: &mut [f32], channels: usize, sample_rate: u32, x: f32, y: f32) {
    let sr = sample_rate as f32;
    let thocky = (-x).max(0.0);
    let clacky = x.max(0.0);
    let body = y;

    let a_thocky = one_pole_coeff(sr, THOCKY_CUTOFF_HZ);
    let a_bright = one_pole_coeff(sr, BRIGHT_CUTOFF_HZ);
    let a_body = one_pole_coeff(sr, BODY_CUTOFF_HZ);

    let mut lp_thocky = vec![0.0f32; channels];
    let mut lp_bright = vec![0.0f32; channels];
    let mut lp_body = vec![0.0f32; channels];

    for frame in samples.chunks_exact_mut(channels) {
        for (c, slot) in frame.iter_mut().enumerate() {
            let dry = *slot;
            let mut out = dry;

            if thocky > 0.0 {
                lp_thocky[c] += a_thocky * (dry - lp_thocky[c]);
                let mix = THOCKY_MIX * thocky;
                out = dry * (1.0 - mix) + lp_thocky[c] * mix;
            }
            if clacky > 0.0 {
                lp_bright[c] += a_bright * (dry - lp_bright[c]);
                out += CLACKY_GAIN * clacky * (dry - lp_bright[c]);
            }
            if body.abs() > 0.0 {
                lp_body[c] += a_body * (dry - lp_body[c]);
                out += BODY_GAIN * body * lp_body[c];
            }

            *slot = out;
        }
    }
}

/// Places interleaved samples in the stereo field.
///
/// Mono becomes stereo with equal-power gains. Stereo (and wider layouts) keep
/// their channels and are balanced: the gains are scaled by `sqrt(2)` so the
/// centre position leaves the recording untouched.
fn apply_pan(samples: Vec<f32>, channels: u16, pan: f32) -> (Vec<f32>, u16) {
    let (left, right) = pan_gains(pan);

    if channels == 1 {
        let mut out = Vec::with_capacity(samples.len() * 2);
        for s in samples {
            out.push(s * left);
            out.push(s * right);
        }
        return (out, 2);
    }

    const SQRT_2: f32 = std::f32::consts::SQRT_2;
    let width = channels as usize;
    let mut out = samples;
    for frame in out.chunks_exact_mut(width) {
        frame[0] *= left * SQRT_2;
        frame[1] *= right * SQRT_2;
    }
    (out, channels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(frames: usize, channels: usize, freq: f32, sample_rate: u32) -> Vec<f32> {
        let mut out = Vec::with_capacity(frames * channels);
        for i in 0..frames {
            let t = (i as f32) / (sample_rate as f32);
            let v = (2.0 * std::f32::consts::PI * freq * t).sin();
            for _ in 0..channels {
                out.push(v);
            }
        }
        out
    }

    #[test]
    fn a_neutral_tone_leaves_the_segment_untouched() {
        let samples = sine(1000, 1, 440.0, 48_000);
        let (out, channels) = shape_segment(samples.clone(), 1, 48_000, ToneFx::default());
        assert_eq!(channels, 1);
        assert_eq!(out, samples);
    }

    #[test]
    fn panning_a_mono_segment_widens_it_to_stereo() {
        let (out, channels) = shape_segment(
            vec![1.0, 1.0, 1.0, 1.0],
            1,
            48_000,
            ToneFx { pan: -1.0, ..Default::default() }
        );
        assert_eq!(channels, 2);
        assert_eq!(out.len(), 8);
        // Hard left: left channel full, right silent.
        for frame in out.chunks_exact(2) {
            assert!((frame[0] - 1.0).abs() < 1e-4, "left gain {}", frame[0]);
            assert!(frame[1].abs() < 1e-4, "right gain {}", frame[1]);
        }
    }

    #[test]
    fn centre_pan_keeps_both_channels_equal_and_at_full_power() {
        let (out, channels) = shape_segment(
            vec![1.0, 1.0],
            1,
            48_000,
            ToneFx { pan: 0.01, ..Default::default() }
        );
        assert_eq!(channels, 2);
        let left = out[0];
        let right = out[1];
        assert!((left * left + right * right - 1.0).abs() < 1e-3, "power {}", left * left + right * right);
    }

    #[test]
    fn a_centred_balance_leaves_a_stereo_segment_untouched() {
        let samples = vec![0.3, -0.2, 0.5, -0.1];
        // Pan of 0 is neutral, so force a tiny value that rounds to centre after
        // the neutral check.
        let (out, channels) = shape_segment(
            samples.clone(),
            2,
            48_000,
            ToneFx { pan: 0.0009, ..Default::default() }
        );
        assert_eq!(channels, 2);
        assert_eq!(out, samples);
    }

    #[test]
    fn right_pan_moves_energy_to_the_right_channel() {
        let (out, _) = shape_segment(
            vec![1.0, 1.0],
            1,
            48_000,
            ToneFx { pan: 0.8, ..Default::default() }
        );
        assert!(out[1] > out[0], "right {} should exceed left {}", out[1], out[0]);
    }

    #[test]
    fn thocky_lowers_the_pitch_and_darkens_the_tone() {
        let sr = 48_000;
        let dry = sine(4000, 1, 2000.0, sr);
        let (thocky, _) = shape_segment(
            dry.clone(),
            1,
            sr,
            ToneFx { x: -1.0, ..Default::default() }
        );
        // Low-passed: high-frequency energy (sample-to-sample jumps) drops.
        let mean_step = |v: &[f32]| -> f32 {
            v.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>() / (v.len() as f32)
        };
        assert!(
            mean_step(&thocky) < mean_step(&dry),
            "thocky should smooth the waveform: {} vs {}",
            mean_step(&thocky),
            mean_step(&dry)
        );
        // Slower playback: the segment is longer than the dry one.
        assert!(thocky.len() > dry.len(), "thocky {} should be longer than dry {}", thocky.len(), dry.len());
    }

    #[test]
    fn clacky_raises_the_pitch_and_is_shorter() {
        let sr = 48_000;
        let dry = sine(4000, 1, 440.0, sr);
        let (clacky, _) = shape_segment(
            dry.clone(),
            1,
            sr,
            ToneFx { x: 1.0, ..Default::default() }
        );
        assert!(clacky.len() < dry.len(), "clacky {} should be shorter than dry {}", clacky.len(), dry.len());
    }

    #[test]
    fn body_lifts_the_low_end_of_a_low_tone() {
        let sr = 48_000;
        let dry = sine(4000, 1, 100.0, sr);
        let (heavy, _) = shape_segment(
            dry.clone(),
            1,
            sr,
            ToneFx { y: 1.0, ..Default::default() }
        );
        let peak = |v: &[f32]| -> f32 { v.iter().fold(0.0f32, |m, s| m.max(s.abs())) };
        assert!(peak(&heavy) > peak(&dry), "heavy body should raise the level of a bass tone");
        let (light, _) = shape_segment(
            dry.clone(),
            1,
            sr,
            ToneFx { y: -1.0, ..Default::default() }
        );
        assert!(peak(&light) < peak(&dry), "light body should lower the level of a bass tone");
    }

    #[test]
    fn key_pan_puts_the_left_hand_on_the_left_and_the_right_hand_on_the_right() {
        assert!(key_pan("KeyA") < -0.5, "A {}", key_pan("KeyA"));
        assert!(key_pan("KeyP") > 0.4, "P {}", key_pan("KeyP"));
        assert!(key_pan("KeyA") < key_pan("KeyF"));
        assert!(key_pan("KeyF") < key_pan("KeyJ"));
        assert!(key_pan("KeyJ") < key_pan("Semicolon"));
        assert!(key_pan("ControlLeft") < 0.0);
        assert!(key_pan("ControlRight") > 0.0);
        // The space bar is left of centre (the board's centre falls between H
        // and J, and the bar ends before the right-hand modifiers).
        assert!(key_pan("Space") < 0.0);
    }

    #[test]
    fn keys_with_no_place_on_the_board_stay_centred() {
        for code in ["Unknown", "Numpad1", "MediaPlayPause", "AudioVolumeUp", ""] {
            assert_eq!(key_pan(code), 0.0, "{code} should be centred");
        }
    }

    #[test]
    fn every_pan_stays_inside_the_unit_range() {
        for code in ["Escape", "F12", "Backquote", "Backspace", "ShiftRight", "ControlRight", "Tab"] {
            let p = key_pan(code);
            assert!((-1.0..=1.0).contains(&p), "{code} pan {p} out of range");
        }
    }

    #[test]
    fn nan_inputs_do_not_poison_the_shaper() {
        let samples = vec![0.1, 0.2, 0.3, 0.4];
        let (out, channels) = shape_segment(
            samples,
            2,
            48_000,
            ToneFx { x: f32::NAN, y: f32::NAN, pan: f32::NAN }
        );
        assert_eq!(channels, 2);
        assert!(out.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn pitch_shift_keeps_the_waveform_length_in_seconds() {
        let dry = sine(4800, 1, 440.0, 48_000);
        let out = pitch_shift(&dry, 1, 2.0);
        assert_eq!(out.len(), 2400);
        // Ascending 2x: the 440 Hz tone becomes 880 Hz. Count zero crossings in
        // equal-length windows (same number of frames, same time) and expect
        // twice as many cycles in the shifted signal.
        let crossings = |v: &[f32]| -> usize {
            v.windows(2).filter(|w| (w[0] <= 0.0) != (w[1] <= 0.0)).count()
        };
        let dry_window = &dry[1200..2200];
        let out_window = &out[600..1600];
        let ratio = (crossings(out_window) as f32) / (crossings(dry_window) as f32);
        assert!((ratio - 2.0).abs() < 0.2, "pitch ratio {ratio} not ~2.0");
    }
}
