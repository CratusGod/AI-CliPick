#!/usr/bin/env bash
# Installs or updates AI-CliPick on Arch Linux in one command:
#   curl -fsSL https://raw.githubusercontent.com/CratusGod/AI-CliPick/main/install.sh | bash
#
# Options:
#   --ref <ref>      Branch, tag, or commit to build (default: main)
#   --clean          Remove the source checkout after installing (remote mode only)
#   --uninstall      Remove installed binary, icon, and desktop entry (keeps config)
set -euo pipefail

REPO_URL="${AI_CLIPICK_SRC:-https://github.com/CratusGod/AI-CliPick.git}"
REF="${AI_CLIPICK_REF:-main}"
CLEAN=0
UNINSTALL=0

while (($#)); do
  case "$1" in
    --ref)
      REF="${2:-}"
      [ -n "$REF" ] || { echo "error: --ref requires a value" >&2; exit 2; }
      shift 2
      ;;
    --clean)
      CLEAN=1
      shift
      ;;
    --uninstall)
      UNINSTALL=1
      shift
      ;;
    -h|--help)
      cat <<'EOF'
Installs or updates AI-CliPick on Arch Linux in one command:
  curl -fsSL https://raw.githubusercontent.com/CratusGod/AI-CliPick/main/install.sh | bash

Options:
  --ref <ref>      Branch, tag, or commit to build (default: main)
  --clean          Remove the source checkout after installing (remote mode only)
  --uninstall      Remove installed binary, icon, and desktop entry (keeps config)
EOF
      exit 0
      ;;
    *)
      echo "error: unknown option: $1" >&2
      exit 2
      ;;
  esac
done

say() { printf '\033[1;34m==>\033[0m %s\n' "$*"; }
has_tty() { [[ -t 0 ]] || { : </dev/tty; } 2>/dev/null; }
interactive() {
  if [[ -t 0 ]]; then
    "$@"
  elif has_tty; then
    "$@" </dev/tty
  else
    "$@" --noconfirm
  fi
}

BIN_DST="$HOME/.local/bin/ai-clipick"
ICON_DST="$HOME/.local/share/icons/hicolor/scalable/apps/ai-clipick.svg"
DESKTOP_DST="$HOME/.local/share/applications/ai-clipick.desktop"
SRC_CACHE="${XDG_DATA_HOME:-$HOME/.local/share}/cratusgod/AI-CliPick"

if ((UNINSTALL)); then
  say "Removing AI-CliPick..."
  rm -f "$BIN_DST" "$ICON_DST" "$DESKTOP_DST"
  rm -rf "$SRC_CACHE"
  command -v gtk4-update-icon-cache >/dev/null 2>&1 && gtk4-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" || true
  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$HOME/.local/share/applications" || true
  say "Uninstalled AI-CliPick (kept ~/.config/ai-clipick)."
  exit 0
fi

# Detect whether running inside a local source checkout or piped via curl | bash.
SCRIPT_SOURCE="${BASH_SOURCE[0]:-}"
SCRIPT_DIR=""
if [[ -n "$SCRIPT_SOURCE" && -f "$SCRIPT_SOURCE" ]]; then
  SCRIPT_DIR="$(cd "$(dirname "$SCRIPT_SOURCE")" && pwd)"
fi

if [[ -n "$SCRIPT_DIR" && -f "$SCRIPT_DIR/Cargo.toml" && -f "$SCRIPT_DIR/assets/ai-clipick.desktop" ]]; then
  SRC_DIR="$SCRIPT_DIR"
  LOCAL_MODE=1
else
  SRC_DIR="$SRC_CACHE"
  LOCAL_MODE=0
fi

# Check Arch Linux dependencies if pacman is present.
if command -v pacman >/dev/null 2>&1; then
  DEPS=(git rust base-devel gtk4 libadwaita)
  mapfile -t missing < <(pacman -T "${DEPS[@]}" || true)
  if ((${#missing[@]})); then
    say "Installing missing dependencies: ${missing[*]}"
    interactive sudo pacman -S --needed "${missing[@]}"
  fi
fi

if ((!LOCAL_MODE)); then
  mkdir -p "$(dirname "$SRC_DIR")"
  if [[ -d "$SRC_DIR/.git" ]]; then
    say "Updating source checkout ($REF)..."
    git -C "$SRC_DIR" fetch --tags --prune origin
    git -C "$SRC_DIR" checkout -f "$REF"
    git -C "$SRC_DIR" reset --hard "origin/$REF" 2>/dev/null || git -C "$SRC_DIR" checkout -f "$REF"
  else
    say "Cloning $REPO_URL..."
    git clone --branch "$REF" "$REPO_URL" "$SRC_DIR"
  fi
fi

say "Building ai-clipick (release)..."
cd "$SRC_DIR"
cargo build --release
TARGET_DIR="$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
TARGET_DIR="${TARGET_DIR:-$SRC_DIR/target}"

mkdir -p "$HOME/.local/bin" \
         "$HOME/.local/share/applications" \
         "$HOME/.local/share/icons/hicolor/scalable/apps"

install -m 755 "$TARGET_DIR/release/ai-clipick" "$BIN_DST"
install -m 644 "$SRC_DIR/assets/ai-clipick.svg" "$ICON_DST"
sed "s|@BIN@|$BIN_DST|g" "$SRC_DIR/assets/ai-clipick.desktop" > "$DESKTOP_DST"
chmod 644 "$DESKTOP_DST"

if command -v gtk4-update-icon-cache >/dev/null 2>&1; then
  gtk4-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$HOME/.local/share/applications" || true
fi

if ((CLEAN && !LOCAL_MODE)); then
  say "Cleaning source cache..."
  rm -rf "$SRC_DIR"
fi

say "Installed AI-CliPick to $BIN_DST"
