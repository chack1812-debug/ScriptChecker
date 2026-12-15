#!/usr/bin/env bash
# Linux(x86_64)向けの配布用 tar.gz(dist/ScriptChecker_v<版>_linux-x86_64.tar.gz)を作る。
#
# release ビルド → 動的依存の一覧表示 → tar.gz 作成。中身は ScriptChecker_v<版>/ フォルダ 1 つ:
#   scriptchecker / install.sh / INSTALL-linux.md / README.md / LICENSE / THIRD-PARTY-NOTICES.txt
# ビルドした環境の glibc(Ubuntu 26.04 で 2.43)より古い Linux では動かない。配布は Ubuntu 26.04 限定とする。
#
# 使い方: scripts/package-linux.sh [--skip-build]
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

version="$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' Cargo.toml | head -1)"
[ -n "$version" ] || { echo "Cargo.toml に version がありません" >&2; exit 1; }

if [ "${1:-}" != "--skip-build" ]; then
    cargo build --release
fi

target="${CARGO_TARGET_DIR:-$root/target}"
bin="$target/release/scriptchecker"
[ -x "$bin" ] || { echo "ビルド成果物がありません: $bin" >&2; exit 1; }

echo "動的依存:"
deps="$(ldd "$bin")"
sed 's/^/  /' <<<"$deps"
if grep -q 'not found' <<<"$deps"; then
    echo "未解決の動的依存があります" >&2; exit 1
fi
glibc_need="$(objdump -T "$bin" 2>/dev/null | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1 || true)"
echo "必要な glibc: ${glibc_need:-不明}"

name="ScriptChecker_v${version}"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/$name"
install -m 755 "$bin" "$stage/$name/scriptchecker"
strip "$stage/$name/scriptchecker" 2>/dev/null || true
install -m 755 packaging/linux/install.sh "$stage/$name/install.sh"
install -m 644 packaging/linux/INSTALL-linux.md "$stage/$name/INSTALL-linux.md"
for f in README.md LICENSE THIRD-PARTY-NOTICES.txt; do
    [ -f "$f" ] || { echo "同梱するファイルがありません: $f" >&2; exit 1; }
    install -m 644 "$f" "$stage/$name/$f"
done

mkdir -p dist
out="$root/dist/${name}_linux-x86_64.tar.gz"
rm -f "$out"
tar -C "$stage" --owner=0 --group=0 -czf "$out" "$name"

echo "作成しました: $out"
echo "SHA-256: $(sha256sum "$out" | cut -d' ' -f1)"
tar -tzvf "$out" | sed 's/^/  /'
