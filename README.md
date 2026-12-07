# AI-CliPick

A lightweight, native Rust + GTK4/Libadwaita launcher and CLI manager for Arch Linux that lets you pick and open **Claude Code**, **Antigravity (`agy`)**, **Hermes**, **OpenCode**, **Gemini CLI**, **Codex CLI**, **Aider**, or any custom AI terminal CLI.

## Features

- **Only shows what's installed** — automatically detects AI CLIs on your `PATH` (plus custom extra `PATH` directories in Settings) and hides missing ones unless toggled on.
- **Smart starting directory** — launching `ai-clipick` from a terminal opens every AI CLI in that directory; launching from your app menu/dock starts in your configured default path (defaults to `~/AI` if present), with quick folder switching on the main card or per-AI path overrides in Settings.
- **Steam-style Launch Options** — add any trailing flags (`--continue --model opus`) or `%command%` wrappers (`ENV_VAR=1 %command% --yolo`) per AI without brittle hardcoded flag lists.
- **Auto-detects your Arch terminal** — works out of the box with `ryoku-app`, `$TERMINAL`, `kitty`, `ghostty`, `alacritty`, `foot`, `wezterm`, `konsole`, `gnome-terminal`, and `xterm` (plus Kitty tab mode and custom command templates).
- **Follows wallpaper colors** — automatically picks up `matugen`, `pywal`, or desktop `colors.json` palettes, or falls back cleanly to your system GTK/Adwaita theme.
- **4-tab Settings, In-App Updater & CLI** — reorder/hide/add AIs, configure global environment variables, update/reinstall cleanly from GitHub inside Settings (or `ai-clipick update`), and manage sessions from the CLI.

## Install on Arch Linux

Single command line (installs build dependencies with `pacman` if needed, builds from source, and installs to `~/.local` with no root required for the app itself):

```bash
curl -fsSL https://raw.githubusercontent.com/CratusGod/AI-CliPick/main/install.sh | bash
```

Re-run the same command anytime to update.

Optional installer flags:

```bash
# Clean up the temporary source checkout after building
curl -fsSL https://raw.githubusercontent.com/CratusGod/AI-CliPick/main/install.sh | bash -s -- --clean

# Install a specific branch or tag
curl -fsSL https://raw.githubusercontent.com/CratusGod/AI-CliPick/main/install.sh | bash -s -- --ref main

# Uninstall binary, icon, and desktop entry (keeps ~/.config/ai-clipick)
curl -fsSL https://raw.githubusercontent.com/CratusGod/AI-CliPick/main/install.sh | bash -s -- --uninstall
```

Or build manually from a clone:

```bash
git clone https://github.com/CratusGod/AI-CliPick.git
cd AI-CliPick
./install.sh
```

## CLI Usage

```bash
ai-clipick                  # Open the launcher window (inherits current directory)
ai-clipick --dir ~/Projects # Open the launcher targeting a specific directory
ai-clipick list             # List installed AI CLIs (--all for missing/hidden, --json)
ai-clipick run claude       # Launch Claude Code directly (--dry-run to preview)
ai-clipick add my-ai --name "My AI" --cmd my-cli --launch-options "--continue"
ai-clipick remove my-ai
ai-clipick update           # Check/reinstall latest release from GitHub (--check, --dry-run)
ai-clipick config path      # Print ~/.config/ai-clipick/config.json
```

Keyboard shortcuts inside the app: `1`–`9` launch directly, `Ctrl+,` opens Settings, and `Esc` closes the window.
