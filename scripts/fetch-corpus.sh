#!/usr/bin/env bash
# Fetch and verify the pinned real-file PSD/PSB/ATN test corpus of eikopixel-psd.
#
# Corpus files are never committed to this repository: they are fetched into corpus/
# (gitignored) from upstream repositories pinned to immutable commits and verified
# against the SHA-256 manifests under scripts/corpus/. The pins and layout are modeled
# on Photocraft's xtask/src/corpus_pins.rs.
#
# Usage: scripts/fetch-corpus.sh [--all | --photoshop | --psd | --psd-tools | --ag-psd | --atn]...
#                               [--check] [--update-manifest] [--dest DIR] [--help]
#
#   (no selection)    fetch every missing or stale corpus below
#   --photoshop       corpus/photoshop   storytold/photocraft-corpus photoshop/ (262 PSDs, MIT OR Apache-2.0)
#   --psd-tools       corpus/psd-tools   psd-tools/psd-tools tests/psd_files (309 PSD/PSB, MIT)
#   --ag-psd          corpus/ag-psd      Agamnentzar/ag-psd test/ (173 PSD/PSB, MIT)
#   --psd             corpus/psd         small mixed subset: psd-tools/ (119) + ag-psd/ (51) (MIT)
#   --atn             corpus/atn         16 .atn action sets from seven repositories (MIT, BSD, Unlicense)
#   --check           verify the destination against the manifests; no network, no writes
#   --update-manifest re-hash the files listed in the manifests at the current pins, then fetch
#   --dest DIR        corpus root (default: $CRAFT_PSD_CORPUS when set, else <repo>/corpus)
#   --help            show this help
#
# Idempotent: a corpus whose destination already matches its manifest is left untouched
# (and not downloaded). Downloads go to a fresh mktemp directory, are verified against
# the manifest before any existing corpus directory is replaced, and the temporary
# directory is removed on exit. Normal `cargo test` never invokes this script and never
# touches the network.
#
# Licences: the fetched files keep their upstream licences, copied next to them and
# listed in the manifests (photocraft-corpus: MIT OR Apache-2.0 + NOTICE; psd-tools:
# MIT, Copyright (c) 2019 Kota Yamaguchi; ag-psd: MIT, Copyright (c) 2016 Agamnentzar;
# ATN repositories: MIT/BSD/Unlicense as listed in SOURCES.md). Do not commit corpus files.

set -euo pipefail

PHOTOCRAFT_CORPUS_REPO="storytold/photocraft-corpus"
PHOTOCRAFT_CORPUS_COMMIT="5a875c6fffc8746d406af1e2d905843522093a54"
PSD_TOOLS_REPO="psd-tools/psd-tools"
PSD_TOOLS_COMMIT="96eb134c17b2c65edf4c4151c0f00b802ada86c2"
AG_PSD_REPO="Agamnentzar/ag-psd"
AG_PSD_COMMIT="387049670cb89b88fb8fe1b7c01aeacf98dd2e3b"

SBARIL_REPO="sbaril/Photoshop-Scripts"
SBARIL_COMMIT="622493c9c617c9d2ff38500e8e512c0ad421eed9"
BJANGO_REPO="bjango/Bjango-Actions"
BJANGO_COMMIT="0fdc790b4931fd36816e6056dd84c2aa0d3ff054"
BKWLD_REPO="BKWLD/photoshop-actions"
BKWLD_COMMIT="d1a5d24e02bf23f78659106473ef7d8c747bea00"
ATNTOOLS_REPO="mrijk/atntools"
ATNTOOLS_COMMIT="529db30b631f32bc7970121af0393853c2154fa0"
TRIMMER_REPO="damsmcfly/photoshop-cleaner-trimmer"
TRIMMER_COMMIT="fd3814df2a625ed7a015633eb91d8fe2f5bbe9a0"
ALPHA_UTILITY_REPO="uclagamelab/AlphaUtilityAdditions"
ALPHA_UTILITY_COMMIT="7bdae950a7db4c6c2224bcaf08f4c17ec18958cb"
GIF_CREATOR_REPO="overbyte/photoshop-gif-creator-script"
GIF_CREATOR_COMMIT="9fb78e8c09a21678afc84ccb31a435bd242894df"

