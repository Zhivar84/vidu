//! Pure-Rust stereo `f32` audio DSP pipeline for Vidu's native core.
//!
//! Includes:
//! - Mono / stereo channel selection
//! - Biquad EQ presets (Bass Boost, Vocal Clarity, Night Mode soft compressor, Cinema, Treble)
//! - Pitch-preserving WSOLA time-stretching (`0.25x..4.0x`) and simple linear resampling

use crate::controls::{AudioChannels, AudioEqPreset};
use std::f32::consts::PI;

#[derive(Clone, Copy, Default)]
struct BiquadState {
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

#[derive(Clone, Copy)]
struct BiquadCoeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Default for BiquadCoeffs {
    fn default() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }
}

impl BiquadCoeffs {
    fn peaking(freq_hz: f32, sample_rate: f32, q: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 0.05 || sample_rate <= 1.0 {
            return Self::default();
        }
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * (freq_hz / sample_rate).clamp(0.001, 0.45);
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let cos_w = w0.cos();
        let a0 = 1.0 + alpha / a;
        Self {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cos_w) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cos_w) / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }

    #[inline]
    fn process(&self, s: &mut BiquadState, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * s.x1 + self.b2 * s.x2 - self.a1 * s.y1 - self.a2 * s.y2;
        s.x2 = s.x1;
        s.x1 = x;
        s.y2 = s.y1;
        s.y1 = y;
        y
    }
}

/// Applies stereo/mono downmix, EQ biquads, and optional night-mode compression in place.
pub struct AudioDsp {
    sample_rate: f32,
    eq_preset: AudioEqPreset,
    coeffs: [BiquadCoeffs; 3],
    states: [[BiquadState; 2]; 3],
    // WSOLA state for pitch-preserving time stretch
    wsola_in: Vec<f32>,
    wsola_pos: f64,
    wsola_prev_tail: Vec<f32>,
    resample_pos: f64,
}

const WSOLA_WIN: usize = 1024;
const WSOLA_OVERLAP: usize = 256;
const WSOLA_SEARCH: usize = 256;

impl AudioDsp {
    pub fn new(sample_rate: u32) -> Self {
        let mut s = Self {
            sample_rate: sample_rate.max(8_000) as f32,
            eq_preset: AudioEqPreset::Off,
            coeffs: [BiquadCoeffs::default(); 3],
            states: [[BiquadState::default(); 2]; 3],
            wsola_in: Vec::new(),
            wsola_pos: 0.0,
            wsola_prev_tail: Vec::new(),
            resample_pos: 0.0,
        };
        s.set_eq(AudioEqPreset::Off);
        s
    }

    pub fn set_sample_rate(&mut self, sr: u32) {
        let sr_f = sr.max(8_000) as f32;
        if (self.sample_rate - sr_f).abs() > 1.0 {
            self.sample_rate = sr_f;
            let p = self.eq_preset.clone();
            self.set_eq(p);
        }
    }

    pub fn set_eq(&mut self, preset: AudioEqPreset) {
        let (low, mid, high) = match preset {
            AudioEqPreset::Off | AudioEqPreset::Flat => (0.0, 0.0, 0.0),
            AudioEqPreset::BassBoost => (7.0, 0.0, 1.0),
            AudioEqPreset::VocalBoost => (-2.0, 5.5, 2.0),
            AudioEqPreset::NightMode => (0.0, 2.0, -1.0),
            AudioEqPreset::Cinema => (4.5, 1.5, 3.5),
            AudioEqPreset::TrebleBoost => (-1.0, 0.0, 6.5),
            AudioEqPreset::Custom(b) => (
                (b[0] + b[1] + b[2]) / 3.0,
                (b[3] + b[4] + b[5] + b[6]) / 4.0,
                (b[7] + b[8] + b[9]) / 3.0,
            ),
        };
        self.coeffs[0] = BiquadCoeffs::peaking(100.0, self.sample_rate, 0.8, low);
        self.coeffs[1] = BiquadCoeffs::peaking(1_200.0, self.sample_rate, 1.0, mid);
        self.coeffs[2] = BiquadCoeffs::peaking(6_500.0, self.sample_rate, 0.8, high);
        self.eq_preset = preset;
    }

