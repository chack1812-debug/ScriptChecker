# ScriptChecker Linux 対応 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** ScriptChecker を Ubuntu 26.04 (x86_64) でビルド・実行でき、Script2Video と同じ形の配布 tar.gz を作れるようにする。

**Architecture:** 画面(eframe)・音声(cpal)・ファイル選択(rfd)は Linux 対応済みなので、Windows 専用の日本語フォント読み込み(`src/fonts.rs`)だけを `cfg` ではなく「候補パスを返す純粋関数」で OS 別に分ける。配布は Script2Video の `package-linux.sh` / `install.sh` を元に作る。

**Tech Stack:** Rust (edition 2024), eframe 0.31, cpal 0.15, rfd 0.15, bash, GitHub Actions

**Spec:** `docs/superpowers/specs/2026-12-15-scriptchecker-linux-design.md`(参考実装: `../Script2Video/scripts/package-linux.sh`, `../Script2Video/packaging/linux/install.sh`)

## Global Constraints

- 配布対象は **Ubuntu 26.04 (x86_64) 限定**。動的リンク。ビルドした環境の glibc より古い環境では動かない。
- Windows 版の動作・既存テストの結果を変えない。Windows 専用コードは作り直さず、OS 別の分岐を足すだけにする。
- 機能追加・UI 変更はしない。macOS・AppImage・他ディストリビューション向けパッケージは作らない。
- 実行ファイルは GitHub に置かない(配布は umacodeworks.jp。サイトへの掲載は範囲外)。
- バージョンは `0.1.23`。配布物名は `ScriptChecker_v0.1.23_linux-x86_64.tar.gz`、中身は `ScriptChecker_v0.1.23/` フォルダ 1 つ。
- 日本語のメッセージ・コメントは既存の流儀(日本語)に合わせる。コミットメッセージは既存の `feat:` / `fix:` + 日本語の形式。
- コミット・push はユーザーの指示があるときだけ行う(Conservative プロファイル)。各タスクの Commit 手順は「ユーザーが許可している場合のみ」実行する。
- 作業の追跡は `bd` を使う(着手前に `bd create` で起票し、`bd update <id> --claim`)。

## Review Focus

1. **日本語・空白を含む台本パス**(`~/動画/第60回/第60回.txt`)で `load_project` が通ること(Linux ファイルシステムは UTF-8 パス)。→ Task 2
2. **ファイル名の大文字小文字**: Linux では `full_dialogue.wav` と `Full_Dialogue.wav` は別物。無いときは `load_wav` のエラーにファイルのパスが出て、起動時ダイアログに表示されること(クラッシュしない)。→ Task 2
3. **CRLF 改行・BOM 付きの台本**(Windows で作った台本を Linux へ持ち込む)が、LF と同じ結果にパースされること。→ Task 2
4. **日本語フォントが 1 つも無い環境**で、パニックせず従来どおりエラー文字列を返し、画面に警告が出ること。→ Task 1
5. **音声出力デバイスが無い環境**(WSL で音声が無い、サーバー等)で、起動時にパニックせず `start_output` のエラーが画面に出ること。→ Task 2

---

### Task 1: 日本語フォント探索を OS 別にする

**Files:**
- Modify: `src/fonts.rs`
- Test: `src/fonts.rs`(末尾の `#[cfg(test)] mod tests`)

**Interfaces:**
- Consumes: なし
- Produces:
  - `pub(crate) fn font_candidates(windows: bool) -> Vec<(String, std::path::PathBuf)>` — 優先順の `(表示名, パス)` 一覧。純粋関数(ファイルを読まない)。
  - `pub fn install_japanese_font(ctx: &egui::Context) -> Result<(), String>` — シグネチャ不変。`main.rs` の呼び出しはそのまま。

- [ ] **Step 1: Write the failing tests**