# Generic User-Agent: no personal details in requests.
USER_AGENT="eikopixel-psd-corpus-dev"

SCRIPT_DIR=$(cd "$(dirname "$0")" && pwd)
REPO_ROOT=$(cd "$SCRIPT_DIR/.." && pwd)
MANIFEST_DIR="$SCRIPT_DIR/corpus"

TMP_ROOT=""
STAGE_DIR=""
ROOTS=()

die() {
  printf 'fetch-corpus: %s\n' "$*" >&2
  exit 1
}

cleanup() {
  local status=$?
  trap - EXIT INT TERM
  if [ -n "${STAGE_DIR:-}" ] && [ -d "$STAGE_DIR" ]; then
    rm -rf "$STAGE_DIR"
  fi
  if [ -n "${TMP_ROOT:-}" ] && [ -d "$TMP_ROOT" ]; then
    rm -rf "$TMP_ROOT"
  fi
  exit "$status"
}

usage() {
  cat <<'EOF'
Fetch and verify the pinned real-file PSD/PSB/ATN test corpus of eikopixel-psd.

Usage: scripts/fetch-corpus.sh [--all | --photoshop | --psd | --psd-tools | --ag-psd | --atn]...
                              [--check] [--update-manifest] [--dest DIR] [--help]

  (no selection)    fetch every missing or stale corpus below
  --photoshop       corpus/photoshop   storytold/photocraft-corpus photoshop/ (262 PSDs, MIT OR Apache-2.0)
  --psd-tools       corpus/psd-tools   psd-tools/psd-tools tests/psd_files (309 PSD/PSB, MIT)
  --ag-psd          corpus/ag-psd      Agamnentzar/ag-psd test/ (173 PSD/PSB, MIT)
  --psd             corpus/psd         small mixed subset: psd-tools/ (119) + ag-psd/ (51) (MIT)
  --atn             corpus/atn         16 .atn action sets from seven repositories (MIT, BSD, Unlicense)
  --check           verify the destination against the manifests; no network, no writes
  --update-manifest re-hash the files listed in the manifests at the current pins, then fetch
  --dest DIR        corpus root (default: $CRAFT_PSD_CORPUS when set, else <repo>/corpus)
  --help            show this help

The corpus is gitignored and never committed. `cargo test --features corpus` reads it
from corpus/ at the repository root, or from $CRAFT_PSD_CORPUS when set. Without the
corpus, run the normal `cargo test --workspace` (the smoke tests use synthetic fixtures).

Pins (upstream repository at an immutable commit; manifests under scripts/corpus/):
EOF
  printf '  photoshop    %s @ %s\n' "$PHOTOCRAFT_CORPUS_REPO" "$PHOTOCRAFT_CORPUS_COMMIT"
  printf '  psd-tools    %s @ %s\n' "$PSD_TOOLS_REPO" "$PSD_TOOLS_COMMIT"
  printf '  ag-psd       %s @ %s\n' "$AG_PSD_REPO" "$AG_PSD_COMMIT"
  printf '  atn          sbaril/Photoshop-Scripts @ %s\n' "$SBARIL_COMMIT"
  printf '               bjango/Bjango-Actions @ %s\n' "$BJANGO_COMMIT"
  printf '               BKWLD/photoshop-actions @ %s\n' "$BKWLD_COMMIT"
  printf '               mrijk/atntools @ %s\n' "$ATNTOOLS_COMMIT"
  printf '               damsmcfly/photoshop-cleaner-trimmer @ %s\n' "$TRIMMER_COMMIT"
  printf '               uclagamelab/AlphaUtilityAdditions @ %s\n' "$ALPHA_UTILITY_COMMIT"
  printf '               overbyte/photoshop-gif-creator-script @ %s\n' "$GIF_CREATOR_COMMIT"
}

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | cut -d' ' -f1
  elif command -v openssl >/dev/null 2>&1; then
    openssl dgst -sha256 "$1" | sed 's/^.* //'
  else
    die "no SHA-256 tool found (need sha256sum, shasum or openssl)"
  fi
}

