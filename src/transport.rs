use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use crate::stretch::{Source, Stretcher};

pub const DEFAULT_RATE: f64 = 2.0;
pub const MIN_RATE: f64 = 1.0;
pub const MAX_RATE: f64 = 5.0;
pub const SKIP_MS: u64 = 10_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Stopped,
    Play,
    Forward,
    Rewind,
}

pub struct Transport {
    pos_frames: f64,
    total_frames: u64,
    sample_rate: u32,
    mode: Mode,
    /// 早送り・早戻しの速度(倍)。
    rate: f64,
    stretcher: Stretcher,
    run_origin_frames: f64,
    seek_epoch: u64,
    output_latency_frames: Arc<AtomicU64>,
}

impl Transport {
    pub fn new(total_frames: u64, sample_rate: u32) -> Self {
        Self {
            pos_frames: 0.0,
            total_frames,
            sample_rate,
            mode: Mode::Stopped,
            rate: DEFAULT_RATE,
            stretcher: Stretcher::default(),
            run_origin_frames: 0.0,
            seek_epoch: 0,
            output_latency_frames: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: Mode) {
        if mode == self.mode {
            return;
        }
        let audible = self.audible_position_frames();
        if mode == Mode::Stopped {
            self.pos_frames = audible;
        }
        self.run_origin_frames = audible;
        self.mode = mode;
        self.stretcher.reset();
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    pub fn set_rate(&mut self, rate: f64) {
        let rate = rate.clamp(MIN_RATE, MAX_RATE);
        if rate == self.rate {
            return;
        }
        // 遅延補正の量は速度で変わるので、表示位置が逆戻りしないよう起点を置き直す。
        self.run_origin_frames = self.audible_position_frames();
        self.rate = rate;
    }

    pub fn position_ms(&self) -> u64 {
        if self.sample_rate == 0 {
            0
        } else {
            (self.audible_position_frames() * 1_000.0 / f64::from(self.sample_rate)) as u64
        }
    }

    pub fn seek_ms(&mut self, ms: i64) {
        let requested = ms.max(0) as f64 * f64::from(self.sample_rate) / 1_000.0;
        let at_or_past_boundary = ms < 0 || requested >= self.total_frames as f64;
        let clamped = if at_or_past_boundary {
            requested.min(self.total_frames as f64)
        } else {
            self.raw_position_for_audible_position(requested)
        };
        if at_or_past_boundary {
            self.mode = Mode::Stopped;
            self.stretcher.reset();
        }
        if self.pos_frames != clamped {
            self.pos_frames = clamped;
            self.seek_epoch = self.seek_epoch.wrapping_add(1);
            self.stretcher.reset();
        }
        self.run_origin_frames = requested.clamp(0.0, self.total_frames as f64);
    }

    pub fn seek_epoch(&self) -> u64 {
        self.seek_epoch
    }

    pub(crate) fn output_latency_handle(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.output_latency_frames)
    }

    #[cfg(test)]
    fn set_output_latency_frames(&self, frames: u64) {
        self.output_latency_frames.store(frames, Ordering::Relaxed);
    }

    pub fn skip_ms(&mut self, delta_ms: i64) {
        let target = self.position_ms().saturating_add_signed(delta_ms);
        self.seek_ms(target as i64);
    }

    pub fn render(&mut self, samples: &[f32], channels: u16, out: &mut [f32]) {
        out.fill(0.0);
        let channels = usize::from(channels);
        if channels == 0 || out.len() < channels || matches!(self.mode, Mode::Stopped) {
            return;
        }

        for output_frame in out.chunks_exact_mut(channels) {
            if self.at_boundary() {
                self.stop_at_boundary();
                break;
            }
            let source_frame = if matches!(self.mode, Mode::Rewind)
                && self.pos_frames >= self.total_frames as f64
            {
                self.total_frames.saturating_sub(1) as usize
            } else {
                self.pos_frames.floor() as usize
            };
            let source_start = source_frame * channels;
            let Some(source) = samples.get(source_start..source_start + channels) else {
                self.stop_at_boundary();
                break;
            };
            if self.mode == Mode::Play {
                output_frame.copy_from_slice(source);
            } else {
                self.stretcher.next_frame(
                    &Source {
                        samples,
                        channels,
                        direction: if self.mode == Mode::Rewind { -1 } else { 1 },
                    },
                    source_frame as i64,
                    self.sample_rate,
                    output_frame,
                );
            }
            self.advance();
            if self.at_boundary() {
                self.stop_at_boundary();
            }
        }
    }

    fn at_boundary(&self) -> bool {
        match self.mode {
            Mode::Stopped => true,
            Mode::Rewind => self.pos_frames <= 0.0,
            Mode::Play | Mode::Forward => self.pos_frames >= self.total_frames as f64,
        }
    }

    fn advance(&mut self) {
        match self.mode {
            Mode::Play => self.pos_frames += 1.0,
            Mode::Forward => self.pos_frames += self.rate,
            Mode::Rewind => self.pos_frames -= self.rate,
            Mode::Stopped => {}
        }
    }

    fn clamp_position(&mut self) {
        self.pos_frames = self.pos_frames.clamp(0.0, self.total_frames as f64);
    }

    fn stop_at_boundary(&mut self) {
        self.clamp_position();
        self.run_origin_frames = self.pos_frames;
        self.mode = Mode::Stopped;
        self.stretcher.reset();
    }

    fn audible_position_frames(&self) -> f64 {
        let latency = self.output_latency_frames.load(Ordering::Relaxed) as f64;
        let compensated = match self.mode {
            Mode::Play => self.pos_frames - latency,
            Mode::Forward => self.pos_frames - latency * self.rate,
            Mode::Rewind => self.pos_frames + latency * self.rate,
            Mode::Stopped => self.pos_frames,
        };
        match self.mode {
            Mode::Play | Mode::Forward => compensated.max(self.run_origin_frames),
            Mode::Rewind => compensated.min(self.run_origin_frames),
            Mode::Stopped => compensated,
        }
        .clamp(0.0, self.total_frames as f64)
    }

    fn raw_position_for_audible_position(&self, audible_position: f64) -> f64 {
        self.raw_position_for_audible_position_in_mode(audible_position, self.mode)
    }

    fn raw_position_for_audible_position_in_mode(&self, audible_position: f64, mode: Mode) -> f64 {
        let latency = self.output_latency_frames.load(Ordering::Relaxed) as f64;
        let rendered = match mode {
            Mode::Play => audible_position + latency,
            Mode::Forward => audible_position + latency * self.rate,
            Mode::Rewind => audible_position - latency * self.rate,
            Mode::Stopped => audible_position,
        };
        rendered.clamp(0.0, self.total_frames as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::{Timeline, TimelineLine, current_line};

    fn stereo_frames(frame_count: usize) -> Vec<f32> {
        (0..frame_count)
            .flat_map(|frame| [frame as f32, -(frame as f32)])
            .collect()
    }

    #[test]
    fn play_outputs_source_frames_and_advances_position() {
        let samples = stereo_frames(1_000);
        let mut transport = Transport::new(1_000, 1_000);
        transport.set_mode(Mode::Play);
        let mut output = vec![0.0; 200];
        transport.render(&samples, 2, &mut output);
        assert_eq!(transport.position_ms(), 100);
        assert_eq!(output, samples[..200]);
    }

    #[test]
    fn fast_forward_and_rewind_default_to_twice_the_rate_and_reverse_samples() {
        let samples = stereo_frames(1_000);
        let mut transport = Transport::new(1_000, 1_000);
        transport.set_mode(Mode::Forward);
        let mut output = vec![0.0; 20];
        transport.render(&samples, 2, &mut output);
        assert_eq!(transport.position_ms(), 20);

        transport.seek_ms(500);
        transport.set_mode(Mode::Rewind);
        transport.render(&samples, 2, &mut output);
        assert_eq!(output[..4], [500.0, -500.0, 499.0, -499.0]);
        assert_eq!(transport.position_ms(), 480);
    }

    #[test]
    fn stops_and_clamps_at_transport_boundaries() {
        let samples = stereo_frames(20_000);
        let mut transport = Transport::new(20_000, 1_000);
        let mut output = vec![1.0; 20];

        transport.set_mode(Mode::Rewind);
        transport.render(&samples, 2, &mut output);
        assert_eq!(transport.mode(), Mode::Stopped);
        assert_eq!(transport.position_ms(), 0);
        assert!(output.iter().all(|sample| *sample == 0.0));

        transport.seek_ms(20_000);
        transport.set_mode(Mode::Play);
        transport.render(&samples, 2, &mut output);
        assert_eq!(transport.mode(), Mode::Stopped);
        assert_eq!(transport.position_ms(), 20_000);
        assert!(output.iter().all(|sample| *sample == 0.0));

        transport.seek_ms(-5);
        assert_eq!(transport.position_ms(), 0);
        assert_eq!(transport.mode(), Mode::Stopped);
        transport.seek_ms(20_001);
        assert_eq!(transport.position_ms(), 20_000);

        transport.skip_ms(-10_000);
        assert_eq!(transport.position_ms(), 10_000);
        transport.skip_ms(10_000);
        assert_eq!(transport.position_ms(), 20_000);

        transport.set_mode(Mode::Rewind);
        transport.render(&samples, 2, &mut output);
        assert_eq!(output[..4], [19_999.0, -19_999.0, 19_998.0, -19_998.0]);
        assert_eq!(transport.mode(), Mode::Rewind);
        assert_eq!(transport.position_ms(), 19_980);

        transport.set_mode(Mode::Stopped);
        transport.render(&samples, 2, &mut output);
        assert!(output.iter().all(|sample| *sample == 0.0));
        assert_eq!(transport.position_ms(), 19_980);
    }

    fn two_line_timeline() -> Timeline {
        Timeline {
            script_sha256: String::new(),
            duration_ms: 2_000,
            sample_rate: 1_000,
            lines: vec![
                TimelineLine {
                    id: "L001".to_owned(),
                    start_ms: 0,
                    end_ms: 1_000,
                    text: "first".to_owned(),
                    missing: false,
                },
                TimelineLine {
                    id: "L002".to_owned(),
                    start_ms: 1_000,
                    end_ms: 2_000,
                    text: "second".to_owned(),
                    missing: false,
                },
            ],
        }
    }

    #[test]
    fn stopping_at_an_output_latency_boundary_keeps_the_audible_line() {
        let timeline = two_line_timeline();
        let mut transport = Transport::new(2_000, 1_000);

        transport.seek_ms(1_050);
        transport.set_output_latency_frames(100);
        transport.set_mode(Mode::Play);
        assert_eq!(transport.position_ms(), 1_050);
        assert_eq!(current_line(&timeline, transport.position_ms()), Some(1));

        transport.set_mode(Mode::Stopped);
        assert_eq!(transport.position_ms(), 1_050);
        assert_eq!(current_line(&timeline, transport.position_ms()), Some(1));
    }

    #[test]
    fn stopping_immediately_after_play_keeps_the_start_position_without_accumulating_drift() {
        let mut transport = Transport::new(5_000, 1_000);
        transport.seek_ms(1_000);
        transport.set_output_latency_frames(100);

        for _ in 0..3 {
            transport.set_mode(Mode::Play);
            assert_eq!(transport.position_ms(), 1_000);
            transport.set_mode(Mode::Stopped);
            assert_eq!(transport.position_ms(), 1_000);
        }
    }

    #[test]
    fn changing_playback_direction_keeps_the_current_audible_position() {
        let samples = stereo_frames(5_000);
        let mut transport = Transport::new(5_000, 1_000);
        transport.seek_ms(1_000);
        transport.set_output_latency_frames(100);
        transport.set_mode(Mode::Play);
        let mut output = vec![0.0; 400];
        transport.render(&samples, 2, &mut output);
        let audible = transport.position_ms();
        assert_eq!(audible, 1_100);

        transport.set_mode(Mode::Forward);
        assert_eq!(transport.position_ms(), audible);
        transport.set_mode(Mode::Rewind);
        assert_eq!(transport.position_ms(), audible);
    }

    #[test]
    fn fast_forward_compensates_latency_at_the_fast_rate() {
        let samples = stereo_frames(5_000);
        let mut transport = Transport::new(5_000, 1_000);
        transport.seek_ms(1_000);
        transport.set_output_latency_frames(100);
        transport.set_mode(Mode::Forward);
        let mut output = vec![0.0; 200];

        transport.render(&samples, 2, &mut output);
        assert_eq!(transport.position_ms(), 1_000);
        transport.render(&samples, 2, &mut output);
        assert_eq!(transport.position_ms(), 1_200);
    }

    #[test]
    fn stopping_does_not_advance_the_seek_epoch() {
        let mut transport = Transport::new(5_000, 1_000);
        transport.seek_ms(1_000);
        let seek_epoch = transport.seek_epoch();
        transport.set_output_latency_frames(100);
        transport.set_mode(Mode::Play);
        transport.set_mode(Mode::Stopped);

        assert_eq!(transport.seek_epoch(), seek_epoch);
    }

    #[test]
    fn stopping_rewind_uses_the_opposite_latency_direction_and_clamps() {
        let timeline = two_line_timeline();
        let mut transport = Transport::new(2_000, 1_000);

        transport.seek_ms(650);
        transport.set_output_latency_frames(100);
        transport.set_mode(Mode::Rewind);
        let mut output = vec![0.0; 250];
        transport.render(&stereo_frames(2_000), 2, &mut output);
        transport.set_mode(Mode::Stopped);
        assert_eq!(transport.position_ms(), 600);
        assert_eq!(current_line(&timeline, transport.position_ms()), Some(0));

        transport.seek_ms(50);
        transport.set_mode(Mode::Play);
        transport.set_mode(Mode::Stopped);
        assert_eq!(transport.position_ms(), 50);

        transport.seek_ms(1_950);
        transport.set_mode(Mode::Rewind);
        transport.set_mode(Mode::Stopped);
        assert_eq!(transport.position_ms(), 1_950);
    }

    #[test]
    fn seek_and_skip_use_the_audible_position() {
        let mut transport = Transport::new(30_000, 1_000);

        transport.seek_ms(15_000);
        transport.set_output_latency_frames(1_000);
        transport.set_mode(Mode::Play);
        assert_eq!(transport.position_ms(), 15_000);

        transport.skip_ms(-(SKIP_MS as i64));
        assert_eq!(transport.position_ms(), 5_000);

        transport.seek_ms(10_000);
        assert_eq!(transport.position_ms(), 10_000);

        transport.seek_ms(-1);
        assert_eq!(transport.position_ms(), 0);

        transport.set_mode(Mode::Play);
        transport.seek_ms(30_001);
        assert_eq!(transport.position_ms(), 30_000);
    }

    const TONE_RATE: u32 = 8_000;
    const TONE_HZ: f64 = 200.0;

    fn tone(frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|n| {
                (std::f64::consts::TAU * TONE_HZ * n as f64 / f64::from(TONE_RATE)).sin() as f32
            })
            .collect()
    }

    /// 1 秒分を、出力コールバックのように細切れで取り出す。
    fn render_one_second(mode: Mode, rate: f64) -> Vec<f32> {
        let samples = tone(80_000);
        let mut transport = Transport::new(80_000, TONE_RATE);
        transport.seek_ms(5_000);
        transport.set_rate(rate);
        transport.set_mode(mode);
        let mut output = vec![0.0; TONE_RATE as usize];
        for chunk in output.chunks_mut(137) {
            transport.render(&samples, 1, chunk);
        }
        output
    }

    fn rising_zero_crossings(samples: &[f32]) -> usize {
        samples
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count()
    }

    #[test]
    fn fast_modes_keep_the_original_pitch_without_dropouts() {
        for mode in [Mode::Forward, Mode::Rewind] {
            for rate in [1.5, 2.0, 3.3, 5.0] {
                let output = render_one_second(mode, rate);
                let crossings = rising_zero_crossings(&output);
                assert!(
                    (190..=210).contains(&crossings),
                    "{mode:?} x{rate}: {crossings}Hz"
                );
                // 40 サンプル = 1 周期。どの周期も振幅が落ちないこと。
                for (index, period) in output.chunks(40).enumerate() {
                    let peak = period.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
                    assert!(peak > 0.8, "{mode:?} x{rate} period {index}: {peak}");
                }
            }
        }
    }

    #[test]
    fn rate_controls_how_far_the_position_moves() {
        let samples = tone(80_000);
        for (rate, forward_ms, rewind_ms) in [(1.0, 6_000, 4_000), (5.0, 10_000, 0)] {
            for (mode, expected) in [(Mode::Forward, forward_ms), (Mode::Rewind, rewind_ms)] {
                let mut transport = Transport::new(80_000, TONE_RATE);
                transport.seek_ms(5_000);
                transport.set_rate(rate);
                transport.set_mode(mode);
                let mut output = vec![0.0; TONE_RATE as usize];
                transport.render(&samples, 1, &mut output);
                assert_eq!(transport.position_ms(), expected, "{mode:?} x{rate}");
            }
        }
    }

    #[test]
    fn rate_is_limited_to_the_slider_range() {
        let mut transport = Transport::new(1_000, 1_000);
        assert_eq!(transport.rate(), DEFAULT_RATE);
        transport.set_rate(0.2);
        assert_eq!(transport.rate(), MIN_RATE);
        transport.set_rate(9.0);
        assert_eq!(transport.rate(), MAX_RATE);
    }

    #[test]
    fn changing_rate_while_running_does_not_move_the_position_backwards() {
        let samples = stereo_frames(5_000);
        let mut transport = Transport::new(5_000, 1_000);
        transport.seek_ms(1_000);
        transport.set_output_latency_frames(100);
        transport.set_mode(Mode::Forward);
        let mut output = vec![0.0; 600];
        transport.render(&samples, 2, &mut output);
        let before = transport.position_ms();

        transport.set_rate(5.0);

        assert_eq!(transport.position_ms(), before);
    }
}
