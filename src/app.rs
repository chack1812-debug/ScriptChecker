use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use eframe::egui;

use crate::{
    audio::{AudioData, load_wav},
    meter::{MeterFrame, analyze_meter},
    output::{Output, start_output},
    script::{ScriptItem, parse_script},
    timeline::{Timeline, Warnings, check_consistency, parse_timeline},
    transport::{DEFAULT_RATE, Mode, Transport},
    ui::{
        controls::{ControlState, apply_command, draw_controls},
        meter_view::{METER_PANEL_WIDTH, METER_WINDOW_S, MeterViewState, draw_meter},
        script_view::{ScriptViewState, draw_script},
    },
};

pub struct Project {
    pub script_path: PathBuf,
    pub items: Vec<ScriptItem>,
    pub timeline: Timeline,
    pub audio: AudioData,
    pub warnings: Warnings,
}

pub fn load_project(script_path: &Path) -> Result<Project, String> {
    let script_bytes = std::fs::read(script_path)
        .map_err(|error| format!("台本を読み取れません {}: {error}", script_path.display()))?;
    let script_text = std::str::from_utf8(&script_bytes).map_err(|error| {
        format!(
            "台本は UTF-8 ではありません {}: {error}",
            script_path.display()
        )
    })?;
    let parent = script_path
        .parent()
        .ok_or_else(|| format!("台本の親フォルダを取得できません {}", script_path.display()))?;
    let timeline_path = parent.join("timeline").join("timeline.json");
    let timeline_json = std::fs::read_to_string(&timeline_path).map_err(|error| {
        format!(
            "timeline.json を読み取れません {}: {error}",
            timeline_path.display()
        )
    })?;
    let timeline = parse_timeline(&timeline_json)?;
    let audio_path = parent.join("full_dialogue.wav");
    let audio = load_wav(&audio_path)?;
    let items = parse_script(script_text);
    let mut warnings = check_consistency(&items, &timeline, &script_bytes);
    if audio.duration_ms().abs_diff(timeline.duration_ms) > 1_000 {
        warnings.0.push(format!(
            "音声長 {}ms と timeline.json の {}ms が1秒以上異なります",
            audio.duration_ms(),
            timeline.duration_ms
        ));
    }
    Ok(Project {
        script_path: script_path.to_owned(),
        items,
        timeline,
        audio,
        warnings,
    })
}

pub struct App {
    pub project: Option<Project>,
    transport: Arc<Mutex<Transport>>,
    output: Option<Output>,
    follow: bool,
    show_ruby: bool,
    startup_error: Option<String>,
    error: Option<String>,
    output_error: Option<String>,
    meter_state: MeterViewState,
    script_view_state: ScriptViewState,
    last_seek_epoch: u64,
    script_path_was_provided: bool,
    initial_frame_rendered: bool,
    startup_file_dialog_shown: bool,
    last_script_directory: Option<PathBuf>,
}

impl App {
    pub fn new(script_path: Option<PathBuf>) -> Self {
        Self::with_startup_error(script_path, None)
    }

    pub fn with_startup_error(script_path: Option<PathBuf>, startup_error: Option<String>) -> Self {
        let script_path_was_provided = script_path.is_some();
        let mut app = Self {
            project: None,
            transport: Arc::new(Mutex::new(Transport::new(0, 1))),
            output: None,
            follow: true,
            show_ruby: true,
            startup_error,
            error: None,
            output_error: None,
            meter_state: MeterViewState::default(),
            script_view_state: ScriptViewState::default(),
            last_seek_epoch: 0,
            script_path_was_provided,
            initial_frame_rendered: false,
            startup_file_dialog_shown: false,
            last_script_directory: None,
        };
        if let Some(script_path) = script_path {
            app.open_project(script_path);
        }
        app
    }

