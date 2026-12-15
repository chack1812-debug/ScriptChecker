# ScriptChecker Linux 版の導入

## 動作環境

- **Ubuntu 26.04 LTS(x86_64)専用**。このバイナリは Ubuntu 26.04(glibc 2.43)でビルドしており、それより古い Ubuntu やほかのディストリビューションでは動かない。デスクトップ環境(Wayland または X11)が要る。
- 必要なパッケージ(`install.sh` が apt で入れる):

| パッケージ | 用途 |
| --- | --- |
| `libasound2t64` | 音声の再生(ALSA。PipeWire / PulseAudio 経由でも使える) |
| `fonts-noto-cjk` | 日本語の表示 |
| `libwayland-client0`・`libxkbcommon0`・`libxkbcommon-x11-0`・`libegl1`・`libgl1`・`libgl1-mesa-dri`・`libvulkan1` | 画面表示 |
| `xdg-desktop-portal`・`xdg-desktop-portal-gtk` | 台本を開くファイル選択ダイアログ |
| `zenity` | エラー表示・ファイル選択の予備(これが無いと失敗時に何も表示されない) |

## 導入

```bash
tar -xzf ScriptChecker_v<版>_linux-x86_64.tar.gz
cd ScriptChecker_v<版>
./install.sh             # 自分のユーザー用(~/.local/bin)
./install.sh --system    # 全ユーザー用(/usr/local/bin、sudo が要る)
```

オプション: `--no-apt`(apt の導入を省く)、`--force`(Ubuntu 26.04 以外でも続ける。動く保証はない)、`-h`(使い方の表示)。

`~/.local/bin` が PATH に無いときは、まずログインし直す(Ubuntu 標準の `~/.profile` は `~/.local/bin` があれば PATH に加える。`~/.local/bin/scriptchecker` で直接起動してもよい)。それでも PATH に無ければ、`~/.profile` に `export PATH="$HOME/.local/bin:$PATH"` を足す。

## 起動

```bash
scriptchecker                 # ファイル選択ダイアログで台本を選ぶ
scriptchecker 第60回.txt      # 台本を直接開く
```

## 必要なもの

台本ファイルと同じフォルダに、以下が必要。

```
第N回.txt                 台本。[S01-L001] 話者:台詞 の行と #paragraph[S01] 見出し を含む
full_dialogue.wav         全体の音声(Linux ではファイル名の大文字小文字が区別される)
timeline/timeline.json    各行の開始・終了時刻(Script2Video の build が作る)
```

## ほかのディストリビューション

配布する実行ファイルは Ubuntu 26.04 専用。ほかのディストリビューションでは、ソースからビルドする。手順は `README.md` の「Linux」の節の「ソースからのビルド」を参照。

## ライセンス

`LICENSE` と、依存ライブラリのライセンス表示 `THIRD-PARTY-NOTICES.txt` を同梱している。導入後は `~/.local/share/doc/scriptchecker/`(`--system` では `/usr/local/share/doc/scriptchecker/`)に置かれる。
