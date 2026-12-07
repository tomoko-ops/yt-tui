use std::f32::consts::PI;
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use tokio::io::AsyncReadExt;
use tokio::process::Command;

pub const NUM_BARS: usize = 36;
const FFT_SIZE: usize = 1024;
const SAMPLE_RATE: f32 = 44100.0;

#[derive(Debug)]
struct SharedSpectrum {
    bars: [f32; NUM_BARS],
    has_live_signal: bool,
}

impl Default for SharedSpectrum {
    fn default() -> Self {
        Self {
            bars: [0.0; NUM_BARS],
            has_live_signal: false,
        }
    }
}

/// 60 FPS real-time audio spectrum analyzer backed by PipeWire/PulseAudio monitor (`parec`)
/// with a smooth fallback wave when monitor capture is silent or unavailable.
pub struct AudioVisualizer {
    shared: Arc<Mutex<SharedSpectrum>>,
    smoothed: [f32; NUM_BARS],
    peaks: [f32; NUM_BARS],
    phase: f32,
    _task: tokio::task::JoinHandle<()>,
}

impl AudioVisualizer {
    pub fn start() -> Self {
        let shared = Arc::new(Mutex::new(SharedSpectrum::default()));
        let shared_bg = Arc::clone(&shared);

        let task = tokio::spawn(async move {
            run_parec_capture(shared_bg).await;
        });

        Self {
            shared,
            smoothed: [0.0; NUM_BARS],
            peaks: [0.0; NUM_BARS],
            phase: 0.0,
            _task: task,
        }
    }

    pub fn update(
        &mut self,
        is_playing: bool,
        is_paused: bool,
        dt: f32,
    ) -> (&[f32; NUM_BARS], &[f32; NUM_BARS]) {
        let active = is_playing && !is_paused;
        self.phase += dt * if active { 3.4 } else { 0.4 };

        let (live_bars, live_ok) = if let Ok(guard) = self.shared.lock() {
            (guard.bars, guard.has_live_signal)
        } else {
            ([0.0; NUM_BARS], false)
        };

        let live_energy: f32 = live_bars.iter().sum();
        let use_live = live_ok && live_energy > 0.08;

        for i in 0..NUM_BARS {
            let target = if !active {
                0.03
            } else if use_live {
                live_bars[i].clamp(0.03, 1.0)
            } else {
                let x = i as f32 / NUM_BARS as f32;
                let env = (1.0 - (x * 1.12).powf(1.5)).max(0.12);
                let w1 = (self.phase * 1.7 + x * 7.5).sin() * 0.5 + 0.5;
                let w2 = (self.phase * 2.9 - x * 13.0).cos() * 0.5 + 0.5;
                let w3 = (self.phase * 4.3 + x * 4.2).sin() * 0.5 + 0.5;
                let beat = ((self.phase * 2.1).sin().max(0.0)).powf(2.0) * 0.35;
                ((w1 * 0.42 + w2 * 0.33 + w3 * 0.25 + beat) * env).clamp(0.05, 0.96)
            };

            let attack = (dt * 28.0).clamp(0.15, 0.88);
            let release = (dt * 8.5).clamp(0.05, 0.35);
            if target > self.smoothed[i] {
                self.smoothed[i] += (target - self.smoothed[i]) * attack;
            } else {
                self.smoothed[i] += (target - self.smoothed[i]) * release;
            }

            if self.smoothed[i] >= self.peaks[i] {
                self.peaks[i] = self.smoothed[i];
            } else {
                self.peaks[i] = (self.peaks[i] - dt * 0.60).max(self.smoothed[i]);
            }
        }

        (&self.smoothed, &self.peaks)
    }
}

impl Drop for AudioVisualizer {
    fn drop(&mut self) {
        self._task.abort();
    }
}