    fn open_project(&mut self, script_path: PathBuf) {
        self.last_script_directory = script_path.parent().map(Path::to_path_buf);
        match load_project(&script_path) {
            Ok(project) => {
                let transport = {
                    let previous = self
                        .transport
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    Arc::new(Mutex::new(replacement_transport(
                        &previous,
                        project.audio.frame_count(),
                        project.audio.sample_rate,
                    )))
                };
                let (output, output_error) = match start_output(
                    AudioData {
                        sample_rate: project.audio.sample_rate,
                        channels: project.audio.channels,
                        samples: Arc::clone(&project.audio.samples),
                    },
                    Arc::clone(&transport),
                ) {
                    Ok(output) => (Some(output), None),
                    Err(error) => (None, Some(error)),
                };
                self.project = Some(project);
                self.transport = transport;
                self.output = output;
                self.output_error = output_error;
                self.error = None;
                self.meter_state.reset_for_audio();
                self.script_view_state.clear_selection();
                self.script_view_state.clear_layout_cache();
                self.last_seek_epoch = 0;
            }
            Err(error) => self.error = Some(error),
        }
    }
}

/// 別の台本を開くときの再生位置。速度の設定は引き継ぐ。
fn replacement_transport(previous: &Transport, total_frames: u64, sample_rate: u32) -> Transport {
    let mut transport = Transport::new(total_frames, sample_rate);
    transport.set_rate(previous.rate());
    transport
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct TransportSnapshot {
    position_ms: u64,
    mode: Mode,
    rate: f64,
    seek_epoch: u64,
}

impl TransportSnapshot {
    fn from_transport(transport: &Transport) -> Self {
        Self {
            position_ms: transport.position_ms(),
            mode: transport.mode(),
            rate: transport.rate(),
            seek_epoch: transport.seek_epoch(),
        }
    }

    fn control_state(self) -> ControlState {
        ControlState {
            position_ms: self.position_ms,
            mode: self.mode,
            rate: self.rate,
        }
    }

    fn meter_position_ms(self) -> u64 {
        self.position_ms
    }

    fn script_position_ms(self) -> u64 {
        self.position_ms
    }

    fn is_stopped(self) -> bool {
        self.mode == Mode::Stopped
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(message) = self.output.as_ref().and_then(Output::error_message) {
            if let Ok(mut transport) = self.transport.lock() {
                transport.set_mode(Mode::Stopped);
            }
            self.output_error = Some(format!("出力デバイスエラー: {message}"));
        }
        let transport_snapshot = self
            .transport
            .lock()
            .map(|transport| TransportSnapshot::from_transport(&transport))
            .unwrap_or(TransportSnapshot {
                position_ms: 0,
                mode: Mode::Stopped,
                rate: DEFAULT_RATE,
                seek_epoch: 0,
            });
        let output_view = project_view_state(self.output_error.as_deref());
        egui::TopBottomPanel::top("status").show(ctx, |ui| {
            if let Some(error) = &self.startup_error {
                ui.colored_label(egui::Color32::RED, error);
            }
            if let Some(error) = &self.error {
                ui.colored_label(egui::Color32::RED, error);
            }
            if let Some(error) = &output_view.output_error {
                ui.colored_label(egui::Color32::RED, format!("出力エラー: {error}"));
            }
            if let Some(project) = &self.project {
                let missing_count = project
                    .warnings
                    .0
                    .iter()
                    .filter(|warning| is_line_availability_warning(warning))
                    .count();
                if missing_count > 0 {
                    ui.colored_label(
                        warning_color(ui),
                        format!("timeline.json と対応しない台本行: {missing_count}件"),
                    );
                }
                for warning in project
                    .warnings
                    .0
                    .iter()
                    .filter(|warning| !is_line_availability_warning(warning))
                {
                    ui.colored_label(warning_color(ui), warning);
                }
            }
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.follow, "追従");
                ui.checkbox(&mut self.show_ruby, "ルビ表示");
                if ui.button("台本を開く").clicked()
                    && let Some(path) = select_script_file(self.last_script_directory.as_deref())
                {
                    self.open_project(path);
                }
            });
        });

        egui::TopBottomPanel::bottom("controls").show(ctx, |ui| {
            if let Some(project) = &self.project
                && let Some(command) = draw_controls(
                    ui,
                    transport_snapshot.control_state(),
                    project.audio.duration_ms(),
                    self.output.is_some() && output_view.playback_enabled,
                )
                && let Ok(mut transport) = self.transport.lock()
            {
                apply_command(&mut transport, command);
                // 停止中は自動再描画されないため、操作結果を次フレームで反映させる。
                ctx.request_repaint();
            }
        });
        egui::SidePanel::right("meter")
            .exact_width(METER_PANEL_WIDTH)
            .show(ctx, |ui| {
                if let Some(project) = &self.project {
                    let reset_peak = ui.small_button("Reset peak").clicked();
                    if reset_peak {
                        self.meter_state.reset_peak_hold();
                    }
                    let meter = analyze_meter(
                        &project.audio.samples,
                        project.audio.channels,
                        project.audio.sample_rate,
                        transport_snapshot.meter_position_ms() as f32 / 1_000.0,
                        METER_WINDOW_S,
                    );
                    let now_s = ctx.input(|input| input.time);
                    update_meter_state_for_transport(
                        &mut self.meter_state,
                        &meter,
                        now_s,
                        transport_snapshot.is_stopped() || reset_peak,
                        transport_snapshot.seek_epoch,
                        &mut self.last_seek_epoch,
                    );
                    draw_meter(ui, &mut self.meter_state, &meter, now_s);
                }
            });
        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(project) = &self.project {
                ui.heading(project.script_path.display().to_string());
                if let Some(seek_to) = draw_script(
                    ui,
                    &project.items,
                    &project.timeline,
                    transport_snapshot.script_position_ms(),
                    self.follow,
                    self.show_ruby,
                    &mut self.script_view_state,
                ) && let Ok(mut transport) = self.transport.lock()
                {
                    transport.seek_ms(seek_to as i64);
                    // 停止中も、選択した行の位置を次フレームで反映させる。
                    ctx.request_repaint();
                }
            } else {
                ui.label("「台本を開く」から 第N回.txt を選んでください");
            }
        });

        if should_open_startup_file_dialog(
            self.script_path_was_provided,
            self.initial_frame_rendered,
            self.startup_file_dialog_shown,
        ) {
            self.startup_file_dialog_shown = true;
            if let Some(path) = select_script_file(self.last_script_directory.as_deref()) {
                self.open_project(path);
            }
        }
        if !self.initial_frame_rendered {
            self.initial_frame_rendered = true;
            ctx.request_repaint();
        }

        if !transport_snapshot.is_stopped() {
            ctx.request_repaint();
        }
    }
}

