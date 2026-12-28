//! 音程を変えずに再生速度を変える処理(WSOLA)。
//!
//! 音を間引くと声が高くなるため、等速のままの短い区間を、読み出し位置だけを
//! 速く進めながらつないでいく。つなぎ目は波形がいちばん似る位置を探して重ねる。
//! 出力コールバック内で使うので、メモリは確保しない。

/// 1区間の長さ。区間の先頭では、直前の区間の続きと全長で重ねて切り替える。
const HOP_MS: u64 = 20;
/// つなぎ目を探す範囲(前後)。
const SEARCH_MS: u64 = 10;
/// 似ている度合いの計算に使う標本数の目安。全標本は使わず間引いて軽くする。
const CORRELATION_POINTS: i64 = 240;

#[derive(Default)]
pub(crate) struct Stretcher {
    /// 現在の区間の開始フレーム。
    start: Option<i64>,
    /// 直前の区間の続き(重ねて消していく側)の開始フレーム。
    tail: Option<i64>,
    offset: i64,
}

/// 読み出し元の音声と、読み進める向き。
pub(crate) struct Source<'a> {
    pub samples: &'a [f32],
    pub channels: usize,
    /// 早送りは 1、早戻し(逆向き再生)は -1。
    pub direction: i64,
}

impl Source<'_> {
    fn sample(&self, frame: i64, channel: usize) -> f32 {
        usize::try_from(frame)
            .ok()
            .and_then(|frame| self.samples.get(frame * self.channels + channel))
            .copied()
            .unwrap_or(0.0)
    }

    fn mono(&self, frame: i64) -> f32 {
        (0..self.channels)
            .map(|channel| self.sample(frame, channel))
            .sum()
    }
}

impl Stretcher {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    /// 1フレーム書き出す。`nominal` は速度どおりに進んだ場合の読み出し位置。
    pub(crate) fn next_frame(
        &mut self,
        source: &Source<'_>,
        nominal: i64,
        sample_rate: u32,
        out: &mut [f32],
    ) {
        let hop = (u64::from(sample_rate) * HOP_MS / 1_000).max(1) as i64;
        if self.start.is_none() || self.offset >= hop {
            let tail = self.start.map(|start| start + source.direction * hop);
            let search = (u64::from(sample_rate) * SEARCH_MS / 1_000) as i64;
            self.start = Some(tail.map_or(nominal, |tail| {
                best_start(source, tail, nominal, search, hop)
            }));
            self.tail = tail;
            self.offset = 0;
        }

        let advance = source.direction * self.offset;
        let start = self.start.unwrap_or(nominal) + advance;
        let fade_in = 0.5 - 0.5 * (std::f32::consts::PI * self.offset as f32 / hop as f32).cos();
        for (channel, sample) in out.iter_mut().enumerate() {
            let head = source.sample(start, channel);
            *sample = match self.tail {
                Some(tail) => {
                    let previous = source.sample(tail + advance, channel);
                    previous + (head - previous) * fade_in
                }
                None => head,
            };
        }
        self.offset += 1;
    }
}

/// `nominal` の近くで、`tail` から始まる波形にいちばん似た開始位置を返す。
fn best_start(source: &Source<'_>, tail: i64, nominal: i64, search: i64, hop: i64) -> i64 {
    let stride = (hop / CORRELATION_POINTS).max(1);
    let score = |start: i64| {
        let (mut product, mut energy) = (0.0_f32, 0.0_f32);
        for k in (0..hop).step_by(stride as usize) {
            let candidate = source.mono(start + source.direction * k);
            product += candidate * source.mono(tail + source.direction * k);
            energy += candidate * candidate;
        }
        if energy > 0.0 {
            product / energy.sqrt()
        } else {
            0.0
        }
    };

    // 無音などで差が付かないときは、速度どおりの位置を使う。
    let mut best = (nominal, score(nominal));
    for distance in 1..=search {
        for start in [nominal - distance, nominal + distance] {
            let value = score(start);
            if value > best.1 {
                best = (start, value);
            }
        }
    }
    best.0
}