pub async fn detect_audio_device() -> String {
    if let Ok(def_out) = Command::new("pactl")
        .arg("get-default-sink")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await
    {
        let sink_name = String::from_utf8_lossy(&def_out.stdout).trim().to_string();
        if !sink_name.is_empty() {
            if let Ok(list_out) = Command::new("pactl")
                .args(["list", "sinks"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .output()
                .await
            {
                let text = String::from_utf8_lossy(&list_out.stdout);
                let mut in_target = false;
                for line in text.lines() {
                    let trimmed = line.trim();
                    if let Some(rest) = trimmed
                        .strip_prefix("Name:")
                        .or_else(|| trimmed.strip_prefix("Имя:"))
                    {
                        in_target = rest.trim() == sink_name;
                    } else if in_target {
                        if let Some(desc) = trimmed
                            .strip_prefix("Description:")
                            .or_else(|| trimmed.strip_prefix("Описание:"))
                        {
                            let d = desc.trim();
                            if !d.is_empty() {
                                return d.to_string();
                            }
                        }
                    }
                }
            }
        }
    }

    if let Ok(out) = Command::new("wpctl")
        .args(["inspect", "@DEFAULT_AUDIO_SINK@"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await
    {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if line.contains("node.description") {
                if let Some((_, rhs)) = line.split_once('=') {
                    let clean = rhs.trim().trim_matches('"').trim();
                    if !clean.is_empty() {
                        return clean.to_string();
                    }
                }
            }
        }
    }

    "PipeWire Audio".to_string()
}

async fn run_parec_capture(shared: Arc<Mutex<SharedSpectrum>>) {
    let Ok(mut child) = Command::new("parec")
        .args([
            "--format=s16le",
            "--channels=1",
            "--rate=44100",
            "--latency-msec=15",
            "--device=@DEFAULT_MONITOR@",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
    else {
        return;
    };

    let Some(mut stdout) = child.stdout.take() else {
        return;
    };

    let mut raw = vec![0u8; FFT_SIZE * 2];
    let mut hann = [0.0f32; FFT_SIZE];
    for (i, w) in hann.iter_mut().enumerate() {
        *w = 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_SIZE as f32 - 1.0)).cos());
    }

    let f_min: f32 = 35.0;
    let f_max: f32 = 13_500.0;
    let mut bin_ranges = [(0usize, 0usize); NUM_BARS];
    for i in 0..NUM_BARS {
        let f0 = f_min * (f_max / f_min).powf(i as f32 / NUM_BARS as f32);
        let f1 = f_min * (f_max / f_min).powf((i + 1) as f32 / NUM_BARS as f32);
        let b0 = ((f0 * FFT_SIZE as f32 / SAMPLE_RATE).floor() as usize).clamp(1, FFT_SIZE / 2 - 2);
        let b1 = ((f1 * FFT_SIZE as f32 / SAMPLE_RATE).ceil() as usize)
            .clamp(b0 + 1, FFT_SIZE / 2 - 1);
        bin_ranges[i] = (b0, b1);
    }

    let mut real = [0.0f32; FFT_SIZE];
    let mut imag = [0.0f32; FFT_SIZE];
    let mut agc_peak: f32 = 0.25;

    loop {
        if stdout.read_exact(&mut raw).await.is_err() {
            break;
        }

        for i in 0..FFT_SIZE {
            let sample = i16::from_le_bytes([raw[i * 2], raw[i * 2 + 1]]) as f32 / 32768.0;
            real[i] = sample * hann[i];
            imag[i] = 0.0;
        }

        fft_radix2(&mut real, &mut imag);

        let mut frame_bars = [0.0f32; NUM_BARS];
        let mut frame_max: f32 = 0.0;

        for (i, &(b0, b1)) in bin_ranges.iter().enumerate() {
            let mut sum_sq = 0.0f32;
            let count = (b1 - b0).max(1) as f32;
            for k in b0..b1 {
                let mag =
                    (real[k] * real[k] + imag[k] * imag[k]).sqrt() / (FFT_SIZE as f32 * 0.25);
                sum_sq += mag;
            }
            let avg = sum_sq / count;
            let tilt = 1.0 + (i as f32 / NUM_BARS as f32) * 1.45;
            let val = (avg * tilt).ln_1p() * 2.2;
            frame_bars[i] = val;
            if val > frame_max {
                frame_max = val;
            }
        }

        if frame_max > agc_peak {
            agc_peak = agc_peak * 0.7 + frame_max * 0.3;
        } else {
            agc_peak = (agc_peak * 0.992).max(0.22);
        }

        let norm = agc_peak.max(0.22);
        for b in &mut frame_bars {
            *b = (*b / norm).clamp(0.0, 1.0);
        }

        if let Ok(mut guard) = shared.lock() {
            guard.bars = frame_bars;
            guard.has_live_signal = frame_max > 0.004;
        }
    }
}

fn fft_radix2(real: &mut [f32; FFT_SIZE], imag: &mut [f32; FFT_SIZE]) {
    let n = FFT_SIZE;
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            real.swap(i, j);
            imag.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let angle = -2.0 * PI / len as f32;
        let wlen_r = angle.cos();
        let wlen_i = angle.sin();
        for start in (0..n).step_by(len) {
            let mut wr = 1.0f32;
            let mut wi = 0.0f32;
            for k in 0..half {
                let u_r = real[start + k];
                let u_i = imag[start + k];
                let v_r = real[start + k + half] * wr - imag[start + k + half] * wi;
                let v_i = real[start + k + half] * wi + imag[start + k + half] * wr;

                real[start + k] = u_r + v_r;
                imag[start + k] = u_i + v_i;
                real[start + k + half] = u_r - v_r;
                imag[start + k + half] = u_i - v_i;

                let next_wr = wr * wlen_r - wi * wlen_i;
                wi = wr * wlen_i + wi * wlen_r;
                wr = next_wr;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_detects_pure_sine_peak() {
        let mut real = [0.0f32; FFT_SIZE];
        let mut imag = [0.0f32; FFT_SIZE];
        let target_bin = 16usize;
        for i in 0..FFT_SIZE {
            real[i] = (2.0 * PI * target_bin as f32 * i as f32 / FFT_SIZE as f32).sin();
        }
        fft_radix2(&mut real, &mut imag);
        let peak_bin = (1..FFT_SIZE / 2)
            .max_by(|&a, &b| {
                let ma = real[a] * real[a] + imag[a] * imag[a];
                let mb = real[b] * real[b] + imag[b] * imag[b];
                ma.partial_cmp(&mb).unwrap()
            })
            .unwrap();
        assert_eq!(peak_bin, target_bin);
    }
}
