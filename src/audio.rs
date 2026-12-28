use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

pub const TARGET_SAMPLE_RATE: u32 = tinyasr::SAMPLE_RATE; // 16_000

pub fn list_input_devices() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devices) = host.input_devices() else {
        return Vec::new();
    };
    devices.filter_map(|d| d.name().ok()).collect()
}

pub struct AudioCapture {
    _stream: Stream,
}

impl AudioCapture {
    pub fn start(
        device_name: Option<&str>,
        tx: Sender<Vec<f32>>,
        rms_bits: Arc<AtomicU32>,
        active: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let host = cpal::default_host();
        let device = if let Some(name) = device_name {
            host.input_devices()
                .map_err(|e| format!("enumerate audio devices: {e}"))?
                .find(|d| d.name().ok().as_deref() == Some(name))
                .or_else(|| host.default_input_device())
        } else {
            host.default_input_device()
        }
        .ok_or_else(|| "No input microphone found".to_string())?;

        let supported = device
            .default_input_config()
            .map_err(|e| format!("default input config: {e}"))?;

        let sample_format = supported.sample_format();
        let config: StreamConfig = supported.into();
        let channels = config.channels as usize;
        let in_rate = config.sample_rate.0;

        let err_fn = |err| {
            eprintln!("Audio stream error: {err}");
        };

        let mut resampler = LinearResampler::new(in_rate, TARGET_SAMPLE_RATE);

        let stream = match sample_format {
            SampleFormat::F32 => device.build_input_stream(
                &config,
                move |data: &[f32], _| {
                    if !active.load(Ordering::Relaxed) {
                        return;
                    }
                    let mono = downmix_f32(data, channels);
                    process_mono(&mono, &mut resampler, &tx, &rms_bits);
                },
                err_fn,
                None,
            ),
            SampleFormat::I16 => device.build_input_stream(
                &config,
                move |data: &[i16], _| {
                    if !active.load(Ordering::Relaxed) {
                        return;
                    }
                    let mono = downmix_i16(data, channels);
                    process_mono(&mono, &mut resampler, &tx, &rms_bits);
                },
                err_fn,
                None,
            ),
            SampleFormat::U16 => device.build_input_stream(
                &config,
                move |data: &[u16], _| {
                    if !active.load(Ordering::Relaxed) {
                        return;
                    }
                    let mono = downmix_u16(data, channels);
                    process_mono(&mono, &mut resampler, &tx, &rms_bits);
                },
                err_fn,
                None,
            ),
            other => {
                return Err(format!("Unsupported microphone sample format: {other:?}"));
            }
        }
        .map_err(|e| format!("build input stream: {e}"))?;

        stream
            .play()
            .map_err(|e| format!("start input stream: {e}"))?;

        Ok(Self { _stream: stream })
    }
}

fn downmix_f32(data: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return data.to_vec();
    }
    let inv = 1.0 / channels as f32;
    data.chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() * inv)
        .collect()
}

fn downmix_i16(data: &[i16], channels: usize) -> Vec<f32> {
    let scale = 1.0 / i16::MAX as f32;
    if channels <= 1 {
        return data.iter().map(|&s| s as f32 * scale).collect();
    }
    let inv = scale / channels as f32;
    data.chunks_exact(channels)
        .map(|frame| frame.iter().map(|&s| s as f32).sum::<f32>() * inv)
        .collect()
}

fn downmix_u16(data: &[u16], channels: usize) -> Vec<f32> {
    let scale = 1.0 / 32768.0;
    if channels <= 1 {
        return data.iter().map(|&s| (s as f32 - 32768.0) * scale).collect();
    }
    let inv = scale / channels as f32;
    data.chunks_exact(channels)
        .map(|frame| frame.iter().map(|&s| s as f32 - 32768.0).sum::<f32>() * inv)
        .collect()
}

fn process_mono(
    mono: &[f32],
    resampler: &mut LinearResampler,
    tx: &Sender<Vec<f32>>,
    rms_bits: &AtomicU32,
) {
    if mono.is_empty() {
        return;
    }
    let sum_sq: f32 = mono.iter().map(|&x| x * x).sum();
    let rms = (sum_sq / mono.len() as f32).sqrt().clamp(0.0, 1.0);
    let prev = f32::from_bits(rms_bits.load(Ordering::Relaxed));
    let smoothed = prev * 0.6 + rms * 0.4;
    rms_bits.store(smoothed.to_bits(), Ordering::Relaxed);

    let out = resampler.push(mono);
    if !out.is_empty() {
        let _ = tx.send(out);
    }
}

/// Stateful linear resampler with simple 1-pole pre-lowpass when downsampling.
struct LinearResampler {
    in_rate: u32,
    out_rate: u32,
    pos: f64,
    prev: f32,
    lp_state: f32,
    lp_alpha: f32,
}

impl LinearResampler {
    fn new(in_rate: u32, out_rate: u32) -> Self {
        let lp_alpha = if in_rate > out_rate {
            // Simple anti-aliasing lowpass before decimation.
            let ratio = out_rate as f32 / in_rate as f32;
            (ratio * 1.4).clamp(0.15, 0.95)
        } else {
            1.0
        };
        Self {
            in_rate: in_rate.max(1),
            out_rate: out_rate.max(1),
            pos: 0.0,
            prev: 0.0,
            lp_state: 0.0,
            lp_alpha,
        }
    }

    fn push(&mut self, input: &[f32]) -> Vec<f32> {
        if input.is_empty() {
            return Vec::new();
        }
        if self.in_rate == self.out_rate {
            return input.to_vec();
        }

        let step = self.in_rate as f64 / self.out_rate as f64;
        let mut filtered = Vec::with_capacity(input.len());
        if self.lp_alpha < 0.99 {
            let a = self.lp_alpha;
            for &s in input {
                self.lp_state += a * (s - self.lp_state);
                filtered.push(self.lp_state);
            }
        } else {
            filtered.extend_from_slice(input);
        }

        let est = ((filtered.len() as f64) / step).ceil() as usize + 2;
        let mut out = Vec::with_capacity(est);

        while self.pos < filtered.len() as f64 {
            let idx = self.pos.floor() as isize;
            let frac = (self.pos - idx as f64) as f32;
            let s0 = if idx <= 0 {
                self.prev
            } else {
                filtered[(idx - 1) as usize]
            };
            let s1 = filtered[idx as usize];
            out.push((s0 + (s1 - s0) * frac).clamp(-1.0, 1.0));
            self.pos += step;
        }

        self.pos -= filtered.len() as f64;
        if let Some(&last) = filtered.last() {
            self.prev = last;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampler_48k_to_16k_produces_expected_length() {
        let mut r = LinearResampler::new(48_000, 16_000);
        let input = vec![0.25f32; 4800];
        let out = r.push(&input);
        assert_eq!(out.len(), 1600);
    }

    #[test]
    fn downmix_averages_channels() {
        let stereo = [1.0f32, -1.0, 0.5, 0.5];
        let mono = downmix_f32(&stereo, 2);
        assert_eq!(mono.len(), 2);
        assert!((mono[0] - 0.0).abs() < 1e-6);
        assert!((mono[1] - 0.5).abs() < 1e-6);
    }
}