`font_candidates` に対し、次をアサートするテストを `src/fonts.rs` に書く。
- `windows_candidates_keep_current_order`: `font_candidates(true)` の表示名が `["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"]` の順で、パスが `C:\Windows\Fonts\<名前>` で終わる。
- `linux_candidates_prefer_noto_cjk`: `font_candidates(false)` の先頭が `/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc`。
- `linux_candidates_include_ipa_fallback`: `font_candidates(false)` に `IPAexGothic` または `ipag` を含むパスが 1 つ以上ある。
- `linux_candidates_have_no_windows_paths`: `font_candidates(false)` のどのパスも `C:\` を含まない。

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --lib fonts`
Expected: FAIL(`font_candidates` が未定義でコンパイルエラー)

- [ ] **Step 3: Implement `font_candidates` and use it in `install_japanese_font`**

`font_candidates(windows)` は、Windows なら現状の 3 つ、そうでなければ Linux の既知パス(Noto Sans CJK は `/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc` を先頭に、`/usr/share/fonts/truetype/noto/` 配下の同名 ttc、続けて IPAexゴシック・IPAゴシックの Ubuntu の標準パス)を返す。`install_japanese_font` は `font_candidates(cfg!(windows))` を順に `std::fs::read` する。1 つも読めなければ、Linux のときだけ `fc-match -f %{file} "Noto Sans CJK JP"` を `std::process::Command` で呼んで得たパスを最後の候補として試す(失敗・未導入は無視)。それでも見つからなければ、既存と同じ形式のエラー文字列(`日本語フォントが見つかりません: ...`、Linux では `fonts-noto-cjk を入れてください` を添える)を返す。`FontData` への登録処理は現状のまま。

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --lib fonts`
Expected: PASS(4 件)。Windows でも Linux でも同じ結果。

- [ ] **Step 5: Commit**

```bash
git add src/fonts.rs
git commit -m "feat: 日本語フォントの探索を Linux に対応させる"
```

---

### Task 2: Ubuntu 26.04 でビルド・テスト・起動を確認し、見つかった問題を直す

**Files:**
- Modify: `src/**`(Linux で見つかった問題の修正のみ。無ければ変更なし)
- Test: `src/app.rs`, `src/script.rs`, `src/audio.rs`(Review Focus 1〜3, 5 のテスト追加)

**Interfaces:**
- Consumes: `app::load_project(&Path) -> Result<Project, String>`, `script::parse_script(&str) -> Vec<ScriptItem>`, `output::start_output(AudioData, Arc<Mutex<Transport>>) -> Result<Output, String>`, Task 1 の `install_japanese_font`
- Produces: Ubuntu 26.04 で `cargo build --release` と `cargo test` が通るソース。ビルド・実行に必要な apt パッケージ名の確定リスト(Task 3・4 が使う)。

- [ ] **Step 1: 環境を用意する**

Ubuntu 26.04 の環境(WSL2 など。Script2Video のビルドに使った環境があればそれ)で、リポジトリを(Windows 側を `/mnt/d/...` で直接ビルドせず)Linux 側のディレクトリへ複製またはコピーする。`sudo apt install build-essential pkg-config libasound2-dev libgtk-3-dev fonts-noto-cjk` と Rust(edition 2024 対応版)を入れる。入れたパッケージ名を記録する。

- [ ] **Step 2: ビルドとテストを流す**

Run: `cargo build --release && cargo test`
Expected: PASS。失敗があれば、原因が Windows 前提(パス区切り・環境変数・テストの固定パス)かを `systematic-debugging` で確認し、該当箇所だけ直す。直した箇所には回帰テストを付ける。

- [ ] **Step 3: Review Focus のテストを書く**

`src/app.rs` のテストに、一時ディレクトリを使う次のテストを足す(既存のテスト用ヘルパがあれば流用)。
- `load_project_accepts_japanese_and_space_in_path`: 一時ディレクトリ配下に `動画 テスト/第1回/` を作り、最小の台本・`timeline/timeline.json`・`full_dialogue.wav` を置くと `load_project` が `Ok`。
- `load_project_reports_missing_wav_path`: `full_dialogue.wav` が無いと `Err` で、メッセージに `full_dialogue.wav` を含む。
`src/script.rs` のテストに、次を足す。
- `parse_script_handles_crlf_and_bom`: `"\u{feff}#paragraph[S01] 見出し\r\n[S01-L001] 話者:台詞\r\n"` の結果が、LF 版と等しい。
`src/output.rs` のテストに、出力デバイスが無い場合の確認を足せるか検討する。`cpal` の実デバイスに依存するため単体テストにできなければ、Step 4 の手動確認(デバイス無しで起動)で代える。

Run: `cargo test`
Expected: 追加したテストが PASS(Linux・Windows 両方)。

- [ ] **Step 4: 起動と動作を実機で確認する**

`cargo run --release -- <台本パス>` で次を確認し、結果を記録する(画面確認は WSLg か実機)。
- 日本語が表示される。フォントを一時的に見えなくした状態(`fc-match` 結果と固定パスの両方が無い)では、警告が画面に出てクラッシュしない(Review Focus 4)。
- 再生・一時停止・シーク・メーター・ルビ表示・台本の文字選択とコピー・`台本を開く` のファイル選択ダイアログが動く。ダイアログが出ないなら `rfd` のバックエンドを調べ、必要な apt パッケージを確定する。
- 音声出力デバイスが無い状態(WSL で音声無し)で、起動時にパニックせずエラーが画面に出る(Review Focus 5)。
- PipeWire 環境で音が鳴る。

- [ ] **Step 5: Windows で `cargo test` を流す**

Run(Windows): `cargo test`
Expected: Linux 対応前と同じ件数が PASS。

- [ ] **Step 6: Commit**

```bash
git add src
git commit -m "fix: Linux でのビルド・テスト・起動の問題を直す"
```
(直す箇所が無く、テスト追加のみなら `test:` で。)

---

### Task 3: Linux 配布パッケージ(package-linux.sh / install.sh / INSTALL-linux.md)

**Files:**
- Create: `scripts/package-linux.sh`
- Create: `packaging/linux/install.sh`
- Create: `packaging/linux/INSTALL-linux.md`

**Interfaces:**
- Consumes: Task 2 で確定した実行時依存の apt パッケージ名、`Cargo.toml` の `version`
- Produces: `dist/ScriptChecker_v<版>_linux-x86_64.tar.gz`。展開すると `ScriptChecker_v<版>/{scriptchecker, install.sh, INSTALL-linux.md, README.md, LICENSE, THIRD-PARTY-NOTICES.txt}`。

- [ ] **Step 1: `scripts/package-linux.sh` を作る**

`../Script2Video/scripts/package-linux.sh` を元にする。違いは、版を `Cargo.toml` の `version = "..."` から取ること、`cargo build --release`、成果物 `target/release/scriptchecker`、名前 `ScriptChecker_v${version}`、同梱ファイルは上記 6 つ(取扱説明書 HTML は無い)であること。`--skip-build` を受け付け、`ldd` と必要 glibc を表示し、最後に SHA-256 と tar の中身一覧を出す。実行ビットを付ける(`chmod +x`、`git update-index --chmod=+x`)。

- [ ] **Step 2: `packaging/linux/install.sh` を作る**

`../Script2Video/packaging/linux/install.sh` を元にする。オプション `--system` / `--no-apt` / `--force` / `-h` は同じ。違いは、本体名が `scriptchecker`、導入先の文書フォルダが `.../share/doc/scriptchecker`、`apt-get install` する依存が Task 2 で確定したもの(最低限 `libasound2t64` と `fonts-noto-cjk`、ファイル選択用の GTK3 または portal)であること、`ffmpeg` は不要なこと、最後の確認で `scriptchecker --version` を呼ばずに(GUI のため)`ldd` で未解決の依存が無いことを確かめること。日本語フォントが見つからなければ警告を出す点は同じ。

- [ ] **Step 3: `packaging/linux/INSTALL-linux.md` を作る**

Ubuntu 26.04 専用であること、`./install.sh` の使い方と各オプション、導入後の起動(`scriptchecker [台本.txt]`)、台本と同じフォルダに必要なファイル(README の「必要なもの」と同じ)、他のディストリビューションではソースからビルドすること(README の Linux の節へのリンク)、ライセンス表示を書く。

- [ ] **Step 4: パッケージを作って検証する**

Ubuntu 26.04 上で:
Run: `scripts/package-linux.sh`
Expected: tar.gz ができ、`ldd` の出力に `not found` が無い。tar の中身が上記 6 ファイル。

別の空のディレクトリへ展開し、`./install.sh --no-apt` を実行して `~/.local/bin/scriptchecker` が入ること、Ubuntu 26.04 以外では `--force` 無しだと止まることを確認する(26.04 環境では `/etc/os-release` を読む部分を目視で読み合わせる)。導入した `scriptchecker` を起動できる。

- [ ] **Step 5: Commit**

```bash
git add scripts/package-linux.sh packaging/linux
git commit -m "feat: Linux 用の配布パッケージを作る package-linux.sh と導入スクリプトを追加する"
```

---

### Task 4: README・CI・バージョン

**Files:**
- Modify: `README.md`, `Cargo.toml`, `Cargo.lock`
- Create: `.github/workflows/ci.yml`

**Interfaces:**
- Consumes: Task 2 の apt パッケージ名、Task 3 の配布物名
- Produces: 版 0.1.23、README の Linux の節、Linux CI

- [ ] **Step 1: バージョンを上げる**

`Cargo.toml` の `version` を `0.1.23` にし、`cargo build` で `Cargo.lock` を更新する。`README.md` 内の `v0.1.22` の記述(zip の直接リンク)は **Windows 版 zip がまだ 0.1.22 のままなら変えない**。Windows 版も 0.1.23 で作り直して公開する場合のみ更新する。どちらかをユーザーに確認する。

- [ ] **Step 2: README を直す**

冒頭の「Windows 向けの」を「Windows と Linux (Ubuntu 26.04) で動く」に直す。「ダウンロード」の節に Linux 版(`ScriptChecker_v0.1.23_linux-x86_64.tar.gz`、サイトで配布。リンクはサイトに掲載してから足す旨を TODO にせず、リンク無しで「配布ページで配布予定」と書く)を足す。新しい「Linux」の節に、Ubuntu 26.04 限定であること、導入(展開 → `./install.sh`)、ソースからのビルドに必要な apt パッケージ(Task 2 で確定したもの)と `cargo run --release`、日本語フォント(`fonts-noto-cjk`)が要ることを書く。「起動」の PowerShell の例の後に bash の例を足す。配布用パッケージの作り方に `scripts/package-linux.sh` を加える。

- [ ] **Step 3: CI を作る**

`.github/workflows/ci.yml`: `push` と `pull_request` で起動。`ubuntu-latest`(26.04 のランナーが使えるならそれ。使えなければ最新の Ubuntu で、配布対象とは別である旨をファイル内コメントに書く)で、apt で Task 2 のビルド依存を入れ、Rust(stable、edition 2024 対応版)を入れ、`cargo build --release` と `cargo test` を流す。Windows ジョブは足さない。YAML の構文は `python -c "import yaml,sys; yaml.safe_load(open('.github/workflows/ci.yml'))"` で確認する。

- [ ] **Step 4: Verify**

Run: `cargo build --release && cargo test`(Windows)
Expected: PASS。`README.md` の Markdown に壊れた表・リンクが無いことを目視で確認する。

- [ ] **Step 5: Commit**

```bash
git add README.md Cargo.toml Cargo.lock .github/workflows/ci.yml
git commit -m "feat: Linux (Ubuntu 26.04) に対応する (v0.1.23)"
```

---

### Task 5: 最終確認とハンドオフ

**Files:** なし(確認のみ)

- [ ] **Step 1: 全体を確認する**

- Ubuntu 26.04: `cargo build --release`・`cargo test` が PASS、`scripts/package-linux.sh` で tar.gz ができる。
- Windows: `cargo test` が Linux 対応前と同じ件数で PASS、`scripts\package.ps1` で zip が作れる。
- `git status` で意図しない差分(`dist/` の成果物、`target/` 等)が無いこと。`.gitignore` に `dist/` が含まれているか確認し、無ければ足す。

- [ ] **Step 2: ハンドオフ**

変更ファイル、検証結果(実機で確認できた項目と、できなかった項目 — 特に PipeWire での音出力とファイル選択ダイアログ)、tar.gz の SHA-256、`bd` の状態、提案するコミット・push のコマンドを報告する。サイト(umacodeworks.jp)への掲載は範囲外であることを添える。完了した `bd` の issue を `bd close` する。