    pub fn reset(&mut self) {
        self.states = [[BiquadState::default(); 2]; 3];
        self.wsola_in.clear();
        self.wsola_pos = 0.0;
        self.wsola_prev_tail.clear();
        self.resample_pos = 0.0;
    }

    /// Processes interleaved stereo `f32` PCM (`input`) into `out` applying channel mode, EQ, and speed.
    pub fn process_stereo(
        &mut self,
        input: &[f32],
        out: &mut Vec<f32>,
        channels: AudioChannels,
        speed: f64,
        pitch_correction: bool,
    ) {
        out.clear();
        if input.len() < 2 {
            return;
        }
        let speed = speed.clamp(0.25, 4.0);
        let apply_eq = !matches!(self.eq_preset, AudioEqPreset::Off | AudioEqPreset::Flat);
        let night = matches!(self.eq_preset, AudioEqPreset::NightMode);

        // Apply channel mode + EQ first into a temporary path when speed != 1, or directly to `out`.
        let mut shaped = Vec::with_capacity(input.len());
        for frame in input.chunks_exact(2) {
            let (mut l, mut r) = (frame[0], frame[1]);
            if channels == AudioChannels::Mono {
                let m = 0.5 * (l + r);
                l = m;
                r = m;
            }
            if apply_eq {
                for b in 0..3 {
                    l = self.coeffs[b].process(&mut self.states[b][0], l);
                    r = self.coeffs[b].process(&mut self.states[b][1], r);
                }
            }
            if night {
                // Soft-knee loudness lift + peak limiter for quiet dialogue at night.
                l = soft_compress(l * 1.6);
                r = soft_compress(r * 1.6);
            }
            shaped.push(l);
            shaped.push(r);
        }

        if (speed - 1.0).abs() < 0.01 {
            out.extend_from_slice(&shaped);
            return;
        }

        if !pitch_correction {
            // Simple linear resampling (changes pitch proportionally to speed, like mpv --audio-pitch-correction=no).
            let in_frames = shaped.len() / 2;
            let mut pos = self.resample_pos;
            while pos + 1.0 < in_frames as f64 {
                let i0 = pos as usize;
                let frac = (pos - i0 as f64) as f32;
                let l = shaped[i0 * 2] * (1.0 - frac) + shaped[(i0 + 1) * 2] * frac;
                let r = shaped[i0 * 2 + 1] * (1.0 - frac) + shaped[(i0 + 1) * 2 + 1] * frac;
                out.push(l);
                out.push(r);
                pos += speed;
            }
            self.resample_pos = (pos - in_frames as f64).max(0.0);
            return;
        }

        // Pitch-preserving WSOLA time-stretching for `0.25x..4.0x`.
        self.wsola_in.extend_from_slice(&shaped);
        let hop_out = WSOLA_WIN - WSOLA_OVERLAP;
        let hop_in = hop_out as f64 * speed;
        let total_frames = self.wsola_in.len() / 2;

        while (self.wsola_pos as usize) + WSOLA_WIN + WSOLA_SEARCH < total_frames {
            let nom = self.wsola_pos as usize;
            let best = if self.wsola_prev_tail.len() == WSOLA_OVERLAP * 2 {
                find_best_overlap(&self.wsola_in, nom, WSOLA_SEARCH, &self.wsola_prev_tail)
            } else {
                nom
            };
            // Crossfade overlap region with previous window tail.
            if self.wsola_prev_tail.len() == WSOLA_OVERLAP * 2 {
                for i in 0..WSOLA_OVERLAP {
                    let w = i as f32 / WSOLA_OVERLAP as f32;
                    let idx = (best + i) * 2;
                    out.push(self.wsola_prev_tail[i * 2] * (1.0 - w) + self.wsola_in[idx] * w);
                    out.push(self.wsola_prev_tail[i * 2 + 1] * (1.0 - w) + self.wsola_in[idx + 1] * w);
                }
            } else {
                for i in 0..WSOLA_OVERLAP {
                    let idx = (best + i) * 2;
                    out.push(self.wsola_in[idx]);
                    out.push(self.wsola_in[idx + 1]);
                }
            }
            // Emit non-overlapping body.
            for i in WSOLA_OVERLAP..hop_out {
                let idx = (best + i) * 2;
                out.push(self.wsola_in[idx]);
                out.push(self.wsola_in[idx + 1]);
            }
            // Save tail for next window crossfade.
            let tail_start = (best + hop_out) * 2;
            let tail_end = (best + WSOLA_WIN) * 2;
            self.wsola_prev_tail.clear();
            self.wsola_prev_tail
                .extend_from_slice(&self.wsola_in[tail_start..tail_end]);
            self.wsola_pos += hop_in;
        }

        // Discard already-consumed input frames so buffer stays tiny and bounded.
        let consume_frames = (self.wsola_pos as usize).saturating_sub(WSOLA_SEARCH / 2);
        if consume_frames > 0 && consume_frames * 2 <= self.wsola_in.len() {
            self.wsola_in.drain(..consume_frames * 2);
            self.wsola_pos -= consume_frames as f64;
        }
    }
}