# Parses one manifest line "<64 hex>  <relative path>" into M_HASH and M_REL.
parse_manifest_line() {
  local line=$1
  case "$line" in
    *"  "*) ;;
    *) return 1 ;;
  esac
  M_HASH=${line%%  *}
  M_REL=${line#*  }
  [ "${#M_HASH}" -eq 64 ] || return 1
  case "$M_HASH" in
    *[!0-9a-f]*) return 1 ;;
  esac
  [ -n "$M_REL" ] || return 1
  case "$M_REL" in
    /*|*..*|*\\*) return 1 ;;
  esac
  return 0
}

# manifest_verify NAME DIR MANIFEST [QUIET]: every manifest entry must exist under DIR
# and match its SHA-256. Returns nonzero on missing, mismatched or invalid entries.
manifest_verify() {
  local name=$1 dir=$2 manifest=$3 quiet=${4:-0}
  local problems=0 count=0 missing=0 mismatched=0 line file got
  if [ ! -d "$dir" ]; then
    if [ "$quiet" != 1 ]; then
      printf '%s: MISSING %s (run scripts/fetch-corpus.sh --%s)\n' "$name" "$dir" "$name"
    fi
    return 1
  fi
  while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in
      ''|'#'*) continue ;;
    esac
    if ! parse_manifest_line "$line"; then
      if [ "$quiet" != 1 ]; then
        printf '%s: invalid manifest line: %s\n' "$name" "$line"
      fi
      problems=$((problems + 1))
      continue
    fi
    count=$((count + 1))
    file="$dir/$M_REL"
    if [ ! -f "$file" ]; then
      missing=$((missing + 1))
      problems=$((problems + 1))
      if [ "$quiet" != 1 ]; then
        printf '%s: missing %s\n' "$name" "$M_REL"
      fi
      continue
    fi
    got=$(sha256_file "$file")
    if [ "$got" != "$M_HASH" ]; then
      mismatched=$((mismatched + 1))
      problems=$((problems + 1))
      if [ "$quiet" != 1 ]; then
        printf '%s: sha256 mismatch %s\n' "$name" "$M_REL"
      fi
    fi
  done < "$manifest"
  if [ "$count" -eq 0 ]; then
    if [ "$quiet" != 1 ]; then
      printf '%s: empty manifest %s\n' "$name" "$manifest"
    fi
    return 1
  fi
  if [ "$problems" -ne 0 ]; then
    if [ "$quiet" != 1 ]; then
      printf '%s: %s of %s entries failed (%s missing, %s mismatched)\n' "$name" "$problems" "$count" "$missing" "$mismatched"
    fi
    return 1
  fi
  if [ "$quiet" != 1 ]; then
    printf '%s: %s files match %s\n' "$name" "$count" "$manifest"
  fi
  return 0
}

# resolve_source REL ROOT... sets RESOLVED_SOURCE to the file in the extracted upstream
# tree for the manifest-relative path REL. A root is "prefix|repo_root|subdir|extras"
# where extras are "dest_path=source_path;..." relative to repo_root; the longest
# matching prefix wins.
resolve_source() {
  local rel=$1 spec prefix rest repo_root subdir extras plen
  local best_len=-1 best_prefix="" best_root="" best_subdir="" best_extras=""
  local old_ifs entry dest_path source_path rest_rel
  shift
  for spec in "$@"; do
    prefix=${spec%%|*}
    rest=${spec#*|}
    repo_root=${rest%%|*}
    rest=${rest#*|}
    subdir=${rest%%|*}
    extras=${rest#*|}
    plen=${#prefix}
    case "$rel" in
      "$prefix"*) ;;
      *) continue ;;
    esac
    if [ "$plen" -ge "$best_len" ]; then
      best_len=$plen
      best_prefix=$prefix
      best_root=$repo_root
      best_subdir=$subdir
      best_extras=$extras
    fi
  done
  if [ "$best_len" -lt 0 ]; then
    RESOLVED_SOURCE=""
    return 1
  fi
  old_ifs=$IFS
  IFS=';'
  for entry in $best_extras; do
    if [ -z "$entry" ]; then
      continue
    fi
    dest_path=${entry%%=*}
    source_path=${entry#*=}
    if [ "$rel" = "$dest_path" ]; then
      IFS=$old_ifs
      RESOLVED_SOURCE="$best_root/$source_path"
      return 0
    fi
  done
  IFS=$old_ifs
  rest_rel=${rel#"$best_prefix"}
  if [ -n "$best_subdir" ]; then
    RESOLVED_SOURCE="$best_root/$best_subdir/$rest_rel"
  else
    RESOLVED_SOURCE="$best_root/$rest_rel"
  fi
  return 0
}

# ensure_upstream KEY REPO COMMIT SELECTOR... downloads the GitHub tarball of the pinned
# commit once per run, extracts the SELECTOR paths (repository-relative; "." is the whole
# repository) into the fresh temporary directory, and prints the extracted repository
# root. The tarball is deleted after extraction.
ensure_upstream() {
  local key=$1 repo=$2 commit=$3
  local root_file up_dir tgz url top paths root selector
  shift 3
  root_file="$TMP_ROOT/up/$key.root"
  if [ -f "$root_file" ]; then
    cat "$root_file"
    return 0
  fi
  up_dir="$TMP_ROOT/up/$key"
  mkdir -p "$up_dir"
  mkdir -p "$TMP_ROOT/dl"
  tgz="$TMP_ROOT/dl/$key.tar.gz"
  url="https://codeload.github.com/$repo/tar.gz/$commit"
  curl -fsSL --retry 3 --proto-redir '=https' -A "$USER_AGENT" -o "$tgz" "$url" || die "download failed: $url"
  top=$(tar -tzf "$tgz" | head -n 1 | cut -d/ -f1)
  case "$top" in
    ''|*..*|*/*) die "unexpected tarball layout for $repo@$commit" ;;
  esac
  paths=()
  for selector in "$@"; do
    if [ "$selector" = "." ]; then
      paths+=("$top/")
    else
      paths+=("$top/$selector")
    fi
  done
  tar -xzf "$tgz" -C "$up_dir" --exclude="Icon$(printf '\r')" "${paths[@]}" || die "tar extraction failed for $repo@$commit"
  rm -f "$tgz"
  root="$up_dir/$top"
  [ -d "$root" ] || die "extraction produced no $root for $repo@$commit"
  printf '%s' "$root" > "$root_file"
  printf '%s' "$root"
}

