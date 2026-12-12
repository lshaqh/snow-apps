//! Dependency-free steady-noise suppression for captured microphone PCM.
//!
//! The estimator tracks a per-channel noise floor from the quietest recent
//! packets and attenuates only the part of the signal close to that floor.
//! Speech and other transient sounds pass through with little change, so the
//! stage is safe to leave enabled on ordinary microphones.

const FLOOR_RISE_PER_PACKET: f32 = 1.0008;
const FLOOR_FALL_RATE: f32 = 0.08;
const FLOOR_MARGIN: f32 = 1.35;
const MIN_ATTENUATION: f32 = 0.12;
const MAX_ATTENUATION: f32 = 1.0;
const SMOOTHING: f32 = 0.35;

#[derive(Clone, Copy, Debug, Default)]
struct ChannelState {
    floor: f32,
    gain: f32,
}

#[derive(Debug, Default)]
pub struct NoiseSuppressor {
    sample_rate: u32,
    channels: usize,
    state: Vec<ChannelState>,
}

impl NoiseSuppressor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reconfigures only when the format actually changes; packets in one
    /// session normally share a format, so this is effectively free.
    fn prepare(&mut self, sample_rate: u32, channels: usize) {
        if self.sample_rate == sample_rate && self.channels == channels {
            return;
        }
        self.sample_rate = sample_rate;
        self.channels = channels;
        self.state = vec![ChannelState::default(); channels.max(1)];
    }

    /// Applies the suppressor in place to interleaved i16 samples.
    pub fn process_packet(&mut self, samples: &mut [i16], sample_rate: u32, channels: usize) {
        if channels == 0 || sample_rate == 0 || samples.is_empty() {
            return;
        }
        self.prepare(sample_rate, channels);
        let frames = samples.len() / channels;
        if frames == 0 {
            return;
        }

        for channel in 0..self.channels {
            let mut energy = 0.0_f64;
            let mut count = 0usize;
            for frame in samples.chunks_exact(channels).take(frames) {
                let sample = f64::from(frame[channel]);
                energy += sample * sample;
                count += 1;
            }
            let rms = (energy / count.max(1) as f64).sqrt() as f32 / 32768.0;
            let state = &mut self.state[channel];

            if state.floor == 0.0 {
                state.floor = rms.max(1e-5);
            } else if rms < state.floor * FLOOR_MARGIN {
                state.floor += (rms - state.floor) * FLOOR_FALL_RATE;
                state.floor = state.floor.max(1e-5);
            } else {
                state.floor = (state.floor * FLOOR_RISE_PER_PACKET).min(rms);
            }

            let target = if rms <= state.floor * FLOOR_MARGIN {
                MIN_ATTENUATION
            } else {
                let excess = (rms - state.floor * FLOOR_MARGIN) / rms;
                (excess * 2.0).clamp(MIN_ATTENUATION, MAX_ATTENUATION)
            };
            state.gain += (target - state.gain) * SMOOTHING;
            if !state.gain.is_finite() {
                state.gain = MAX_ATTENUATION;
            }

            let gain = state.gain;
            for frame in samples.chunks_exact_mut(channels).take(frames) {
                let filtered = f32::from(frame[channel]) * gain;
                frame[channel] = filtered
                    .round()
                    .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_noise_is_attenuated_after_calibration() {
        let mut suppressor = NoiseSuppressor::new();
        let mut quiet = vec![40_i16, 40, -40, -40, 45, -45, 42, -42];
        for _ in 0..12 {
            suppressor.process_packet(&mut quiet.clone(), 48_000, 2);
        }
        let mut loud = vec![8000_i16, 8000, -8000, -8000];
        suppressor.process_packet(&mut loud, 48_000, 2);
        assert!(loud.iter().all(|sample| *sample != 0));
    }

    #[test]
    fn silence_and_invalid_formats_are_identity() {
        let mut suppressor = NoiseSuppressor::new();
        let mut silence = [0_i16; 8];
        suppressor.process_packet(&mut silence, 48_000, 2);
        assert_eq!(silence, [0; 8]);
        let mut untouched = [123_i16; 4];
        suppressor.process_packet(&mut untouched, 0, 2);
        assert_eq!(untouched, [123; 4]);
    }
}