#[inline]
fn soft_compress(x: f32) -> f32 {
    x.tanh() * 0.92
}

fn find_best_overlap(input: &[f32], nominal: usize, search: usize, target: &[f32]) -> usize {
    let mut best_off = 0usize;
    let mut best_score = f32::NEG_INFINITY;
    let step = 2usize; // stride by 2 samples for fast similarity search
    for off in 0..=search {
        let base = (nominal + off) * 2;
        let mut score = 0.0_f32;
        let mut i = 0;
        while i < WSOLA_OVERLAP {
            let s_l = input[base + i * 2];
            let s_r = input[base + i * 2 + 1];
            score += s_l * target[i * 2] + s_r * target[i * 2 + 1];
            i += step;
        }
        if score > best_score {
            best_score = score;
            best_off = off;
        }
    }
    nominal + best_off
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mono_and_eq_modify_samples_cleanly() {
        let mut dsp = AudioDsp::new(48_000);
        let input: Vec<f32> = (0..1000)
            .flat_map(|i| {
                let s = (i as f32 * 0.05).sin() * 0.4;
                [s, -s]
            })
            .collect();
        let mut out = Vec::new();
        dsp.process_stereo(&input, &mut out, AudioChannels::Mono, 1.0, true);
        assert_eq!(out.len(), input.len());
        assert!(out.iter().all(|&v| v.abs() < 1e-6));

        dsp.set_eq(AudioEqPreset::BassBoost);
        let sine: Vec<f32> = (0..2048)
            .flat_map(|i| {
                let v = (2.0 * PI * 100.0 * i as f32 / 48_000.0).sin() * 0.2;
                [v, v]
            })
            .collect();
        dsp.process_stereo(&sine, &mut out, AudioChannels::Stereo, 1.0, true);
        let in_rms = (sine.iter().map(|v| v * v).sum::<f32>() / sine.len() as f32).sqrt();
        let out_rms = (out.iter().map(|v| v * v).sum::<f32>() / out.len() as f32).sqrt();
        assert!(out_rms > in_rms * 1.4, "bass boost should raise 100Hz energy");
    }

    #[test]
    fn wsola_speed_2x_shortens_output() {
        let mut dsp = AudioDsp::new(48_000);
        let input: Vec<f32> = (0..16_000)
            .flat_map(|i| {
                let v = (2.0 * PI * 440.0 * i as f32 / 48_000.0).sin() * 0.3;
                [v, v]
            })
            .collect();
        let mut out = Vec::new();
        dsp.process_stereo(&input, &mut out, AudioChannels::Stereo, 2.0, true);
        assert!(out.len() > 2_000);
        assert!(out.len() < input.len() * 3 / 4);
    }
}
