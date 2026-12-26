#!/usr/bin/env bash
# [INPUT]: 版本标签、官网签名清单与安装包、src/update/mod.rs 中的地址与公钥
# [OUTPUT]: GitHub Release，安装包与官网逐字节相同，附 SHA256SUMS
# [POS]: 官网发布之后，把同一份安装包放到 GitHub
# [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
#
# 用法 scripts/release.sh v0.3.0 [--draft]，需要 gh、jq 和 OpenSSL 3。
set -euo pipefail
cd "$(dirname "$0")/.."

tag=${1:?用法 scripts/release.sh v0.3.0 [--draft]}
shift
version=${tag#v}
source=src/update/mod.rs
origin=$(sed -n 's/^const ORIGIN: &str = "\(.*\)";$/\1/p' "$source")
public=$(sed -n 's/^const PUBLIC: &str = "\(.*\)";$/\1/p' "$source")
[[ -n "$origin" && ${#public} == 64 ]] || { echo "$source 中没有更新地址或公钥" >&2; exit 1; }

fetch() { curl -fsSL --proto '=https' --retry 3 --connect-timeout 20 --max-time 300 "$1" -o "$2"; }

# 临时目录留给系统清理
stage=$(mktemp -d)
mkdir "$stage/files"
fetch "$origin/updates/openbrf-studio.json" "$stage/manifest.json"
jq -j .payload "$stage/manifest.json" >"$stage/payload"
jq -j .signature "$stage/manifest.json" | xxd -r -p >"$stage/signature"
# Ed25519 公钥的 DER 固定前缀
xxd -r -p <<<"302a300506032b6570032100$public" >"$stage/public.der"
openssl pkeyutl -verify -pubin -keyform DER -inkey "$stage/public.der" -rawin \
  -in "$stage/payload" -sigfile "$stage/signature"

jq -e --arg version "$version" '.app == "openbrf-studio" and .version == $version' "$stage/payload" >/dev/null || {
  echo "官网当前版本是 $(jq -r .version "$stage/payload")，与标签 $tag 不同" >&2
  exit 1
}

while IFS=$'\t' read -r path sha bytes; do
  file="$stage/files/${path##*/}"
  fetch "$origin$path" "$file"
  [[ $(wc -c <"$file") -eq $bytes ]] || { echo "${path##*/} 的大小与清单不同" >&2; exit 1; }
  [[ $(openssl dgst -sha256 -r "$file" | cut -d' ' -f1) == "$sha" ]] || { echo "${path##*/} 的摘要与清单不同" >&2; exit 1; }
  echo "$sha  ${path##*/}" | tee -a "$stage/files/SHA256SUMS"
done < <(jq -r '.packages[] | [.path, .sha256, .bytes] | @tsv' "$stage/payload")

{
  jq -r '.changes[] | "- " + .' "$stage/payload"
  printf '\n安装包与[官网](%s/#download)相同，可用 SHA256SUMS 核对。macOS 版未经 Apple 公证。\n' "$origin"
} >"$stage/notes.md"

gh release create "$tag" "$stage"/files/* --title "OpenBRF Studio $version" --notes-file "$stage/notes.md" "$@"
