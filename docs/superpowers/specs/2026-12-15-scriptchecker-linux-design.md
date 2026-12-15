# ScriptChecker Linux 対応 設計(短い版)

## 目的と理由

Script2Video の Linux 版(v0.2.24、Ubuntu 26.04 専用)ができた。その周辺ツールである ScriptChecker も Linux で使えるようにする。成果物は 2 つ。

1. GitHub で公開するソース(Linux でビルド・実行できる)
2. Linux 用の実行ファイル配布パッケージ(Script2Video と同じ形)

## ゴール

- Ubuntu 26.04 (x86_64) で `cargo build --release` と `cargo test` が通り、起動して日本語が表示され、台本の再生・メーター・ルビ表示が Windows 版と同じに動く。
- 配布用 `tar.gz`(`ScriptChecker_v<版>_linux-x86_64.tar.gz`)を `scripts/package-linux.sh` で作れる。
- README に Linux の節(ビルドに必要なパッケージ、導入、起動)がある。
- GitHub Actions で Linux のビルドとテストが回る。

## ノンゴール

- Ubuntu 26.04 以外の配布対応(AppImage、古い glibc 向けビルド、他ディストリビューション向けパッケージ)。他の環境ではソースからビルドしてもらう。
- macOS 対応。
- 機能追加・UI の変更。
- 実行ファイルを GitHub に置くこと(Windows 版と同じく、配布は umacodeworks.jp。サイトへの掲載作業は別)。

## アンチゴール

- Windows 版の動作・既存テストの結果が変わること。
- Windows 専用コードを不要に作り直すこと。`cfg` で OS ごとに分けるだけにする。

## 現状調査(コードから)

- 画面 `eframe`、音声 `cpal`、ファイル選択 `rfd` はいずれも Linux 対応。
- Windows 専用なのは `src/fonts.rs` の日本語フォント読み込み(`C:\Windows\Fonts\...`)のみ。Linux では日本語が出ない。
- `main.rs` の `windows_subsystem` は Windows 以外では無視される。`.cargo/config.toml` の `crt-static` は Windows ターゲット限定で影響しない。
- ビルドには `libasound2-dev`、実行には ALSA と(ファイル選択用の)GTK3 か xdg-desktop-portal が要る見込み。実機で確認する。

## 採用する方針(案 A)

Script2Video と同じ配布の形にそろえる。

| 案 | 内容 | 判断 |
|---|---|---|
| **A** | tar.gz + `install.sh`、Ubuntu 26.04 限定、動的リンク | **採用**(Human が選択)。Script2Video と手順が揃い、既存スクリプトを流用できる |
| B | AppImage | 見送り。音声とファイル選択の同梱が重い |
| C | 古い Ubuntu でビルドして glibc 互換を広げる | 見送り。Script2Video が 26.04 限定なので揃える利点が薄い |

### 変更内容

1. **`src/fonts.rs`**: OS ごとに候補を分ける。Windows は現状のまま。Linux は `fc-match`(または既知のパス)で Noto Sans CJK JP を第一候補に、IPAゴシック等を後続候補にする。見つからなければ今と同じくエラーを返し、画面に警告を出す。探索のパス選びは純粋関数に切り出してテストする。
2. **`scripts/package-linux.sh`**(新規): Script2Video のものを元に作る。`scriptchecker` / `install.sh` / `INSTALL-linux.md` / `README.md` / `LICENSE` / `THIRD-PARTY-NOTICES.txt` を `ScriptChecker_v<版>/` に入れる。`ldd` と必要 glibc を表示する。
3. **`packaging/linux/install.sh` と `INSTALL-linux.md`**(新規): Script2Video のものを元に、26.04 チェック、`apt` で依存を導入(`libasound2t64`、GTK3 / portal、`fonts-noto-cjk`)、`~/.local/bin` か `--system` で導入、`--no-apt` / `--force` を備える。依存パッケージ名は実機の `ldd` の結果で確定する。
4. **README**: 「Linux」の節を足す(ビルド要件、`cargo run --release`、導入、Ubuntu 26.04 専用であること)。冒頭の「Windows 向け」の記述を直す。
5. **`.github/workflows/ci.yml`**(新規): Linux で `cargo build` と `cargo test`。GitHub のランナーに 26.04 が無ければ利用可能な最新の Ubuntu で回し、配布物の対象(26.04)とは別である旨を書く。※Script2Video には CI が無いため、これは本件で新設する。
6. **バージョン**: 0.1.23(Linux 対応)。

### 検証

- 開発機は Windows。Ubuntu 26.04 の環境(WSL2 など)でビルド・テスト・起動・音声再生を確認する。Script2Video 側で使った環境があればそれを使う。
- WSL2 では音声デバイスの扱いが特殊なため、音の出力確認は WSLg(PulseAudio 経由)で行う。実機の Ubuntu で確認できればなお良い。
- Windows でも `cargo test` を流し、結果が変わらないことを確認する。

## ビルダーに任せること

- Linux のフォント探索の具体的な順序と実装(`fc-match` を呼ぶか、パスの固定リストか)。
- 依存パッケージの正確な名前(`ldd` で確定)。
- CI のランナー選び。

## 未確認・リスク

- `cpal` が ALSA 経由で PipeWire 環境(Ubuntu 26.04 の標準)で問題なく鳴るか。実機確認が要る。
- `rfd` のバックエンド(GTK3 か portal)のどちらを既定にするか。実機で決める。
- 配布物のサイトへの掲載(umacodeworks.jp)は本件の範囲外。