fn update_meter_state_for_transport(
    meter_state: &mut MeterViewState,
    meter: &MeterFrame,
    now_s: f64,
    force_current_position: bool,
    seek_epoch: u64,
    last_seek_epoch: &mut u64,
) {
    let refresh_current_position = force_current_position || seek_epoch != *last_seek_epoch;
    *last_seek_epoch = seek_epoch;
    if refresh_current_position {
        meter_state.refresh_numeric_display(meter, now_s);
    } else {
        meter_state.update_numeric_display(meter, now_s);
    }
}

fn select_script_file(initial_directory: Option<&Path>) -> Option<PathBuf> {
    let dialog = rfd::FileDialog::new().add_filter("台本", &["txt"]);
    match initial_directory {
        Some(directory) => dialog.set_directory(directory).pick_file(),
        None => dialog.pick_file(),
    }
}

fn should_open_startup_file_dialog(
    script_path_was_provided: bool,
    initial_frame_rendered: bool,
    dialog_was_shown: bool,
) -> bool {
    !script_path_was_provided && initial_frame_rendered && !dialog_was_shown
}

/// 警告の文字色。明るい背景では黄色が読めないため、濃いオレンジ系にする。
fn warning_color(ui: &egui::Ui) -> egui::Color32 {
    if ui.visuals().dark_mode {
        egui::Color32::YELLOW
    } else {
        egui::Color32::from_rgb(190, 80, 0)
    }
}

fn is_line_availability_warning(warning: &str) -> bool {
    warning.contains("timeline.json にありません") || warning.contains("missing:true")
}

#[derive(Debug, PartialEq, Eq)]
struct ProjectViewState {
    show_project: bool,
    playback_enabled: bool,
    output_error: Option<String>,
}