# sources_md NAME prints the SOURCES.md written into corpus/<name>/ (not in the manifest).
sources_md() {
  case "$1" in
    photoshop)
      printf '%s\n' \
        '# Photoshop oracle corpus' \
        '' \
        "The photoshop/ tree of https://github.com/storytold/photocraft-corpus at commit $PHOTOCRAFT_CORPUS_COMMIT, unmodified." \
        'MIT OR Apache-2.0, Copyright (c) 2026 ArtCraft Team and the PhotoCraft contributors' \
        '(see LICENSE-MIT, LICENSE-APACHE and NOTICE in this directory).' \
        'Fetched and SHA-256 verified by scripts/fetch-corpus.sh against scripts/corpus/photoshop.sha256.' \
        'Gitignored; never commit these files.'
      ;;
    psd-tools)
      printf '%s\n' \
        '# psd-tools test corpus' \
        '' \
        "The PSD/PSB files of https://github.com/psd-tools/psd-tools/tree/$PSD_TOOLS_COMMIT/tests/psd_files, unmodified." \
        'MIT licence, Copyright (c) 2019 Kota Yamaguchi (see LICENSE in this directory).' \
        'Fetched and SHA-256 verified by scripts/fetch-corpus.sh against scripts/corpus/psd-tools.sha256.' \
        'Gitignored; never commit these files.'
      ;;
    ag-psd)
      printf '%s\n' \
        '# ag-psd test corpus' \
        '' \
        "The PSD/PSB files of https://github.com/Agamnentzar/ag-psd/tree/$AG_PSD_COMMIT/test, unmodified." \
        'MIT licence, Copyright (c) 2016 Agamnentzar (see LICENSE in this directory).' \
        'Fetched and SHA-256 verified by scripts/fetch-corpus.sh against scripts/corpus/ag-psd.sha256.' \
        'Gitignored; never commit these files.'
      ;;
    psd)
      printf '%s\n' \
        '# PSD test corpus (mixed)' \
        '' \
        "Small PSD/PSB files selected from https://github.com/psd-tools/psd-tools/tree/$PSD_TOOLS_COMMIT/tests/psd_files" \
        '(psd-tools/, MIT, Copyright (c) 2019 Kota Yamaguchi) and' \
        "https://github.com/Agamnentzar/ag-psd/tree/$AG_PSD_COMMIT/test" \
        '(ag-psd/, MIT, Copyright (c) 2016 Agamnentzar), unmodified; licences next to them.' \
        'Selected by and SHA-256 verified against scripts/corpus/psd.sha256 by scripts/fetch-corpus.sh.' \
        'Gitignored; never commit these files.'
      ;;
    atn)
      printf '%s\n' \
        '# Photoshop Actions (.atn) corpus' \
        '' \
        'Action sets from public repositories, unmodified, each in its own folder with its licence:' \
        "sbaril/ (https://github.com/sbaril/Photoshop-Scripts/tree/$SBARIL_COMMIT/Actions, MIT)," \
        "bjango/ (https://github.com/bjango/Bjango-Actions/tree/$BJANGO_COMMIT, BSD)," \
        "bkwld/ (https://github.com/BKWLD/photoshop-actions/tree/$BKWLD_COMMIT, MIT)," \
        "atntools/ (https://github.com/mrijk/atntools/tree/$ATNTOOLS_COMMIT, MIT)," \
        "trimmer/ (https://github.com/damsmcfly/photoshop-cleaner-trimmer/tree/$TRIMMER_COMMIT, Unlicense)," \
        "alpha-utility/ (https://github.com/uclagamelab/AlphaUtilityAdditions/tree/$ALPHA_UTILITY_COMMIT, BSD-2-Clause)," \
        "gif-creator/ (https://github.com/overbyte/photoshop-gif-creator-script/tree/$GIF_CREATOR_COMMIT, MIT)." \
        'Fetched and SHA-256 verified by scripts/fetch-corpus.sh against scripts/corpus/atn.sha256.' \
        'Gitignored; never commit these files.'
      ;;
    *) die "unknown corpus: $1" ;;
  esac
}

