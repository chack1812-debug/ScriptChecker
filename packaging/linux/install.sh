#!/usr/bin/env bash
# ScriptChecker の Linux(Ubuntu 26.04 x86_64)向け導入スクリプト。
#
# 使い方(展開したフォルダの中で):
#   ./install.sh            自分のユーザー用に ~/.local/bin へ入れる
#   ./install.sh --system   全ユーザー用に /usr/local/bin へ入れる(sudo が要る)
#   ./install.sh --no-apt   apt での依存パッケージの導入を省く
#   ./install.sh --force    Ubuntu 26.04 以外でも続ける(動く保証はない)
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
system=0; use_apt=1; force=0
for a in "$@"; do
    case "$a" in
        --system) system=1 ;;
        --no-apt) use_apt=0 ;;
        --force)  force=1 ;;
        -h|--help) sed -n '2,8p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "不明な引数: $a" >&2; exit 2 ;;
    esac
done

[ -x "$here/scriptchecker" ] || { echo "scriptchecker が見つかりません(展開したフォルダの中で実行してください)" >&2; exit 1; }

# 1. 環境の確認。このバイナリは Ubuntu 26.04(glibc 2.43)でビルドしている。
. /etc/os-release 2>/dev/null || true
if [ "${ID:-}" != "ubuntu" ] || [ "${VERSION_ID:-}" != "26.04" ] || [ "$(uname -m)" != "x86_64" ]; then
    echo "このパッケージは Ubuntu 26.04(x86_64)専用です。検出: ${PRETTY_NAME:-不明} / $(uname -m)" >&2
    if [ "$force" -ne 1 ]; then echo "続けるには --force を付けてください。" >&2; exit 1; fi
    echo "--force が指定されたので続けます。" >&2
fi

sudo_cmd=""
if [ "$(id -u)" -ne 0 ]; then sudo_cmd="sudo"; fi

# 2. 依存パッケージ。音声(libasound2t64)、日本語フォント(fonts-noto-cjk)、
#    画面表示(wayland / xkbcommon / EGL / GL)、台本を開くダイアログ(xdg-desktop-portal)。
if [ "$use_apt" -eq 1 ]; then
    pkgs="libasound2t64 fonts-noto-cjk libwayland-client0 libxkbcommon0 libxkbcommon-x11-0 libegl1 libgl1 libgl1-mesa-dri libvulkan1 xdg-desktop-portal xdg-desktop-portal-gtk zenity"
    echo "依存パッケージを入れます($pkgs)"
    $sudo_cmd apt-get update
    # shellcheck disable=SC2086
    $sudo_cmd apt-get install -y $pkgs
fi

# 3. 本体と文書を置く。
if [ "$system" -eq 1 ]; then
    bin_dir=/usr/local/bin; doc_dir=/usr/local/share/doc/scriptchecker; as="$sudo_cmd"
else
    bin_dir="$HOME/.local/bin"; doc_dir="$HOME/.local/share/doc/scriptchecker"; as=""
fi
$as install -d "$bin_dir" "$doc_dir"
$as install -m 755 "$here/scriptchecker" "$bin_dir/scriptchecker"
for f in README.md LICENSE THIRD-PARTY-NOTICES.txt INSTALL-linux.md; do
    if [ -f "$here/$f" ]; then $as install -m 644 "$here/$f" "$doc_dir/$f"; fi
done
echo "導入先: $bin_dir/scriptchecker(文書: $doc_dir)"

# 4. 確認。GUI アプリなので起動はせず、未解決の動的依存が無いことだけ確かめる。
status=0
if ldd "$bin_dir/scriptchecker" | grep 'not found'; then
    echo "[警告] 上の共有ライブラリが見つかりません。" >&2; status=1
else
    echo "動的依存: すべて解決できました"
fi
case ":$PATH:" in
    *":$bin_dir:"*) ;;
    *) echo "[注意] $bin_dir が PATH にありません。Ubuntu 標準の ~/.profile は ~/.local/bin があれば PATH に加えるので、いったんログインし直してください(または $bin_dir/scriptchecker で直接起動できます)。それでも PATH に無ければ、~/.profile などに export PATH=\"$bin_dir:\$PATH\" を足してください。" ;;
esac
font_info="$(fc-match -f '%{family}|%{file}' 'sans:lang=ja' 2>/dev/null || true)"
case "${font_info%%|*}" in
    *CJK*|*Gothic*|*Mincho*) echo "日本語フォント: ${font_info%%|*}(${font_info#*|})" ;;
    *) echo "[警告] 日本語フォントが見つかりません。fonts-noto-cjk を入れてください。" >&2; status=1 ;;
esac
exit "$status"