fn project_view_state(output_error: Option<&str>) -> ProjectViewState {
    match output_error {
        None => ProjectViewState {
            show_project: true,
            playback_enabled: true,
            output_error: None,
        },
        Some(error) => ProjectViewState {
            show_project: true,
            playback_enabled: false,
            output_error: Some(error.to_owned()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meter::{ChannelMeter, MeterFrame};
    use hound::{SampleFormat, WavSpec, WavWriter};

    fn meter(rms_dbfs: f32, peak_dbfs: f32) -> MeterFrame {
        MeterFrame {
            channels: vec![ChannelMeter {
                rms_dbfs,
                peak_dbfs,
            }],
        }
    }

    #[test]
    fn stopping_keeps_the_meter_peak_hold() {
        let loud = meter(-12.0, -3.0);
        let stopped_position = meter(-42.0, -30.0);
        let mut state = MeterViewState::default();
        let mut last_seek_epoch = 0;

        state.update_numeric_display(&loud, 0.0);
        update_meter_state_for_transport(
            &mut state,
            &stopped_position,
            0.01,
            true,
            0,
            &mut last_seek_epoch,
        );

        assert_eq!(state.hold(), &[-3.0]);
    }

    #[test]
    fn stopping_refreshes_meter_numbers_at_the_current_position() {
        let before_stop = meter(-42.0, -30.0);
        let stopped_position = meter(-12.0, -3.0);
        let mut state = MeterViewState::default();
        let mut last_seek_epoch = 0;

        state.update_numeric_display(&before_stop, 0.0);
        update_meter_state_for_transport(
            &mut state,
            &stopped_position,
            0.01,
            true,
            0,
            &mut last_seek_epoch,
        );

        assert_eq!(state.displayed_levels(), &stopped_position.channels);
    }

    #[test]
    fn seeking_keeps_the_meter_peak_hold() {
        let loud = meter(-12.0, -3.0);
        let seeked_position = meter(-36.0, -24.0);
        let mut state = MeterViewState::default();
        let mut last_seek_epoch = 0;

        state.update_numeric_display(&loud, 0.0);
        update_meter_state_for_transport(
            &mut state,
            &seeked_position,
            0.01,
            false,
            1,
            &mut last_seek_epoch,
        );

        assert_eq!(state.hold(), &[-3.0]);
        assert_eq!(state.displayed_levels(), &seeked_position.channels);
        assert_eq!(last_seek_epoch, 1);
    }

    #[test]
    fn all_panels_read_the_same_position_from_the_transport_snapshot() {
        let snapshot = TransportSnapshot {
            position_ms: 12_345,
            mode: Mode::Forward,
            rate: 3.0,
            seek_epoch: 7,
        };

        assert_eq!(snapshot.control_state().position_ms, 12_345);
        assert_eq!(snapshot.control_state().rate, 3.0);
        assert_eq!(snapshot.meter_position_ms(), 12_345);
        assert_eq!(snapshot.script_position_ms(), 12_345);
        assert!(!snapshot.is_stopped());
        assert_eq!(snapshot.seek_epoch, 7);
    }

    fn temp_project(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "scriptchecker-project-{name}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(path.join("timeline")).expect("create project directory");
        path
    }

    #[test]
    fn reports_full_paths_for_missing_project_files() {
        let project_dir = temp_project("missing-timeline");
        let script_path = project_dir.join("第1回.txt");
        std::fs::write(&script_path, "[S01-L001] 蒼真:こんにちは\n").expect("write script");
        let error = match load_project(&script_path) {
            Err(error) => error,
            Ok(_) => panic!("missing timeline must fail"),
        };
        assert!(
            error.contains(
                &project_dir
                    .join("timeline")
                    .join("timeline.json")
                    .display()
                    .to_string()
            )
        );
        std::fs::remove_dir_all(project_dir).expect("remove project directory");

        let project_dir = temp_project("missing-audio");
        let script_path = project_dir.join("第1回.txt");
        let script = "[S01-L001] 蒼真:こんにちは\n";
        std::fs::write(&script_path, script).expect("write script");
        std::fs::write(
            project_dir.join("timeline").join("timeline.json"),
            format!(
                r#"{{"script_sha256":"{}","duration_ms":0,"sample_rate":48000,"lines":[]}}"#,
                crate::timeline::sha256_hex(script.as_bytes())
            ),
        )
        .expect("write timeline");
        let error = match load_project(&script_path) {
            Err(error) => error,
            Ok(_) => panic!("missing audio must fail"),
        };
        assert!(error.contains(&project_dir.join("full_dialogue.wav").display().to_string()));
        std::fs::remove_dir_all(project_dir).expect("remove project directory");
    }

    #[test]
    fn keeps_project_visible_when_output_start_fails() {
        let state = project_view_state(Some("48000Hz 非対応"));
        assert!(state.show_project);
        assert!(!state.playback_enabled);
        assert_eq!(state.output_error.as_deref(), Some("48000Hz 非対応"));
    }

    #[test]
    fn keeps_the_chosen_rate_when_another_script_is_opened() {
        let mut previous = Transport::new(1_000, 1_000);
        previous.set_rate(3.5);

        let next = replacement_transport(&previous, 2_000, 48_000);

        assert_eq!(next.rate(), 3.5);
        assert_eq!(next.mode(), Mode::Stopped);
        assert_eq!(next.position_ms(), 0);
    }

    #[test]
    fn keeps_startup_font_error_for_status_display() {
        let app = App::with_startup_error(None, Some("日本語フォントが見つかりません".to_owned()));

        assert_eq!(
            app.startup_error.as_deref(),
            Some("日本語フォントが見つかりません")
        );
    }

    #[test]
    fn opens_startup_dialog_after_the_initial_frame_without_an_argument() {
        assert!(!should_open_startup_file_dialog(false, false, false));
        assert!(should_open_startup_file_dialog(false, true, false));
    }

    #[test]
    fn does_not_open_startup_dialog_when_an_argument_was_provided() {
        assert!(!should_open_startup_file_dialog(true, true, false));
    }

    #[test]
    fn does_not_reopen_startup_dialog_after_cancellation() {
        assert!(!should_open_startup_file_dialog(false, true, true));
    }

    #[test]
    fn loads_minimal_project_from_script_siblings() {
        let project_dir = temp_project("minimal");
        let script_path = project_dir.join("第1回.txt");
        let script = "#paragraph[S01] 見出し\n[S01-L001] 蒼真:こんにちは\n";
        std::fs::write(&script_path, script).expect("write script");
        std::fs::write(
            project_dir.join("timeline").join("timeline.json"),
            format!(
                r#"{{"script_sha256":"{}","duration_ms":0,"sample_rate":48000,"lines":[{{"id":"S01-L001","start_ms":0,"end_ms":0,"text":"こんにちは","missing":false}}]}}"#,
                crate::timeline::sha256_hex(script.as_bytes())
            ),
        )
        .expect("write timeline");
        let spec = WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer =
            WavWriter::create(project_dir.join("full_dialogue.wav"), spec).expect("create wav");
        writer.write_sample(0_i16).expect("write wav");
        writer.finalize().expect("finalize wav");

        let loaded = load_project(&script_path).expect("load minimal project");
        assert_eq!(loaded.items.len(), 2);
        assert_eq!(loaded.timeline.lines.len(), 1);
        assert_eq!(loaded.audio.channels, 1);
        std::fs::remove_dir_all(project_dir).expect("remove project directory");
    }

    #[test]
    fn load_project_accepts_japanese_and_space_in_path() {
        let base = temp_project("jp-space");
        let project_dir = base.join("動画 テスト").join("第1回");
        std::fs::create_dir_all(project_dir.join("timeline")).expect("create nested directory");
        let script_path = project_dir.join("第1回.txt");
        let script = "#paragraph[S01] 見出し\n[S01-L001] 蒼真:こんにちは\n";
        std::fs::write(&script_path, script).expect("write script");
        std::fs::write(
            project_dir.join("timeline").join("timeline.json"),
            format!(
                r#"{{"script_sha256":"{}","duration_ms":0,"sample_rate":48000,"lines":[{{"id":"S01-L001","start_ms":0,"end_ms":0,"text":"こんにちは","missing":false}}]}}"#,
                crate::timeline::sha256_hex(script.as_bytes())
            ),
        )
        .expect("write timeline");
        let spec = WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer =
            WavWriter::create(project_dir.join("full_dialogue.wav"), spec).expect("create wav");
        writer.write_sample(0_i16).expect("write wav");
        writer.finalize().expect("finalize wav");

        let loaded = load_project(&script_path);
        std::fs::remove_dir_all(&base).expect("remove project directory");
        assert!(loaded.is_ok(), "{:?}", loaded.err());
    }

    #[test]
    fn load_project_reports_missing_wav_path() {
        let project_dir = temp_project("missing-wav-name");
        let script_path = project_dir.join("第1回.txt");
        let script = "[S01-L001] 蒼真:こんにちは\n";
        std::fs::write(&script_path, script).expect("write script");
        std::fs::write(
            project_dir.join("timeline").join("timeline.json"),
            format!(
                r#"{{"script_sha256":"{}","duration_ms":0,"sample_rate":48000,"lines":[]}}"#,
                crate::timeline::sha256_hex(script.as_bytes())
            ),
        )
        .expect("write timeline");
        let result = load_project(&script_path);
        std::fs::remove_dir_all(&project_dir).expect("remove project directory");
        match result {
            Err(error) => {
                // wav の置き場所(フォルダ込みのフルパス)が出ること。
                let expected = project_dir.join("full_dialogue.wav").display().to_string();
                assert!(error.contains(&expected), "{error}");
            }
            Ok(_) => panic!("missing wav must fail"),
        }
    }

    #[test]
    fn load_project_wav_name_case_differs_by_platform() {
        // temp_project が timeline/ を作る前提で、timeline.json と台本も置く。
        let project_dir = temp_project("wav-case");
        assert!(project_dir.join("timeline").is_dir());
        let script_path = project_dir.join("第1回.txt");
        let script = "[S01-L001] 蒼真:こんにちは\n";
        std::fs::write(&script_path, script).expect("write script");
        std::fs::write(
            project_dir.join("timeline").join("timeline.json"),
            format!(
                r#"{{"script_sha256":"{}","duration_ms":0,"sample_rate":48000,"lines":[]}}"#,
                crate::timeline::sha256_hex(script.as_bytes())
            ),
        )
        .expect("write timeline");
        let spec = WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        // 大文字小文字だけが違う名前でしか wav を置かない。
        let mut writer =
            WavWriter::create(project_dir.join("Full_Dialogue.wav"), spec).expect("create wav");
        writer.write_sample(0_i16).expect("write wav");
        writer.finalize().expect("finalize wav");

        let result = load_project(&script_path);
        std::fs::remove_dir_all(&project_dir).expect("remove project directory");
        if cfg!(windows) {
            // Windows は大文字小文字を区別しないので同名として開ける。
            assert!(result.is_ok(), "{:?}", result.err());
        } else {
            // Linux では無い扱い。クラッシュせず Err で、パス入りのメッセージを返す。
            let error = result
                .err()
                .expect("case-mismatched wav must fail on case-sensitive fs");
            assert!(error.contains("full_dialogue.wav"), "{error}");
        }
    }

    #[test]
    fn warns_only_when_audio_duration_differs_by_more_than_one_second() {
        for (name, timeline_duration, expects_warning) in [
            ("duration-warning", 0_u64, true),
            ("duration-match", 2_000_u64, false),
        ] {
            let project_dir = temp_project(name);
            let script_path = project_dir.join("第1回.txt");
            let script = "[S01-L001] 蒼真:こんにちは\n";
            std::fs::write(&script_path, script).expect("write script");
            std::fs::write(
                project_dir.join("timeline").join("timeline.json"),
                format!(
                    r#"{{"script_sha256":"{}","duration_ms":{timeline_duration},"sample_rate":48000,"lines":[{{"id":"S01-L001","start_ms":0,"end_ms":2000,"text":"こんにちは","missing":false}}]}}"#,
                    crate::timeline::sha256_hex(script.as_bytes())
                ),
            )
            .expect("write timeline");
            let spec = WavSpec {
                channels: 1,
                sample_rate: 48_000,
                bits_per_sample: 16,
                sample_format: SampleFormat::Int,
            };
            let mut writer =
                WavWriter::create(project_dir.join("full_dialogue.wav"), spec).expect("create wav");
            for _ in 0..96_000 {
                writer.write_sample(0_i16).expect("write wav");
            }
            writer.finalize().expect("finalize wav");

            let project = load_project(&script_path).expect("load project");
            assert_eq!(
                project
                    .warnings
                    .0
                    .iter()
                    .any(|warning| warning.contains("音声長")),
                expects_warning
            );
            std::fs::remove_dir_all(project_dir).expect("remove project directory");
        }
    }
}