# build_roots NAME downloads/extracts the pinned upstreams for NAME and fills ROOTS.
build_roots() {
  local name=$1 root pt ag r_sbaril r_bjango r_bkwld r_atntools r_trimmer r_alpha r_gif
  ROOTS=()
  case "$name" in
    photoshop)
      root=$(ensure_upstream photocraft-corpus "$PHOTOCRAFT_CORPUS_REPO" "$PHOTOCRAFT_CORPUS_COMMIT" photoshop NOTICE LICENSE-MIT LICENSE-APACHE README.md)
      ROOTS=("|$root|photoshop|NOTICE=NOTICE;LICENSE-MIT=LICENSE-MIT;LICENSE-APACHE=LICENSE-APACHE;README.md=README.md")
      ;;
    psd-tools)
      root=$(ensure_upstream psd-tools "$PSD_TOOLS_REPO" "$PSD_TOOLS_COMMIT" tests/psd_files LICENSE)
      ROOTS=("|$root|tests/psd_files|LICENSE=LICENSE")
      ;;
    ag-psd)
      root=$(ensure_upstream ag-psd "$AG_PSD_REPO" "$AG_PSD_COMMIT" test LICENSE)
      ROOTS=("|$root|test|LICENSE=LICENSE")
      ;;
    psd)
      pt=$(ensure_upstream psd-tools "$PSD_TOOLS_REPO" "$PSD_TOOLS_COMMIT" tests/psd_files LICENSE)
      ag=$(ensure_upstream ag-psd "$AG_PSD_REPO" "$AG_PSD_COMMIT" test LICENSE)
      ROOTS=(
        "psd-tools/|$pt|tests/psd_files|psd-tools/LICENSE=LICENSE"
        "ag-psd/|$ag|test|ag-psd/LICENSE=LICENSE"
      )
      ;;
    atn)
      r_sbaril=$(ensure_upstream atn-sbaril "$SBARIL_REPO" "$SBARIL_COMMIT" Actions LICENSE)
      r_bjango=$(ensure_upstream atn-bjango "$BJANGO_REPO" "$BJANGO_COMMIT" .)
      r_bkwld=$(ensure_upstream atn-bkwld "$BKWLD_REPO" "$BKWLD_COMMIT" .)
      r_atntools=$(ensure_upstream atn-atntools "$ATNTOOLS_REPO" "$ATNTOOLS_COMMIT" .)
      r_trimmer=$(ensure_upstream atn-trimmer "$TRIMMER_REPO" "$TRIMMER_COMMIT" .)
      r_alpha=$(ensure_upstream atn-alpha-utility "$ALPHA_UTILITY_REPO" "$ALPHA_UTILITY_COMMIT" .)
      r_gif=$(ensure_upstream atn-gif-creator "$GIF_CREATOR_REPO" "$GIF_CREATOR_COMMIT" .)
      ROOTS=(
        "sbaril/|$r_sbaril|Actions|sbaril/LICENSE=LICENSE"
        "bjango/|$r_bjango||bjango/License.md=Help/License.md"
        "bkwld/|$r_bkwld||bkwld/LICENSE=LICENSE"
        "atntools/|$r_atntools||atntools/LICENSE=LICENSE"
        "trimmer/|$r_trimmer||trimmer/LICENSE=LICENSE"
        "alpha-utility/|$r_alpha||alpha-utility/LICENSE=LICENSE"
        "gif-creator/|$r_gif||gif-creator/LICENSE=LICENSE"
      )
      ;;
    *) die "unknown corpus: $name" ;;
  esac
}

