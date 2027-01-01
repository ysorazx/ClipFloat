<div align="center">

<img src="https://media.giphy.com/media/GeimqsH0TLDt4tScGw/giphy.gif" width="150" alt="Cat Vibing" />

# ClipFloat

### A Pure-Rust Liquid-Graphite Floating Clipboard & Expression Panel for Linux

**100% Pure Rust (`v4.0.0`) · Zero `sudo` · Zero Python · Zero GNOME extensions · `< 1 ms` Rust socket wakeup · X11 + Wayland · One-click HTTPS updates (no SSH)**

[![Platform](https://img.shields.io/badge/Platform-Linux%20(X11%20%2B%20Wayland)-2b2b2b?style=for-the-badge&logo=linux&logoColor=6ACCFB)](https://github.com/ysorazx/ClipFloat)
[![Rust](https://img.shields.io/badge/Rust-1.75%2B%20Native-2b2b2b?style=for-the-badge&logo=rust&logoColor=6ACCFB)](https://www.rust-lang.org/)
[![UI](https://img.shields.io/badge/UI-GTK3%20%2B%20Cairo%20Glass-2b2b2b?style=for-the-badge&logoColor=6ACCFB)](src/ui_popup.rs)
[![Rust Trigger](https://img.shields.io/badge/IPC%20Trigger-Rust%20%3C1ms-2b2b2b?style=for-the-badge&logoColor=6ACCFB)](src/bin/clipfloat_trigger.rs)
[![Zero Sudo](https://img.shields.io/badge/Install-100%25%20User--Space-2b2b2b?style=for-the-badge&logoColor=6CCB5F)](#how-to-install--run-clone-anywhere--no-sudo)
[![Auto Update](https://img.shields.io/badge/Updates-Zero--SSH%20HTTPS-2b2b2b?style=for-the-badge&logoColor=6ACCFB)](#3-updating-clipfloat-no-ssh-or-git-needed)
[![License](https://img.shields.io/badge/License-MIT-2b2b2b?style=for-the-badge)](LICENSE)

<br/>

> *"All GNOME extensions are locked down on this school machine and I have no `sudo`… fine, I'll build my own Windows 11 `Win+V` in pure Rust — with Liquid Graphite glass, instant dump-everything, FIFO paste queue, keyless GIF search, full-color emojis, and kaomojis."*

</div>

---

> [!CAUTION]
> ## LEGAL DISCLAIMER, NO WARRANTY & LIMITATION OF LIABILITY — READ BEFORE USE
>
> **This project is open-source software licensed strictly under the [MIT License](LICENSE). Please read the full [LICENSE](LICENSE) file before downloading, installing, running, modifying, or distributing this software.**
>
> 1. **PROVIDED "AS IS" — NO GUARANTEE OF ANY KIND:** ClipFloat is provided strictly **"AS IS"**, **WITHOUT WARRANTY, GUARANTEE, OR CONDITION OF ANY KIND**, whether express, implied, or statutory — including, without limitation, any implied warranties of merchantability, fitness for a particular purpose, non-infringement, security, data integrity, or compatibility with your OS, display server, or applications.
> 2. **100% USER RESPONSIBILITY:** By downloading, installing, running, or modifying ClipFloat, **you assume full and sole responsibility and all risk** for how it is used and for any outcome resulting from its operation — including, without limitation, accidental pasting of clipboard contents or sensitive data into chats/terminals/browsers, data loss, storage usage, hotkey conflicts, desktop behavior, or compliance with any school, university, employer, or system-administrator policies.
> 3. **ZERO LIABILITY:** In no event shall the author(s), maintainer(s), or contributor(s) be held liable or responsible in any way, under any legal theory (contract, tort, negligence, strict liability, or otherwise), for **any direct, indirect, incidental, special, exemplary, punitive, or consequential damages, losses, claims, or liabilities of any sort or kind** arising out of or in connection with this software or the use or inability to use it.
> 4. **ACCEPTANCE:** Using this software means you have read and agreed to the terms of the [MIT License](LICENSE) and this disclaimer. **If you do not agree, do not install or use ClipFloat.**

---

## Table of Contents

1. [Legal Disclaimer (MIT License)](#legal-disclaimer-no-warranty--limitation-of-liability--read-before-use)
2. [Why ClipFloat Exists](#why-clipfloat-exists)
3. [Visual Showcase (Liquid Graphite Glass — Rust v4.0.0)](#visual-showcase-liquid-graphite-glass--rust-v400)
4. [How to Install & Run (Clone Anywhere — No `sudo`)](#how-to-install--run-clone-anywhere--no-sudo)
5. [Default Shortcuts (Quick Start)](#default-shortcuts-quick-start)
6. [Useful Stuff to Know](#useful-stuff-to-know)
7. [Complete Feature Breakdown](#complete-feature-breakdown)
8. [System Architecture (Mermaid Maps)](#system-architecture-mermaid-maps)
   - [High-Level Process & Hardened IPC Topology](#1-high-level-process--hardened-ipc-topology)
   - [Clipboard Capture, Media-Viewer Imaging & Privacy Pipeline](#2-clipboard-capture-media-viewer-imaging--privacy-pipeline)
   - [Low-Level Auto-Paste & Global Instant Dump Choreography](#3-low-level-auto-paste--global-instant-dump-choreography)
   - [Data Model & Backward-Compatible Persistence Schema](#4-data-model--backward-compatible-persistence-schema)
   - [Pure-Rust Crate & Module Dependency Map](#5-pure-rust-crate--module-dependency-map)
9. [Low-Level Engineering Deep Dive](#low-level-engineering-deep-dive)
10. [Libraries & Tech Stack Explained](#libraries--tech-stack-explained)
11. [Repository Structure](#repository-structure)
12. [All Keyboard Shortcuts & Controls](#all-keyboard-shortcuts--controls)
13. [CLI Reference](#cli-reference)
14. [Configuration Reference (`config.json`)](#configuration-reference-configjson)
15. [Running Tests & Development](#running-tests--development)
16. [Troubleshooting & Uninstall](#troubleshooting--uninstall)

---

## Why ClipFloat Exists

<p align="right">
  <img src="https://media.giphy.com/media/QMHoU66sBXqqLqYvGO/200w.gif" width="155" align="right" alt="This Is Fine" />
</p>

On locked-down Linux workstations (like 42 / 1337 school clusters, university labs, or corporate Ubuntu desktops):

- **GNOME Extensions are locked down via `dconf`** (`disable-user-extensions = true`) → Pano, Clipboard Indicator, and Blur my Shell won't load.
- **No `sudo` access** → you can't `apt install` system daemons, `xdotool`, or system emoji fonts.
- **Closing an X11 app wipes the clipboard** → copy a link, close the browser tab/window, press `Ctrl+V`, and *nothing pastes*.
- **No color emoji font installed** → Unicode emojis render as empty `▯` tofu rectangles.
- **Copying 10 snippets and pasting them one-by-one into Discord, docs, or a terminal is painful.**

**ClipFloat v4.0.0** solves all of those completely in **user space (`~/.local/bin/`)** as **two self-contained native Rust binaries** (`clipfloat` + `clipfloat-trigger`) — with bundled **Inter** & **JetBrains Mono** fonts, embedded datasets, zero Python runtime, and full backward compatibility with existing `history.db` and `config.json`.

---

## Visual Showcase (Liquid Graphite Glass — Rust v4.0.0)

<div align="center">

| Clipboard & Paste Queue (`Ctrl+1`) | Full-Color Emoji (`Ctrl+2`) | Modern Keyless GIFs (`Ctrl+3`) |
| :---: | :---: | :---: |
| <img src="docs/screenshots/clipboard.png" width="265" alt="Clipboard Tab" /> | <img src="docs/screenshots/emoji.png" width="265" alt="Emoji Tab" /> | <img src="docs/screenshots/gif.png" width="265" alt="GIF Tab" /> |

| Kaomoji & ASCII Art (`Ctrl+4`) | Symbols (`Ctrl+5`) | Dump Everything (`Ctrl+D`) |
| :---: | :---: | :---: |
| <img src="docs/screenshots/kaomoji.png" width="265" alt="Kaomoji Tab" /> | <img src="docs/screenshots/symbols.png" width="265" alt="Symbols Tab" /> | <img src="docs/screenshots/dump.png" width="265" alt="Dump Drawer" /> |

| Inline Settings & Limits (`Ctrl+,`) | Syntax-Highlighted Editor | Lightbox & Privacy Shield |
| :---: | :---: | :---: |
| <img src="docs/screenshots/settings.png" width="265" alt="Settings Drawer" /> | <img src="docs/screenshots/edit.png" width="265" alt="Edit Snippet Drawer" /> | <img src="docs/screenshots/privacy_curtain.png" width="265" alt="Privacy Curtain" /> |

</div>

---

## How to Install & Run (Single-File Download or Build From Source — No `sudo`)

<img src="https://media.giphy.com/media/JIX9t2j0ZTN9S/200w.gif" width="130" align="right" alt="Hacker Cat Typing" />

### 1. Fastest Way: Single-File Standalone Download (Zero Rust / Git / Scripts)

Download the single self-installing Linux binary from **GitHub Releases** and run it — no Cargo, Rust, Python, scripts, or `sudo` needed:

```bash
curl -fL https://github.com/ysorazx/ClipFloat/releases/download/latest/ClipFloat-linux-x86_64 -o ClipFloat
chmod +x ClipFloat
./ClipFloat
```

Running it opens the **Liquid-Graphite Setup Popup**:
1. Click **Start Installation** — automatically stops & wipes any older installation, creates hidden **`~/.ClipFloat/`** (binaries, history, config, caches & logs), creates clean `~/.local/bin/` symlinks, writes login autostart, registers **`Super + V`** & **`Super + Alt + V`**, and launches the background daemon.
2. When the **ClipFloat is Ready!** screen appears, press **`Super (Win) + V`** (or click the **`Super (Win) + V`** button) — ClipFloat pops right up at your cursor and the installer automatically closes! Or click **`OK`** to finish right away.
3. You can safely delete the downloaded `ClipFloat` file afterward. *(Prefer terminal-only install? Run `./ClipFloat --install`.)*

### 2. Build From Source (Clone Anywhere)

Clone into **any directory** (`/tmp`, `~`, `/goinfre`, wherever) and run `./install.sh` — **and boom**:

```bash
git clone https://github.com/ysorazx/ClipFloat.git
cd ClipFloat
./install.sh
```

What `./install.sh` automatically does (100% user-space, zero `sudo`, protects `$HOME` disk quota):
1. Builds both optimized Rust release binaries (**`clipfloat`** with embedded **`clipfloat-trigger`**) inside `/tmp/clipfloat-build-$UID` using pinned `Cargo.lock` (`rustc 1.75+` compatible, zero `$HOME` build bloat!).
2. Detects & kills any older ClipFloat process (including legacy Python v1/v2/v3 installs), wipes old artifacts cleanly, and installs into hidden **`~/.ClipFloat/bin/`** with symlinks in **`~/.local/bin/`** (pass `--keep-data` to migrate existing `history.db`, blobs & `config.json`).
3. Writes `~/.ClipFloat/.version.json` for zero-SSH HTTPS update tracking.
4. Writes `~/.config/autostart/clipfloat.desktop` so the daemon launches automatically on login.
5. Auto-detects your desktop environment (**GNOME, Cinnamon, XFCE, MATE**) and registers both global shortcuts cleanly (preserving all your existing shortcuts), or prints exact bindings for **KDE, Hyprland, Sway, i3, bspwm**.
6. Starts the pure-Rust background daemon immediately — press **`Super + V`** right away!

*(You can safely delete the cloned `ClipFloat/` folder after `./install.sh` finishes — everything lives cleanly inside hidden `~/.ClipFloat/`!)*

### 3. How to Run & Control Manually

```bash
clipfloat --status        # Check live daemon PID, total/unpinned/pinned counts & limit
clipfloat --start         # Start the background daemon cleanly detached
clipfloat --stop          # Stop the background daemon gracefully
clipfloat --restart       # Restart the background daemon cleanly
clipfloat --toggle        # Open/close the popup at your current mouse position
clipfloat --quick-dump    # Instantly dump & paste all history (or pop next FIFO Paste Queue item)
clipfloat --paste-next    # Pop & paste next item in FIFO Paste Queue
clipfloat --check-update  # Check GitHub over HTTPS for a newer build
clipfloat --update        # Self-update over HTTPS & restart (no SSH, git, or Cargo needed!)
clipfloat --install-gui   # Re-open the guided Liquid-Graphite setup popup
clipfloat --uninstall     # Stop daemon and completely remove ~/.ClipFloat & hotkeys
```

### 4. Updating ClipFloat (No SSH, Git, or Cargo Needed)

- **Inside the app:** ClipFloat **automatically checks for updates immediately on startup and every 4 hours** over public HTTPS (GitHub REST API + zero-rate-limit Atom fallback), downloads the **SHA-256 verified prebuilt standalone binary** directly from GitHub Releases (falling back to source build if needed), and keeps itself up to date automatically (**Auto-update is ON by default**; toggle anytime in **Settings (`⚙`) → App Updates**).
- **From any terminal:** Run `clipfloat --update`.

### 5. Installer & Build Flags

| Command / Flag | Effect |
| :--- | :--- |
| `./ClipFloat` | Launch the guided Liquid-Graphite self-installer popup (single-file download) |
| `./ClipFloat --install` | Headless CLI self-install into hidden `~/.ClipFloat/` (`--keep-data`, `--no-start`) |
| `./install.sh` | Build in `/tmp` & install fresh into hidden `~/.ClipFloat/` |
| `./install.sh --keep-data` | Preserve/migrate existing `history.db`, blobs & `config.json` into `~/.ClipFloat/` |
| `./install.sh --no-start` | Install without starting the daemon yet |
| `./install.sh --offline` | Compile offline using locally cached Cargo crates |
| `./scripts/build-release.sh` | Build standalone single-file `dist/ClipFloat-linux-x86_64` + `.sha256` |

> **KDE / Hyprland / Sway / i3 / Awesome / bspwm:** Bind these two commands:
> - **Open popup:** `~/.ClipFloat/bin/clipfloat-trigger toggle`
> - **Instant Dump All:** `~/.ClipFloat/bin/clipfloat-trigger quick-dump`

---

## Default Shortcuts (Quick Start)

| Default Shortcut | Where It Works | What It Does |
| :--- | :--- | :--- |
| **`Super + V`** *(Win + V)* | **Global (anywhere)** | Summons / closes ClipFloat right at your mouse cursor |
| **`Super + Alt + V`** *(Win + Alt + V)* | **Global (anywhere)** | **Instant Dump Everything** — merges & pastes your history directly into Discord, terminal, browser, or any focused app **without opening the popup** (or pops next item when **FIFO Paste Queue** is active!) |
| **`Ctrl + 1` – `Ctrl + 5`** | Inside popup | Switch master tabs: `1` Clipboard · `2` Emoji · `3` GIF · `4` Kaomoji · `5` Symbols |
| **`Enter`** / **Click** | Inside popup | Auto-pastes selected clipboard item **or** inserts highlighted Emoji / GIF / Kaomoji / Symbol (`Shift+Enter` copies clipboard item without pasting; arrows navigate tiles!) |
| **`1` – `9`** | Inside popup *(empty search)* | Instant-pastes the top 9 clipboard items |
| **`Ctrl + D`** | Inside popup | Opens **Dump Everything** drawer (scope, order, separator, Copy All, Queue 1×1, Export) |
| **`Ctrl + ,`** | Inside popup | Opens **Settings** (limits, hotkeys, opacity, privacy shield, GIF API, updates) |
| **`Esc`** | Inside popup | Closes drawer → clears search → clears selection → dismisses popup |

---

## Useful Stuff to Know

- **100% Pure Rust, Ultra-Low Footprint:** Zero Python interpreter, zero 140 MB `.venv`. All 6 Inter & JetBrains Mono static TTFs, all 33 vector SVG icons, and all 1,050+ curated emojis/kaomojis/symbols/starter GIFs are embedded directly inside the `~6.8 MB` release binary!
- **SSH Git URL & Media-Viewer Image Capture:**
  - Copying SSH Git URLs like `git@github.com:Praxis1337/Sauron.git` or `ssh://git@gitlab.com/org/repo.git` from browsers or terminals is cleanly classified as a clickable **LINK** card (exempted from high-entropy secret filtering, with **Open in browser** automatically converting to `https://github.com/Praxis1337/Sauron`).
  - Copying an image from inside Linux media viewers (**Eye of GNOME `eog`, Loupe, Gwenview, Ristretto, Feh, Viewnior, GIMP**, etc.) automatically decodes, EXIF-rotates, and stores it as a rich **IMAGE** card (auto-downscaling oversized 4K photos smoothly to fit your `max_item_size_mb` cap), while copying files in Nautilus/Dolphin stays a real **FILE** item!
- **Pin-on-Top Smooth Privacy Curtain:** Click the top-right **Pin on Top** icon to keep ClipFloat floating above your windows — whenever your mouse leaves the window, a frosted Liquid Graphite **Privacy Shield** curtain smoothly fades over the clipboard contents (`180ms OutCubic`) and fades back out (`140ms`) the instant you hover or click!
- **Passwords & Privacy Shield:** KeePassXC, 1Password, Bitwarden, Enpass, `gnome-keyring`, password MIME hints (`x-kde-passwordManagerHint`), browser password vaults (`about:logins`, Chrome Password Manager), JWTs, AWS/GitHub/Slack/OpenAI tokens, and PEM private keys are **never saved to history** — while immediate `Ctrl+V` paste still works! Optional **Anti-Screenshot Shield**, **Inactivity Auto-Clear**, and **Clear on Screen Lock** (`dbus-monitor`) are built right into Settings.
- **Smart Terminal Pasting:** Terminals (`terminator`, `gnome-terminal`, `kitty`, `alacritty`, `wezterm`, `konsole`, `tilix`, `xterm`, etc.) automatically receive **`Ctrl+Shift+V`**, while Discord, browsers, and editors receive **`Ctrl+V`** — waiting cleanly for held global hotkey modifiers to lift before firing!
- **Where Your Data Lives (100% compatible with v3.x):**
  - Binaries: `~/.local/bin/clipfloat` & `~/.local/bin/clipfloat-trigger`
  - History DB & image blobs: `~/.local/share/clipfloat/history.db` & `blobs/`
  - Settings: `~/.local/share/clipfloat/config.json`
  - Daemon log: `~/.local/share/clipfloat/daemon.log` (auto-rotated at 512 KB)
  - Login autostart: `~/.config/autostart/clipfloat.desktop`

---

## Complete Feature Breakdown

| Category | What ClipFloat v4.0.0 Does |
| :--- | :--- |
| **Liquid Graphite Glass UI** | True ARGB transparent frameless GTK3+Cairo shell with soft drop shadow, concentric outward-fading feathered bezel halos, top-left silver-white studio radial bloom, `#454646` dividers, `#858484` search rim, `#484848` sub-filter pills, smooth scroll-edge fade overlays, static-left hover glide animation, and bundled **Inter** + **JetBrains Mono** typography. |
| **5 Master Tabs** | **Clipboard** (`Ctrl+1`), **Emoji** (`Ctrl+2`), **GIF** (`Ctrl+3`), **Kaomoji / ASCII** (`Ctrl+4`), **Symbols** (`Ctrl+5`) — unified live search + keyboard arrow/Enter navigation across every tab. |
| **Smart Content Cards & Aliases** | Classifies **Code**, **Images** (screenshots, browser images & media viewers with 4K auto-downscaling), **Real Files** (re-hydrates `text/uri-list` + `x-special/gnome-copied-files`), **Links** (HTTP/HTTPS + SSH Git URLs), **Colors** (circular glass swatch), and **Text** — paginated 30-by-30. Right-click to **Set Alias / Label** or **Transform & Paste** (10 transforms: single-line, trim, Pretty/Minify JSON, URL/Base64 encode/decode, UPPER/lower). |
| **History & Pin Limits (Windows Order)** | Configurable **History Limit** (`5`–`10000` or `∞`) and **Pin Limit** (default `15`, `1`–`500` or `∞`) with non-destructive release-commit slider drag. Strict **Windows 11 chronological order**: newest copies ALWAYS land at the very top (even above pinned items). |
| **Dump All + FIFO Paste Queue** | **`Win + Alt + V`** merges & pastes everywhere without opening the popup. **`Queue 1×1`** loads items into a FIFO queue so each `Win + Alt + V` pastes the next item one field at a time! |
| **Privacy & Anti-Screenshot Shield** | Blocks password managers, browser vaults, JWTs & API keys; Pin-on-Top smooth frosted **Privacy Curtain**; 70ms PrintScreen & capture-tool detector; optional **Inactivity Auto-Clear** & **Clear on Screen Lock** (`dbus-monitor`). |
| **736 Emojis, 194 ASCII Arts & Keyless GIFs** | 736 full-color Twemoji PNGs (11 categories, 96-by-96 pagination, 256-entry LRU cache), 194 searchable Kaomojis & multi-line ASCII arts, 121 symbols, and keyless infinite-scroll GIF search with **50 MB LRU disk cache** + **viewport-only animation** (zero leaked FDs). |
| **Hardened Zero-SSH HTTPS Updates** | Automatic reboot + 4h checks (REST API + Atom feed fallback), Settings cyan dot badge, optional Auto-Update toggle, strict tar extraction hardening, atomic binary swap. |

---

## System Architecture (Mermaid Maps)

<div align="center">
  <img src="https://media.giphy.com/media/xT0xeJpnrWC4XWblEk/200w.gif" width="160" alt="Mind Blown" />
</div>

### 1. High-Level Process & Hardened IPC Topology

```mermaid
flowchart LR
    subgraph UserInput["Global Hotkeys (GNOME / Cinnamon / XFCE / MATE / WM)"]
        HK1["Super + V (Toggle Popup)"]
        HK2["Super + Alt + V (Instant Dump / Queue Next)"]
    end

    subgraph FastTrigger["Pure-Rust Trigger (~440 KB, sub-1ms)"]
        TRIG["clipfloat-trigger (AF_UNIX client)"]
    end

    subgraph Daemon["ClipFloat Native Rust Daemon (GTK3 + Cairo + X11)"]
        IPC["Single-Thread poll() Unix Server (0600, 1.5s guard, 4KB cap)"]
        CORE["ClipFloatDaemon Coordinator"]
        WATCH["GTK Clipboard owner-change + 900ms X11 Watchdog"]
        X11["X11Bridge (dlopen libX11 + libXtst + Wayland fallback)"]
        MEDIA["MediaLoader (6-Worker Pool + 50MB LRU Cache)"]
        POPUP["ClipFloatPopup (Liquid Graphite Glass UI + Privacy Curtain)"]
        TOAST["CursorToast (Non-Focus-Stealing ARGB Pill)"]
        TRAY["AppIndicator3 Tray (dlopen libayatana-appindicator3)"]
    end

    subgraph Storage["User-Space Persistence (~/.local/share/clipfloat)"]
        DB["SQLite3 WAL (history.db via rusqlite)"]
        BLOBS["Image Blobs (blobs/*.png)"]
        CFG["Atomic JSON (config.json)"]
        CACHE["Disk Caches (emoji_cache + 50MB LRU gif_cache)"]
    end

    HK1 -->|"exec toggle"| TRIG
    HK2 -->|"exec quick-dump"| TRIG
    TRIG -->|"Unix Socket IPC"| IPC
    IPC -->|"mpsc channel"| CORE
    WATCH --> CORE
    CORE <--> X11
    CORE <--> DB
    DB --- BLOBS
    CORE <--> CFG
    CORE --> POPUP
    CORE --> TOAST
    CORE --> TRAY
    POPUP <--> MEDIA
    MEDIA <--> CACHE
```

---

### 2. Clipboard Capture, Media-Viewer Imaging & Privacy Pipeline

```mermaid
flowchart TD
    EV["GTK Clipboard owner-change"] --> SUP{"Self-Paste Echo Window?"}
    SUP -->|"Yes (250ms / 1.25s SHA-256 guard)"| DROP1["Ignore (Prevent Self-Loop)"]
    SUP -->|"No"| DEB["55 ms Debounce Timer"]
    DEB --> PAUSE{"Capture Paused?"}
    PAUSE -->|"Yes"| DROP2["Skip"]
    PAUSE -->|"No"| SRC["Resolve Owner WM_CLASS + Title via X11 Tree & /proc/pid/comm"]
    SRC --> PRIV{"Password MIME, Vault Title, Ignored App or Secret Token?"}
    PRIV -->|"Yes (KeePassXC / JWT / Browser Vault)"| DROP3["Skip Saving (Immediate Ctrl+V Still Works!)"]
    PRIV -->|"No"| EMPTY{"Clipboard Empty (Source App Closed)?"}
    EMPTY -->|"Yes + Persistence ON"| REASSERT["140ms Grace -> Re-Assert Latest Cached Item"]
    EMPTY -->|"No"| IMGCHK{"Screenshot, Browser Copy Image, or Media Viewer?"}
    IMGCHK -->|"Yes"| IMG["Decode + EXIF Auto-Rotate + Adaptive 4K Downscale -> blobs/hash.png"]
    IMGCHK -->|"No (File URIs)"| FILE["Store as type='file'"]
    IMGCHK -->|"No (Text)"| CLS["Classifier: color / url (incl. SSH Git) / code / text"]
    IMG --> DEDUP["SHA-256 Dedup (Strict Windows Chronological Top Insert)"]
    FILE --> DEDUP
    CLS --> DEDUP
    DEDUP --> SQL["Commit to SQLite3 (WAL + busy_timeout=5000)"]
    SQL --> PRUNE["Enforce max_history & max_pinned + Image Cache Quota + Orphan Cleanup"]
    PRUNE --> UI["Refresh Popup Live if Open"]
```

---

### 3. Low-Level Auto-Paste & Global Instant Dump Choreography

```mermaid
sequenceDiagram
    participant User as User (in Discord or Terminator)
    participant WM as GNOME / X11 Server
    participant Trig as clipfloat-trigger (Rust, sub-1ms)
    participant Daemon as ClipFloatDaemon
    participant X11 as X11Bridge (libX11 + libXtst)

    User->>WM: Press Super + Alt + V
    WM->>Trig: Spawn clipfloat-trigger quick-dump
    Trig->>Daemon: Send "quick-dump" over /run/user/UID/clipfloat.sock
    Daemon-->>Trig: Reply "OK" (exits in under 1 ms)

    Daemon->>X11: XGetWindowProperty(_NET_ACTIVE_WINDOW)
    X11-->>Daemon: prev_win_id + WM_CLASS (e.g. "terminator" or "discord")
    Daemon->>Daemon: Pop Paste Queue OR merge text items (order + separator)
    Daemon->>WM: gtk::Clipboard::set_text(payload) + 250ms echo guard
    Daemon->>X11: Poll XQueryKeymap() until Super/Alt/Ctrl/Shift/V lift (+35ms settle)
    Daemon->>X11: XSendEvent(_NET_ACTIVE_WINDOW -> prev_win_id)

    alt Active window is a Terminal (Terminator, Kitty, Alacritty, GNOME Terminal...)
        X11->>WM: XTestFakeKeyEvent: Control_L + Shift_L + v
    else Regular GUI App (Discord, Browser, VS Code, JetBrains...)
        X11->>WM: XTestFakeKeyEvent: Control_L + v
    end
    Daemon->>User: Show non-focus-stealing CursorToast ("Dumped N items")
```

---

### 4. Data Model & Backward-Compatible Persistence Schema

```mermaid
erDiagram
    ITEMS {
        int id PK
        string content_hash
        string item_type "text | code | url | color | file | image"
        text text_content
        string preview_text
        string blob_path "Relative filename in blobs/"
        string mime_type
        int size_bytes
        int image_width
        int image_height
        string source_app "WM_CLASS or /proc/pid/comm"
        string label "Optional user alias (e.g. ssh-42)"
        int pinned "0 or 1 (indexed)"
        real created_at
        real updated_at "Indexed DESC (Windows chronological)"
        int use_count
    }

    BLOB_FILES {
        string filename PK "blobs/{sha256[:24]}.png"
        int bytes
    }

    CONFIG_JSON {
        int max_history "Default 50 (0 = Unlimited)"
        int max_pinned "Default 15 (0 = Unlimited)"
        bool protect_pinned
        float max_item_size_mb
        float max_image_cache_mb
        float max_gif_cache_mb
        string hotkey "Default <Super>v"
        string dump_hotkey "Default <Super><Alt>v"
        bool anti_screenshot
        bool block_browser_passwords
        bool clear_unpinned_on_lock
    }

    ITEMS ||--o| BLOB_FILES : "references when item_type = image"
```

---

### 5. Pure-Rust Crate & Module Dependency Map

```mermaid
flowchart TD
    TRIG["src/bin/clipfloat_trigger.rs (<1ms socket binary)"] -.->|"AF_UNIX IPC"| DAEMON["src/daemon.rs"]
    MAIN["src/main.rs (CLI Entrypoint)"] --> DAEMON
    MAIN --> HOTKEY["src/hotkey_manager.rs (Multi-DE Hotkeys + Autostart)"]
    MAIN --> UPD["src/updater.rs (HTTPS API + Atom Fallback + Safe Tarball)"]
    MAIN --> CFG["src/config.rs"]

    DAEMON --> POPUP["src/ui_popup.rs (ARGB Liquid Graphite Shell + Privacy Curtain)"]
    DAEMON --> STORE["src/storage.rs (Thread-Safe SQLite WAL + Blobs)"]
    DAEMON --> X11["src/x11_bridge.rs (dlopen libX11 + libXtst + Wayland)"]
    DAEMON --> MEDIA["src/media_loader.rs (6-Worker Pool + Keyless GIF Scrapers)"]
    DAEMON --> HOTKEY
    DAEMON --> CFG

    POPUP --> CARDS["src/ui_cards.rs (Hover Glide Cards + Context Menu)"]
    POPUP --> DRAWERS["src/ui_drawers.rs (Dump / Settings / Edit / Image Lightbox)"]
    POPUP --> TABS["src/ui_tabs.rs (Emoji / Viewport-Only GIF / Kaomoji / Symbols)"]
    POPUP --> STYLES["src/styles.rs (Embedded TTFs + Liquid Graphite CSS + ToggleSwitch)"]
    POPUP --> ICONS["src/icons.rs (33 Inline 2x HiDPI SVG Icons)"]

    STORE --> CLS["src/classifier.rs (Code/URL/SSH/Color/Secret/Transforms)"]
    TABS --> DATA["src/expressions_data.rs (Embedded expressions.json)"]
    TABS --> MEDIA
```

---

## Low-Level Engineering Deep Dive

<img src="https://media.giphy.com/media/a5viI92PAF89q/200w.gif" width="135" align="right" alt="Thinking" />

1. **Zero-Overhead Native Rust Architecture:** Both `clipfloat` and `clipfloat-trigger` compile to native x86_64 binaries (`opt-level=3`, thin LTO, stripped symbols) with all 6 Inter/JetBrains Mono TTF fonts and 1,050+ curated expressions embedded via `include_bytes!` / `include_str!` and registered at runtime directly into Fontconfig (`dlopen("libfontconfig.so.1")` → `FcConfigAppFontAddFile`).
2. **Hardened Single-Thread `poll()` Unix Socket Server (`src/daemon.rs`):** Handles up to 64 simultaneous client FDs on a single non-blocking OS thread with a strict **1.5s stalled-client timeout** and **4 KB read cap** — immune to slowloris/burst socket floods while maintaining `< 1 ms` hotkey wakeup latency.
3. **Runtime `dlopen` X11 / XTest / AppIndicator3 FFI (`src/x11_bridge.rs`, `src/daemon.rs`):** Dynamically loads `libX11.so.6`, `libXtst.so.6`, and `libayatana-appindicator3.so.1` at runtime with a silent `XSetErrorHandler`, 64-bit LP64 property handling, ancestor tree walking for true `WM_CLASS` + `/proc/<pid>/comm` attribution, and live `XQueryKeymap` held-modifier polling before layout-agnostic `XTestFakeKeyEvent` paste.
4. **Adaptive 4K Media-Viewer Image Pipeline (`src/daemon.rs`):** Intercepts image copies from Eye of GNOME (`eog`), Loupe, Gwenview, Ristretto, Feh, etc., guards against decompression bombs (`> 100 MP`), applies EXIF orientation automatically, and adaptively downscales (`sqrt(max_bytes / current_bytes) * 0.90`) in 1–2 passes so high-res photos fit cleanly under `max_item_size_mb`.
5. **Viewport-Only GIF Playback & Bounded Caches (`src/ui_tabs.rs`, `src/ui_cards.rs`):** Off-screen and hidden GIF tiles immediately drop their `PixbufAnimation` / `PixbufAnimationIter` handles (keeping only a tiny first-frame thumbnail), eliminating idle file descriptor leaks and memory growth; emoji surfaces (`256`), card thumbnails (`64`), and SVG icons (`256`) all use strict bounded LRU caches.

---

## Libraries & Tech Stack Explained

| Layer | Crate / System Library | Purpose |
| :--- | :--- | :--- |
| **GUI & Vector Canvas** | `gtk` `0.18` + `cairo-rs` + `gdk-pixbuf` + `pango` | Native ARGB Liquid Graphite Glass rendering, custom studio blooms, feathered halos, scroll fades, smooth ToggleSwitch & Privacy Curtain animations. |
| **SQLite Engine** | `rusqlite` `0.31` → system `libsqlite3` | Thread-safe WAL persistence (`history.db`), escaped `LIKE` queries, strict chronological ordering, atomic blob management. |
| **HTTPS / TLS Client** | `ureq` `2.9` (`native-tls`) → system `OpenSSL` | Zero-SSH GitHub update checker/downloader, Twemoji PNG caching, and keyless GIPHY/KLIPY GIF search. |
| **Image Processing** | `image` `0.24` + `gdk-pixbuf` | EXIF-aware decoding, bomb guard, adaptive 4K PNG downscaling. |
| **X11 / Tray / Fonts FFI** | `libc` (`dlopen` → `libX11`, `libXtst`, `libfontconfig`, `libayatana-appindicator3`) | Zero-dependency native X11 cursor, active window, synthetic paste, tray menu, and in-process font loading. |
| **Archive & Crypto** | `flate2`, `tar`, `sha2`, `sha1`, `base64`, `regex`, `serde_json` | Safe tarball verification, content hashing, JSON/Base64 transforms, secret detection. |

---

## Repository Structure

```text
ClipFloat/
├── Cargo.toml                    # Rust crate manifest (clipfloat + clipfloat-trigger binaries)
├── Cargo.lock                    # Pinned dependency lockfile (rustc 1.75+ compatible)
├── install.sh                    # Zero-sudo /tmp-build user-space installer
├── uninstall.sh                  # Clean uninstaller (--purge removes data/config)
├── README.md                     # Documentation & Mermaid architecture maps
├── LICENSE                       # MIT License
├── assets/
│   ├── expressions.json          # Embedded 736 Emojis, 194 Kaomojis/ASCII Art, 121 Symbols & GIFs
│   └── fonts/                    # Bundled Inter (400–700) & JetBrains Mono (400–500) static TTFs
├── docs/screenshots/             # Rendered Rust v4.0.0 Liquid Graphite UI screenshots
├── examples/
│   └── render_gallery.rs         # Automated screenshot renderer for all 10 UI views
├── src/
│   ├── lib.rs                    # Library crate root (VERSION = 4.0.0)
│   ├── main.rs                   # Full CLI entrypoint (--daemon, --start, --toggle, --update...)
│   ├── bin/clipfloat_trigger.rs  # < 1 ms pure-Rust Unix-socket hotkey trigger
│   ├── daemon.rs                 # Background daemon, poll() IPC, image capture, tray, CursorToast
│   ├── config.rs                 # Lenient atomic config.json loader/saver & XDG paths
│   ├── classifier.rs             # Code/Color/URL/SSH-Git/File/Secret classifier & 10 transforms
│   ├── storage.rs                # Thread-safe SQLite WAL store, Windows ordering & TXT/MD/JSON export
│   ├── x11_bridge.rs             # dlopen libX11 + libXtst + Wayland wtype/ydotool bridge
│   ├── hotkey_manager.rs         # Multi-DE (GNOME/Cinnamon/XFCE/MATE/KDE/Hyprland/Sway/i3) bindings
│   ├── media_loader.rs           # 6-worker async Twemoji + keyless/API GIF search + 50MB LRU cache
│   ├── updater.rs                # Zero-SSH GitHub HTTPS + Atom feed updater & hardened tar extractor
│   ├── expressions_data.rs       # Embedded dataset loader & Twemoji codepoint converter
│   ├── icons.rs                  # 33 inline 2x HiDPI vector SVG icons (librsvg + Cairo)
│   ├── styles.rs                 # Fontconfig loader, Liquid Graphite GTK3 CSS & Cairo ToggleSwitch
│   ├── ui_cards.rs               # Clipboard cards (static-left hover glide, badges, context menu)
│   ├── ui_tabs.rs                # Emoji, Viewport-Only GIF, Kaomoji/ASCII Art & Symbols tabs
│   ├── ui_drawers.rs             # Inline Dump All, Settings, Edit Snippet & Image Lightbox drawers
│   └── ui_popup.rs               # ARGB Liquid Graphite Glass shell, Privacy Curtain & shortcuts
└── tests/
    └── integration_and_stress.rs # Automated unit, security, concurrency, tar-bomb & 4K stress suite
```

---

## All Keyboard Shortcuts & Controls

| Shortcut | Scope | Action |
| :--- | :--- | :--- |
| **`Super + V`** | Global (anywhere) | Open / dismiss ClipFloat at your mouse cursor |
| **`Super + Alt + V`** | Global (anywhere) | **Instant Dump Everything** into active app (or pop next FIFO Paste Queue item) |
| `Ctrl + 1` – `Ctrl + 5` | Inside popup | Switch Master Tabs (`Clipboard`, `Emoji`, `GIF`, `Kaomoji`, `Symbols`) |
| `↑` / `↓` / `←` / `→` | Any tab | Navigate cards or Emoji/GIF/Kaomoji/Symbol tiles |
| `Enter` / Left-Click | Any tab | Paste clipboard item (terminal-aware) or insert selected expression |
| `1` – `9` | Clipboard tab *(empty search)* | Instant-paste top 9 items |
| `Shift + Enter` / `Shift + Click` | Clipboard tab | Copy only (no auto-paste) |
| `Ctrl + Click` / `Ctrl + Space` | Clipboard tab | Multi-select cards for batch Dump / Queue / Pin / Delete |
| `Ctrl + P` | Clipboard tab | Pin / unpin selected item |
| `Ctrl + D` | Inside popup | Open **Dump Everything** drawer |
| `Ctrl + Shift + D` | Inside popup | Quick-dump immediately using last settings |
| `Ctrl + ,` | Inside popup | Open **Settings** drawer |
| `Delete` | Clipboard tab | Remove selected item |
| `Esc` | Inside popup | Close drawer → clear search → clear selection → dismiss |

---

## CLI Reference

```bash
clipfloat --version                    # Print version (ClipFloat 4.0.0)
clipfloat --status                     # Show live PID, total/unpinned/pinned counts & limit
clipfloat --start                      # Launch background daemon cleanly detached
clipfloat --stop                       # Gracefully stop background daemon
clipfloat --restart                    # Restart background daemon cleanly
clipfloat --toggle                     # Toggle floating popup at current mouse cursor
clipfloat --dump                       # Open popup directly on the Dump Everything drawer
clipfloat --quick-dump                 # Instantly dump & paste (or pop next Paste Queue item)
clipfloat --paste-next                 # Pop and paste the next item in the FIFO Paste Queue
clipfloat --check-update               # Check GitHub over HTTPS for a newer build (no SSH)
clipfloat --update                     # Download, verify, rebuild & install latest over HTTPS
clipfloat --setup-hotkey "<Super>v"    # Rebind desktop popup hotkey
clipfloat --setup-dump-hotkey "<Super><Alt>v"  # Rebind desktop global instant-dump hotkey
clipfloat --setup-autostart            # Write ~/.config/autostart/clipfloat.desktop
```

---

## Configuration Reference (`config.json`)

Stored at `~/.local/share/clipfloat/config.json` (100% backward compatible with v3.x):

```json
{
  "max_history": 50,
  "max_pinned": 15,
  "protect_pinned": true,
  "max_item_size_mb": 5.0,
  "max_image_cache_mb": 50.0,
  "max_gif_cache_mb": 50.0,
  "clear_unpinned_on_boot": false,
  "deduplicate": true,
  "auto_paste": true,
  "paste_delay_ms": 90,
  "window_opacity": 0.99,
  "window_width": 412,
  "window_height": 570,
  "hotkey": "<Super>v",
  "dump_hotkey": "<Super><Alt>v",
  "dump_separator": "\n",
  "dump_order": "oldest_first",
  "dump_scope": "all",
  "enable_x11_persistence": true,
  "auto_check_updates_on_boot": true,
  "auto_update": false,
  "anti_screenshot": false,
  "block_browser_passwords": true,
  "auto_clear_unpinned_enabled": false,
  "auto_clear_unpinned_minutes": 30,
  "clear_unpinned_on_lock": false,
  "gif_provider": "klipy",
  "gif_api_key": "",
  "gif_paste_mode": "url",
  "ignored_apps": ["keepassxc", "1password", "bitwarden", "enpass", "pass", "gnome-keyring"],
  "terminal_apps": ["terminator", "gnome-terminal", "kitty", "alacritty", "wezterm", "konsole", "tilix", "xterm"]
}
```

---

## Running Tests & Development

```bash
# Run all unit, security, concurrency, tar-bomb & 4K image stress tests
CARGO_TARGET_DIR=/tmp/clipfloat-build cargo test --locked

# Build optimized release binaries in /tmp
CARGO_TARGET_DIR=/tmp/clipfloat-build cargo build --release --locked --bins
```

---

## Troubleshooting & Uninstall

- **Popup didn't open on `Super+V`?** Run `clipfloat --status` to confirm the daemon is running, or `clipfloat --start`. Check logs at `~/.local/share/clipfloat/daemon.log`.
- **Auto-paste feels too fast/slow for a heavy Electron app?** Increase `paste_delay_ms` (e.g., `120`–`150`) in `~/.local/share/clipfloat/config.json`.
- **Uninstall cleanly:**
  ```bash
  ./uninstall.sh          # Removes binaries, hotkeys & autostart (keeps history)
  ./uninstall.sh --purge  # Also deletes ~/.local/share/clipfloat/
  ```

---

<div align="center">

<img src="https://media.giphy.com/media/l3q2XhfQ8oCkm1Ts4/200w.gif" width="150" alt="Slow Clap" />

**Built in pure Rust for Linux power users who refuse to settle for a broken clipboard.**

MIT License · [github.com/ysorazx/ClipFloat](https://github.com/ysorazx/ClipFloat)

</div>