# write_updated_manifest OLD_MANIFEST NEW_FILE re-hashes every file listed in
# OLD_MANIFEST from the extracted upstreams (the file list is left unchanged).
write_updated_manifest() {
  local old_manifest=$1 new_file=$2
  local count=0 line got
  : > "$new_file"
  while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in
      ''|'#'*) continue ;;
    esac
    parse_manifest_line "$line" || die "invalid manifest line in $old_manifest: $line"
    if ! resolve_source "$M_REL" "${ROOTS[@]}"; then
      die "no upstream provides $M_REL"
    fi
    [ -f "$RESOLVED_SOURCE" ] || die "pinned upstream is missing $M_REL ($RESOLVED_SOURCE)"
    got=$(sha256_file "$RESOLVED_SOURCE")
    printf '%s  %s\n' "$got" "$M_REL" >> "$new_file"
    count=$((count + 1))
  done < "$old_manifest"
  [ "$count" -gt 0 ] || die "empty manifest $old_manifest"
  printf '  %s entries re-hashed\n' "$count"
}

# stage_listed NAME MANIFEST DEST: copies every manifest entry from the extracted
# upstreams into a fresh staging directory, verifying each SHA-256 before copying.
# Sets STAGE_DIR and the file count in STAGED_COUNT.
stage_listed() {
  local name=$1 manifest=$2 dest=$3
  local parent base count=0 line got
  parent=$(dirname "$dest")
  base=$(basename "$dest")
  mkdir -p "$parent"
  STAGE_DIR=$(mktemp -d "$parent/.$base.staging.XXXXXX")
  while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in
      ''|'#'*) continue ;;
    esac
    parse_manifest_line "$line" || die "$name: invalid manifest line: $line"
    if ! resolve_source "$M_REL" "${ROOTS[@]}"; then
      die "$name: no pinned upstream provides $M_REL"
    fi
    if [ ! -f "$RESOLVED_SOURCE" ]; then
      die "$name: $M_REL is missing from the pinned upstream ($RESOLVED_SOURCE)"
    fi
    got=$(sha256_file "$RESOLVED_SOURCE")
    if [ "$got" != "$M_HASH" ]; then
      die "$name: $M_REL: sha256 mismatch against $manifest (got $got, want $M_HASH)"
    fi
    mkdir -p "$STAGE_DIR/$(dirname "$M_REL")"
    cp "$RESOLVED_SOURCE" "$STAGE_DIR/$M_REL"
    count=$((count + 1))
  done < "$manifest"
  sources_md "$name" > "$STAGE_DIR/SOURCES.md"
  STAGED_COUNT=$count
}

# install_stage NAME STAGE DEST swaps the verified staging directory into DEST, keeping
# the previous copy until the replacement is in place.
install_stage() {
  local name=$1 stage=$2 dest=$3
  local parent base backup had_old=0
  parent=$(dirname "$dest")
  base=$(basename "$dest")
  backup="$parent/.$base.previous.$$"
  if [ -e "$dest" ]; then
    [ ! -e "$backup" ] || die "$name: backup path already exists: $backup"
    mv "$dest" "$backup" || die "$name: could not move the old corpus aside"
    had_old=1
  fi
  if mv "$stage" "$dest"; then
    if [ "$had_old" = 1 ]; then
      rm -rf "$backup"
    fi
  else
    if [ "$had_old" = 1 ]; then
      mv "$backup" "$dest" || true
    fi
    die "$name: could not install the verified corpus at $dest"
  fi
}

fetch_one() {
  local name=$1 dest manifest stage_manifest updated
  dest="$CORPUS_ROOT/$name"
  manifest="$MANIFEST_DIR/$name.sha256"
  [ -f "$manifest" ] || die "manifest not found: $manifest"
  if [ "$UPDATE" != 1 ] && manifest_verify "$name" "$dest" "$manifest" 1; then
    printf '%s: already verified at %s (skipped)\n' "$name" "$dest"
    return 0
  fi
  build_roots "$name"
  stage_manifest="$manifest"
  updated=""
  if [ "$UPDATE" = 1 ]; then
    updated="$TMP_ROOT/$name.sha256.new"
    write_updated_manifest "$manifest" "$updated"
    stage_manifest="$updated"
  fi
  stage_listed "$name" "$stage_manifest" "$dest"
  install_stage "$name" "$STAGE_DIR" "$dest"
  STAGE_DIR=""
  if [ "$UPDATE" = 1 ]; then
    cp "$updated" "$manifest"
    printf '%s: updated %s (%s entries)\n' "$name" "$manifest" "$STAGED_COUNT"
  fi
  printf '%s: verified %s files in %s\n' "$name" "$STAGED_COUNT" "$dest"
}

main() {
  CHECK=0
  UPDATE=0
  ALL=0
  SELECTED=0
  W_PHOTOSHOP=0
  W_PSD_TOOLS=0
  W_AG_PSD=0
  W_PSD=0
  W_ATN=0
  DEST_OVERRIDE=""

  while [ "$#" -gt 0 ]; do
    case "$1" in
      --help|-h)
        usage
        exit 0
        ;;
      --check)
        CHECK=1
        ;;
      --update-manifest)
        UPDATE=1
        ;;
      --all)
        ALL=1
        ;;
      --photoshop)
        W_PHOTOSHOP=1
        SELECTED=1
        ;;
      --psd-tools)
        W_PSD_TOOLS=1
        SELECTED=1
        ;;
      --ag-psd)
        W_AG_PSD=1
        SELECTED=1
        ;;
      --psd)
        W_PSD=1
        SELECTED=1
        ;;
      --atn)
        W_ATN=1
        SELECTED=1
        ;;
      --dest)
        [ "$#" -ge 2 ] || die "--dest needs a directory"
        DEST_OVERRIDE=$2
        shift
        ;;
      --dest=*)
        DEST_OVERRIDE=${1#--dest=}
        ;;
      *)
        die "unknown argument: $1 (try --help)"
        ;;
    esac
    shift
  done

  if [ "$CHECK" = 1 ] && [ "$UPDATE" = 1 ]; then
    die "--check and --update-manifest are mutually exclusive"
  fi
  if [ "$ALL" = 1 ] || [ "$SELECTED" = 0 ]; then
    W_PHOTOSHOP=1
    W_PSD_TOOLS=1
    W_AG_PSD=1
    W_PSD=1
    W_ATN=1
  fi

  if [ -n "$DEST_OVERRIDE" ]; then
    CORPUS_ROOT=$DEST_OVERRIDE
  elif [ -n "${CRAFT_PSD_CORPUS:-}" ]; then
    CORPUS_ROOT=$CRAFT_PSD_CORPUS
  else
    CORPUS_ROOT="$REPO_ROOT/corpus"
  fi

  NAMES=()
  [ "$W_PHOTOSHOP" = 1 ] && NAMES+=("photoshop")
  [ "$W_PSD_TOOLS" = 1 ] && NAMES+=("psd-tools")
  [ "$W_AG_PSD" = 1 ] && NAMES+=("ag-psd")
  [ "$W_PSD" = 1 ] && NAMES+=("psd")
  [ "$W_ATN" = 1 ] && NAMES+=("atn")
  [ "${#NAMES[@]}" -gt 0 ] || die "no corpus selected"

  if [ "$CHECK" = 1 ]; then
    local failures=0 checked=0 name manifest
    for name in "${NAMES[@]}"; do
      manifest="$MANIFEST_DIR/$name.sha256"
      [ -f "$manifest" ] || die "manifest not found: $manifest"
      checked=$((checked + 1))
      if ! manifest_verify "$name" "$CORPUS_ROOT/$name" "$manifest" 0; then
        failures=$((failures + 1))
      fi
    done
    if [ "$failures" -ne 0 ]; then
      printf 'check failed: %s of %s corpora missing or out of date (run scripts/fetch-corpus.sh)\n' "$failures" "$checked" >&2
      exit 1
    fi
    printf 'check passed: %s corpora match their manifests\n' "$checked"
    exit 0
  fi

  TMP_ROOT=$(mktemp -d "${TMPDIR:-/tmp}/eikopixel-psd-corpus.XXXXXX")
  trap cleanup EXIT INT TERM
  for name in "${NAMES[@]}"; do
    fetch_one "$name"
  done
  printf 'corpus ready at %s (run cargo test --features corpus)\n' "$CORPUS_ROOT"
}

main "$@"
