<div align="center">

<img src="https://media.giphy.com/media/GeimqsH0TLDt4tScGw/giphy.gif" width="150" alt="Cat Vibing" />

# ClipFloat

### A Windows 11 Fluent Dark Floating Clipboard & Expression Panel for Linux

**Zero `sudo` · Zero GNOME extensions · `< 1 ms` C socket wakeup · Works across Linux distros (X11 + Wayland) · One-click HTTPS updates (no SSH)**

[![Platform](https://img.shields.io/badge/Platform-Linux%20(X11%20%2B%20Wayland)-2b2b2b?style=for-the-badge&logo=linux&logoColor=60CDFF)](https://github.com/ysorazx/ClipFloat)
[![Python](https://img.shields.io/badge/Python-3.8%2B-2b2b2b?style=for-the-badge&logo=python&logoColor=60CDFF)](https://www.python.org/)
[![PyQt5](https://img.shields.io/badge/UI-PyQt5%20%2B%20SVG-2b2b2b?style=for-the-badge&logo=qt&logoColor=60CDFF)](https://riverbankcomputing.com/software/pyqt/)
[![C Trigger](https://img.shields.io/badge/IPC%20Trigger-C%20%3C1ms-2b2b2b?style=for-the-badge&logo=c&logoColor=60CDFF)](src/trigger/clipfloat_trigger.c)
[![Zero Sudo](https://img.shields.io/badge/Install-100%25%20User--Space-2b2b2b?style=for-the-badge&logoColor=6CCB5F)](#how-to-install--run-clone-anywhere--no-sudo)
[![Auto Update](https://img.shields.io/badge/Updates-Zero--SSH%20HTTPS-2b2b2b?style=for-the-badge&logoColor=60CDFF)](#3-updating-clipfloat-no-ssh-or-git-needed)
[![License](https://img.shields.io/badge/License-MIT-2b2b2b?style=for-the-badge)](LICENSE)

<br/>

> *"All GNOME extensions are locked down on this school machine and I have no `sudo`… fine, I'll build my own Windows 11 `Win+V` in user space — with instant dump-everything, GIFs, full-color emojis, and kaomojis."*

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
3. [Visual Showcase](#visual-showcase)
4. [How to Install & Run (Clone Anywhere — No `sudo`)](#how-to-install--run-clone-anywhere--no-sudo)
5. [Default Shortcuts (Quick Start)](#default-shortcuts-quick-start)
6. [Useful Stuff to Know](#useful-stuff-to-know)
7. [Complete Feature Breakdown](#complete-feature-breakdown)
8. [System Architecture (Mermaid Maps)](#system-architecture-mermaid-maps)
   - [High-Level Process & IPC Topology](#1-high-level-process--ipc-topology)
   - [Clipboard Capture, Privacy Shield & X11 Persistence Pipeline](#2-clipboard-capture-privacy-shield--x11-persistence-pipeline)
   - [Low-Level Auto-Paste & Global Instant Dump Choreography](#3-low-level-auto-paste--global-instant-dump-choreography)
   - [Data Model & Persistence Schema](#4-data-model--persistence-schema)
   - [Codebase & Module Dependency Map](#5-codebase--module-dependency-map)
9. [Low-Level Engineering Deep Dive](#low-level-engineering-deep-dive)
10. [Libraries & Tech Stack Explained](#libraries--tech-stack-explained)
11. [Repository Structure](#repository-structure)
12. [All Keyboard Shortcuts & Controls](#keyboard-shortcuts--controls)
13. [CLI Reference](#cli-reference)
14. [Configuration Reference (`config.json`)](#configuration-reference-configjson)
15. [Running Tests & Development](#running-tests--development)
16. [Troubleshooting & Uninstall](#troubleshooting--uninstall)

---

## Why ClipFloat Exists

<p align="right">
  <img src="https://media.giphy.com/media/QMHoU66sBXqqLqYvGO/200w.gif" width="155" align="right" alt="This Is Fine" />
</p>

On locked-down Linux workstations (like 42 / 1337 school clusters, university labs, or corporate Ubuntu X11 machines):

- **GNOME Extensions are locked down via `dconf`** (`disable-user-extensions = true`) → Pano, Clipboard Indicator, and Blur my Shell won't load.
- **No `sudo` access** → you can't `apt install` system daemons, `xdotool`, or system emoji fonts.
- **Closing an X11 app wipes the clipboard** → copy a link, close the browser tab/window, press `Ctrl+V`, and *nothing pastes*.
- **No color emoji font installed** → Unicode emojis render as empty `▯` tofu rectangles.
- **Copying 10 snippets and pasting them one-by-one into Discord, docs, or a terminal is painful.**

**ClipFloat** solves every single one of those problems completely in **user space (`~/.local/`)** using libraries already pre-installed on standard Linux X11 desktops.

---

## Visual Showcase

<div align="center">

| Clipboard History (`Ctrl+1`) | Full-Color Emoji (`Ctrl+2`) | Animated GIFs (`Ctrl+3`) |
| :---: | :---: | :---: |
| <img src="docs/screenshots/clipboard.png" width="265" alt="Clipboard Tab" /> | <img src="docs/screenshots/emoji.png" width="265" alt="Emoji Tab" /> | <img src="docs/screenshots/gif.png" width="265" alt="GIF Tab" /> |

| Kaomoji & ASCII (`Ctrl+4`) | Symbols (`Ctrl+5`) | Dump Everything (`Ctrl+D`) |
| :---: | :---: | :---: |
| <img src="docs/screenshots/kaomoji.png" width="265" alt="Kaomoji Tab" /> | <img src="docs/screenshots/symbols.png" width="265" alt="Symbols Tab" /> | <img src="docs/screenshots/dump.png" width="265" alt="Dump Drawer" /> |

| Inline Settings & Limits (`Ctrl+,`) | Zero-SSH HTTPS App Updates |
| :---: | :---: |
| <img src="docs/screenshots/settings.png" width="265" alt="Settings Drawer" /> | <img src="docs/screenshots/settings_updates.png" width="265" alt="App Updates in Settings" /> |

</div>

---

## How to Install & Run (Clone Anywhere — No `sudo`)

<img src="https://media.giphy.com/media/JIX9t2j0ZTN9S/200w.gif" width="130" align="right" alt="Hacker Cat Typing" />

### 1. Install (One Command — Works From Any Folder)

Clone into **any directory** (`/tmp`, `~`, `/goinfre`, wherever) and run `./install.sh` — **and boom**:

```bash
git clone https://github.com/ysorazx/ClipFloat.git
cd ClipFloat
./install.sh
```

What `./install.sh` automatically does (100% user-space, zero `sudo`):
1. Finds a Python 3 interpreter with `PyQt5` (automatically bypassing `pyenv`/venv shims that lack system Qt5) — and if your distro doesn't ship system `PyQt5`, it automatically creates a self-contained user-space venv at `~/.local/share/clipfloat/venv` and installs `PyQt5` via `pip` with zero `sudo`.
2. Copies the app standalone into `~/.local/share/clipfloat/app/` *(you can delete or move the cloned folder afterward and ClipFloat keeps working!)*.
3. Compiles `src/trigger/clipfloat_trigger.c` with `gcc`/`clang`/`cc` into `~/.local/bin/clipfloat-trigger` (`< 1 ms` hotkey trigger).
4. Installs `~/.local/bin/clipfloat` CLI & daemon launcher and writes `.version.json` for update tracking.
5. Writes `~/.config/autostart/clipfloat.desktop` so the background daemon launches automatically as soon as you log in.
6. Auto-detects your desktop environment (**GNOME, Cinnamon, XFCE, MATE**) and registers both global shortcuts cleanly (preserving all your existing shortcuts), or prints exact 2-line bindings for **KDE, Hyprland, Sway, i3, Awesome, bspwm**.
7. Pre-caches all **736 full-color Twemoji PNGs** & 12 starter reaction GIFs locally.
8. Starts the background daemon immediately — you can press **`Super + V`** right away!

### 2. How to Run & Control Manually

ClipFloat **runs automatically at login** and stays alive in the background, so you normally never need to launch it manually. When you do want to control it from a terminal:

```bash
clipfloat --status        # Check if the background daemon is running (PID, count, limit)
clipfloat --start         # Start the background daemon cleanly detached
clipfloat --stop          # Stop the background daemon
clipfloat --restart       # Restart the background daemon cleanly
clipfloat --toggle        # Open/close the popup at your current mouse position
clipfloat --quick-dump    # Instantly dump & paste all history into the active window
clipfloat --check-update  # Check GitHub over HTTPS for a newer build
clipfloat --update        # Self-update over HTTPS & restart (no SSH or git needed)
```

*(If `~/.local/bin` isn't in your `$PATH`, run `~/.local/bin/clipfloat --status` or add `export PATH="$HOME/.local/bin:$PATH"` to your `~/.bashrc` / `~/.zshrc`.)*

### 3. Updating ClipFloat (No SSH or Git Needed)

Anyone can update ClipFloat in one click — **no SSH keys, no `git`, and no `sudo` required**:

- **Inside the app:** ClipFloat **automatically checks for updates after every reboot** and shows a **glowing cyan notification dot on the top-right of the Settings (`⚙`) icon** when a new build is ready. Open **Settings (`⚙`) → App Updates (GitHub HTTPS)** to click **Install Update**, or enable **Auto-install updates automatically** (OFF by default).
- **From any terminal:** Run `clipfloat --update`.

How the self-updater stays safe:
- Downloads the latest archive directly over public **GitHub HTTPS** (`api.github.com` + `codeload.github.com`).
- Validates every tarball entry against path-traversal and symlink escapes before extracting.
- Byte-compiles every Python module (`compileall`) before touching your live installation.
- Performs an atomic directory swap with automatic `.bak` rollback on error, recompiles `clipfloat-trigger` if `gcc`/`clang` is present, restarts the daemon automatically, and **100% preserves** your `history.db`, pinned items, image blobs, `config.json`, and favorite GIFs.

### 4. Installer Flags

| Flag | Effect |
| :--- | :--- |
| `./install.sh` | Standalone user-space install into `~/.local/share/clipfloat/app` (recommended) |
| `./install.sh --dev` | Editable install pointing directly to your cloned repo's `src/` |
| `./install.sh --no-start` | Install everything without starting the daemon yet |
| `./install.sh --no-cache` | Skip pre-downloading the Twemoji & starter GIF cache |

> **KDE / Hyprland / Sway / i3 / Awesome / bspwm:** Bind these two commands in your WM/DE shortcut settings:
> - **Open popup:** `~/.local/bin/clipfloat-trigger toggle`
> - **Instant Dump All:** `~/.local/bin/clipfloat-trigger quick-dump`

---

## Default Shortcuts (Quick Start)

| Default Shortcut | Where It Works | What It Does |
| :--- | :--- | :--- |
| **`Super + V`** *(Win + V)* | **Global (anywhere)** | Summons / closes ClipFloat right at your mouse cursor |
| **`Super + Alt + V`** *(Win + Alt + V)* | **Global (anywhere)** | **Instant Dump Everything** — merges & pastes your history directly into Discord, terminal, browser, or any focused app **without opening the popup** |
| **`Ctrl + 1` – `Ctrl + 5`** | Inside popup | Switch master tabs: `1` Clipboard · `2` Emoji · `3` GIF · `4` Kaomoji · `5` Symbols |
| **`Enter`** / **Click** | Inside popup | Auto-pastes selected clipboard item **or** inserts the highlighted Emoji / GIF / Kaomoji / Symbol (`Shift+Enter` copies clipboard item without pasting; arrow keys navigate tiles!) |
| **`1` – `9`** | Inside popup *(empty search)* | Instant-pastes the top 9 clipboard items |
| **`Ctrl + D`** | Inside popup | Opens the **Dump Everything** drawer (choose scope, order, separator, Copy, Export) |
| **`Ctrl + ,`** | Inside popup | Opens **Settings** (change your history limit, hotkeys, opacity, GIF API key, ignored apps) |
| **`Esc`** | Inside popup | Closes drawer / clears search / dismisses popup |

> Want different global shortcuts? Open **Settings (`⚙`) → Global Hotkeys** to rebind either **`Open Popup`** (`Win+V`, `Ctrl+Alt+V`, `Win+Shift+V`, `Alt+V`) or **`Instant Dump Anywhere`** (`Win+Alt+V`, `Ctrl+Shift+D`, `Win+Shift+D`, `Ctrl+Alt+D`, `Ctrl+D`) in one click. See [All Keyboard Shortcuts & Controls](#keyboard-shortcuts--controls) for the complete list.

---

## Useful Stuff to Know

- **Cross-Distro Linux (X11 Native + Wayland Support):**
  - **Distros:** Works zero-`sudo` on **Ubuntu, Debian, Linux Mint, Pop!_OS, Fedora, Arch, Manjaro, openSUSE**, and locked-down lab machines — `install.sh` automatically falls back to a user-space venv (`~/.local/share/clipfloat/venv`) if system `PyQt5` isn't pre-installed, and `x11_bridge.py` resolves `libX11` / `libXtst` portably via `ctypes.util.find_library`.
  - **Desktop Environments:** Auto-registers global hotkeys on **GNOME**, **Cinnamon**, **XFCE** (`xfconf-query`), and **MATE**, and prints ready-to-paste bindings for **KDE, Hyprland, Sway, i3, bspwm**.
  - **X11 vs Wayland:** Full native feature set on **X11** (`libX11` + `libXtst`). On **Wayland**, ClipFloat runs cleanly and auto-pastes via `wtype` or `ydotool` when installed — and if neither is installed, it gracefully copies to the clipboard and shows a cursor toast (`"Copied — press Ctrl+V"`) instead of failing silently.
- **Your GNOME Notification Tray Still Works:** Binding `Super + V` to ClipFloat removes the duplicate `<Super>v` binding from GNOME's message tray while leaving **`Super + M`** intact for notifications.
- **Smart Terminal Pasting (`Ctrl+Shift+V` vs `Ctrl+V`):** ClipFloat checks the active window's `WM_CLASS` before pasting — terminals (`terminator`, `gnome-terminal`, `kitty`, `alacritty`, `wezterm`, `konsole`, `tilix`, `xterm`, etc.) automatically receive **`Ctrl+Shift+V`**, while browsers, Discord, VS Code, and JetBrains receive **`Ctrl+V`**. Using another terminal? Add its class name to `terminal_apps` in `~/.local/share/clipfloat/config.json`.
- **Passwords & Privacy (Native + Browser Protection):** KeePassXC, 1Password, Bitwarden, Enpass, `gnome-keyring`, password-manager MIME hints (`x-kde-passwordManagerHint`), **browser password-manager tabs/vaults** (`about:logins`, Chrome Password Manager, Bitwarden/1Password/ProtonPass web vaults), and generated secrets/private keys are **never saved to history** — while leaving your system clipboard untouched so **immediate `Ctrl+V` pasting still works**. For extra visual privacy, toggle **Anti-Screenshot Shield** in **Settings → Privacy & Security Shield** (auto-hides on PrintScreen, focus loss, or active capture tools, and masks content on mouse leave — note that Linux X11 and `root`/`sudo` have kernel-level framebuffer access no user-space app can mathematically block).
- **Safe to Delete the Cloned Repo:** Running `./install.sh` (without `--dev`) copies the code to `~/.local/share/clipfloat/app/`, so you can freely delete the downloaded `ClipFloat/` folder afterward.
- **Quota-Friendly by Default:** Built with school/shared home-directory limits in mind (`50` unpinned items + `15` pinned items default, `5 MB` max single item, `50 MB` max image cache, `50 MB` LRU GIF cache). Lowering your limits or deleting an image immediately frees its disk space.
- **Keyless Live GIF Search + History + Infinite Scroll:** Search GIFs straight from the GIF search bar **without signing in or adding any API key** — results load **10 at a time** and seamlessly fetch **10 more as you scroll**, cached up to **50 MB** (LRU), with a built-in **History** tab alongside **Discover** and **Favorites**. Leave paste mode on **`URL`** (default) for native Discord embeds; optionally add your own free [KLIPY](https://klipy.com) or [GIPHY](https://developers.giphy.com) API key in **Settings → GIF Live Search**.
- **Where Your Data Lives:**
  - App install: `~/.local/share/clipfloat/app/`
  - History DB & image blobs: `~/.local/share/clipfloat/history.db` & `blobs/`
  - Settings: `~/.local/share/clipfloat/config.json`
  - Daemon log: `~/.local/share/clipfloat/daemon.log`
  - Login autostart: `~/.config/autostart/clipfloat.desktop`

---

## Complete Feature Breakdown

| Category | What ClipFloat Does |
| :--- | :--- |
| **Floating at Mouse** | Queries live X11 root pointer `(x, y)` on every summon, offsets slightly so you don't misclick card #1, and clamps cleanly inside the active monitor's available work area (multi-monitor safe). |
| **5 Master Tabs** | **Clipboard** (`Ctrl+1`), **Emoji** (`Ctrl+2`), **GIF** (`Ctrl+3`), **Kaomoji / ASCII** (`Ctrl+4`), **Symbols** (`Ctrl+5`) — unified search bar filters whichever tab you're on in real time. |
| **Smart Content Cards & Aliases** | Automatically classifies **Code**, **Images** (including browser **Copy Image**), **Real Files** (re-hydrates `text/uri-list` + GNOME file copy so you can paste files into folders & Discord!), **Links**, **Colors** (live circular swatch), and **Text** — paginated 30-by-30 with lightweight DB queries. Right-click any item to **Set Alias / Label** (e.g., `ssh-42`, searchable!) or **Transform & Paste** (single-line strip, trim, Pretty/Minify JSON, URL/Base64 encode & decode, UPPER/lower). |
| **History & Pin Limits (Windows Order)** | Configure both your **History Limit** (`5`–`10000` or `∞`) and **Pin Limit** (default `15`, configurable `1`–`500` or `∞`) inside **Settings (`⚙`)**. Follows authentic **Windows 11 chronological order**: every new copy lands strictly at the **very top** (even above pinned items), while older pinned items safely stay protected and naturally settle toward the bottom as unpinned copies prune or clear on reboot. |
| **Home-Quota Safety** | Configurable max single item size (default `5 MB`), max total image cache (default `50 MB`), configurable **`50 MB` LRU GIF cache**, automatic `daemon.log` rotation (512 KB cap), and automatic orphan-blob cleanup on disk — built for quota-limited school home directories. |
| **Dump All + FIFO Paste Queue** | Press **`Win + Alt + V`** in Discord, Terminator, VS Code, or any browser to merge & paste your entire history **without opening the popup**. Need to paste 4 items into 4 separate form fields? Click **`Queue 1×1`** in the Dump drawer or **`Queue`** in multi-select — then **`Win + Alt + V`** pops and pastes each queued item **one by one** in FIFO order! |
| **Terminal-Aware Paste** | Inspects the focused window's `WM_CLASS` before summoning; sends **`Ctrl+Shift+V`** to terminals (`terminator`, `gnome-terminal`, `kitty`, `alacritty`, `konsole`, `tilix`, `xterm`, etc.) and **`Ctrl+V`** everywhere else. |
| **X11 Persistence** | Detects when the X11 selection owner window closes (`XGetSelectionOwner == None`) and immediately re-asserts your latest cached entry so your clipboard never dies. |
| **Privacy & Security Shield** | Automatically skips saving copies from **KeePassXC**, 1Password, Bitwarden, Enpass, `gnome-keyring`, password MIME hints, **browser password vaults** (`about:logins`, Chrome Password Manager, web vaults), and generated secrets/private keys while keeping **immediate `Ctrl+V` pasting intact**. Includes optional **Anti-Screenshot Shield**, **Auto-clear unpinned after inactivity** (configurable minutes, default OFF), and **Clear unpinned on screen lock** (0% CPU D-Bus monitor, default OFF). |
| **Keyboard-First 736 Emojis & 194 ASCII Arts** | Every UI icon is an inline **vector SVG** rendered at 2x DPI via `QtSvg`. **736 full-color Twemoji PNGs** organized into **11 clean categories** (`Faces`, `People`, `Hearts`, `Animals`, `Nature`, `Food`, `Games`, `Travel`, `Objects`, `Symbols`, `Flags`) with 96-by-96 scroll pagination, bounded LRU icon cache, and **Arrow + `Enter` keyboard picking**. **194 searchable Kaomojis, multi-line ASCII Arts & Banners** across **9 categories** — 100% font-verified with zero missing glyph boxes. |
| **Modern Keyless GIFs (Memory-Hardened)** | Sleek edge-to-edge rounded cover-cropped GIF cards (zero black bars) with **keyless live search**, **10-by-10 infinite scroll**, **`50 MB` LRU disk cache**, **Discover / History / Favorites** tabs, **`QMovie.CacheNone` + viewport-only animation** (keeps idle & scroll RAM minimal), hover scrim titles, floating glass favorite pills (`★`), `URL` vs `IMG` paste mode, and optional **KLIPY v2** / **GIPHY** API key support. |
| **Reboot Updates & Badge Dot** | Automatically checks GitHub over HTTPS after every reboot, lights up a **cyan notification dot on the top-right of the Settings (`⚙`) icon** when an update is ready, and offers an optional **Auto-Update** toggle (OFF by default) plus 1-click **Install Update** (zero SSH/git/sudo, atomic `.bak` rollback). |

---

## System Architecture (Mermaid Maps)

<div align="center">
  <img src="https://media.giphy.com/media/xT0xeJpnrWC4XWblEk/200w.gif" width="160" alt="Mind Blown" />
</div>

### 1. High-Level Process & IPC Topology

Instead of cold-starting Python + PyQt5 every time you press a hotkey (~300–500 ms lag), ClipFloat splits into a **warm background daemon** and an **ultra-thin compiled C socket trigger (`< 1 ms`)**:

```mermaid
flowchart LR
    subgraph UserInput["Global Hotkeys (GNOME gsettings / WM)"]
        HK1["Super + V (Toggle Popup)"]
        HK2["Super + Alt + V (Instant Dump)"]
    end

    subgraph FastTrigger["C Binary (~16 KB, sub-1ms)"]
        TRIG["clipfloat-trigger (AF_UNIX client)"]
    end

    subgraph Daemon["ClipFloat Background Daemon (PyQt5 + X11)"]
        IPC["QLocalServer (Unix Socket 0600)"]
        CORE["ClipFloatDaemon Controller"]
        WATCH["QClipboard XFixes + 900ms Owner Watchdog"]
        X11["X11Bridge (ctypes: libX11 + libXtst)"]
        MEDIA["MediaLoader (8-Thread Pool)"]
        POPUP["ClipFloatPopup (Windows 11 Fluent UI)"]
        TOAST["CursorToast (Non-Focus-Stealing Pill)"]
    end

    subgraph Storage["User-Space Persistence (~/.local/share/clipfloat)"]
        DB["SQLite3 WAL (history.db)"]
        BLOBS["Image Blobs (blobs/*.png)"]
        CFG["Atomic JSON (config.json)"]
        CACHE["Disk Caches (emoji_cache + 30MB LRU gif_cache)"]
    end

    HK1 -->|"exec toggle"| TRIG
    HK2 -->|"exec quick-dump"| TRIG
    TRIG -->|"Unix Socket IPC"| IPC
    IPC --> CORE
    WATCH --> CORE
    CORE <--> X11
    CORE <--> DB
    DB --- BLOBS
    CORE <--> CFG
    CORE --> POPUP
    CORE --> TOAST
    POPUP <--> MEDIA
    MEDIA <--> CACHE
```

---

### 2. Clipboard Capture, Privacy Shield & X11 Persistence Pipeline

Every clipboard change flows through a debounced, privacy-aware pipeline that avoids Chromium/Electron double-fires, protects password managers, survives source-app exits, and strictly enforces your custom limits and home-directory quota:

```mermaid
flowchart TD
    EV["X11 Selection Changed (QClipboard.dataChanged)"] --> SUP{"Self-Paste Window Active?"}
    SUP -->|"Yes (_ignore_until / hash match)"| DROP1["Ignore (Prevent Self-Loop)"]
    SUP -->|"No"| DEB["65 ms Single-Shot Debounce Timer"]
    DEB --> PAUSE{"Capture Paused?"}
    PAUSE -->|"Yes"| DROP2["Skip"]
    PAUSE -->|"No"| SRC["Resolve Owner WM_CLASS via XGetSelectionOwner + XQueryTree + /proc/pid/comm"]
    SRC --> PRIV{"Password MIME Hint or Ignored App?"}
    PRIV -->|"Yes (KeePassXC / Secret)"| DROP3["Drop Immediately (Never Logged)"]
    PRIV -->|"No"| EMPTY{"Clipboard Empty (Source App Closed)?"}
    EMPTY -->|"Yes + Persistence ON"| REASSERT["Re-Assert Latest Cached Item to X11 Clipboard"]
    EMPTY -->|"No"| KIND{"Inspect MIME Payload"}
    KIND -->|"Image (no text)"| IMG["Encode PNG + SHA-256 + Write blobs/hash.png"]
    KIND -->|"File URIs"| FILE["Store as type='file'"]
    KIND -->|"Text"| CLS["Classifier: color / url / file / code / text"]
    IMG --> DEDUP["Deduplicate by SHA-256 (Bump updated_at to Top)"]
    FILE --> DEDUP
    CLS --> DEDUP
    DEDUP --> SQL["Commit to SQLite3 (WAL Mode)"]
    SQL --> PRUNE["Enforce max_history (Protect Pinned) + max_image_cache_mb + Unlink Evicted Blobs"]
    PRUNE --> UI["Refresh Popup Live if Open"]
```

---

### 3. Low-Level Auto-Paste & Global Instant Dump Choreography

This exact X11 event sequence is why pressing **`Win + Alt + V`** inside **Discord** or **Terminator** pastes everything seamlessly without stealing focus or getting tripped up by held modifier keys or AZERTY/QWERTY keyboard layouts:

```mermaid
sequenceDiagram
    participant User as User (in Discord or Terminator)
    participant WM as GNOME / X11 Server
    participant Trig as clipfloat-trigger (C, sub-1ms)
    participant Daemon as ClipFloatDaemon
    participant X11 as X11Bridge (libX11 + libXtst)

    User->>WM: Press Super + Alt + V
    WM->>Trig: Spawn clipfloat-trigger quick-dump
    Trig->>Daemon: Send "quick-dump" over /run/user/UID/clipfloat.sock
    Daemon-->>Trig: Reply "OK" (trigger exits in under 1 ms)

    Daemon->>X11: XGetWindowProperty(_NET_ACTIVE_WINDOW)
    X11-->>Daemon: prev_win_id + WM_CLASS (e.g. "terminator" or "discord")
    Daemon->>Daemon: Merge text items (dump_order + dump_separator)
    Daemon->>Daemon: Set _ignore_until = now + 0.85s + SHA-256 guard
    Daemon->>WM: QClipboard.setText(merged_dump)
    Daemon->>X11: XSendEvent(_NET_ACTIVE_WINDOW ClientMessage -> prev_win_id)
    Daemon->>User: Show non-focus-stealing CursorToast ("Dumped N items")

    Note over Daemon,X11: Wait ~120 ms for focus handoff & fingers lifting off Super+Alt

    Daemon->>X11: send_paste_shortcut(is_terminal)
    X11->>WM: XQueryKeymap() -> release any still-held Super/Alt/Ctrl/Shift
    X11->>WM: XKeysymToKeycode(XK_v) (layout-agnostic QWERTY/AZERTY)
    alt Active window is a Terminal (Terminator, Kitty, GNOME Terminal...)
        X11->>WM: XTestFakeKeyEvent: Control_L + Shift_L + v
    else Regular GUI App (Discord, Browser, VS Code, JetBrains...)
        X11->>WM: XTestFakeKeyEvent: Control_L + v
    end
    WM->>User: Merged history pasted directly into cursor!
```

---

### 4. Data Model & Persistence Schema

All user data lives cleanly inside `${XDG_DATA_HOME:-~/.local/share}/clipfloat/`:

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
        int pinned "0 or 1 (indexed)"
        real created_at
        real updated_at "Indexed DESC"
        int use_count
    }

    BLOB_FILES {
        string filename PK "blobs/{sha256[:24]}.png"
        int bytes
    }

    CONFIG_JSON {
        int max_history "Default 50 (0 = Unlimited)"
        bool protect_pinned
        float max_item_size_mb
        float max_image_cache_mb
        string hotkey "Default <Super>v"
        string dump_hotkey "Default <Super><Alt>v"
        string dump_separator
        string dump_order
        string gif_provider "klipy | giphy"
        list ignored_apps
        list terminal_apps
        list favorite_gifs
    }

    MEDIA_CACHE {
        string emoji_cache "emoji_cache/{twemoji_cp}.png"
        string gif_cache "gif_cache/{sha256[:24]}.gif (30MB LRU)"
    }

    ITEMS ||--o| BLOB_FILES : "references when item_type = image"
```

---

### 5. Codebase & Module Dependency Map

Every single file in the project and how they connect:

```mermaid
flowchart TD
    TRIG["src/trigger/clipfloat_trigger.c"] -.->|"AF_UNIX IPC"| DAEMON["daemon.py"]
    MAIN["main.py (CLI Entrypoint)"] --> DAEMON
    MAIN --> HOTKEY["hotkey_manager.py (GNOME/Cinnamon/XFCE/MATE + autostart)"]
    MAIN --> UPD["updater.py (Zero-SSH GitHub HTTPS Self-Updater)"]
    MAIN --> CFG["config.py"]

    DAEMON --> POPUP["ui_popup.py (Fluent Popup + Shortcuts)"]
    DAEMON --> STORE["storage.py (SQLite WAL + Blobs)"]
    DAEMON --> X11["x11_bridge.py (ctypes libX11 + libXtst + Wayland wtype/ydotool)"]
    DAEMON --> MEDIA["media_loader.py (Async Twemoji + GIF API)"]
    DAEMON --> HOTKEY
    DAEMON --> CFG

    POPUP --> CARDS["ui_cards.py (Rich Item Cards)"]
    POPUP --> DRAWERS["ui_drawers.py (Dump / Settings / Updates / Edit / Image)"]
    POPUP --> TABS["ui_tabs.py (Emoji / Modern GIF / Kaomoji / Symbols)"]
    POPUP --> STYLES["styles.py (Fluent Dark QSS + ToggleSwitch)"]
    POPUP --> ICONS["icons.py (2x DPI Vector SVG Renderer)"]

    STORE --> CLS["classifier.py (Code / Color / URL / File / Dump)"]
    CARDS --> CLS
    CARDS --> ICONS
    DRAWERS --> ICONS
    DRAWERS --> HOTKEY
    DRAWERS --> UPD
    TABS --> DATA["expressions_data.py (736 Emojis + 194 Kaomojis & ASCII Art + Symbols + GIFs)"]
    TABS --> MEDIA
    TABS --> ICONS
```

---

## Low-Level Engineering Deep Dive

<img src="https://media.giphy.com/media/a5viI92PAF89q/200w.gif" width="135" align="right" alt="Thinking" />

Here are the subtle Linux / X11 / Qt5 problems ClipFloat solves under the hood:

1. **Sub-millisecond Hotkey Latency (`clipfloat_trigger.c`):**
   Launching Python + importing PyQt5 on every `Super+V` press takes ~350 ms. Instead, the daemon stays warm in memory listening on `/run/user/$UID/clipfloat.sock` (`chmod 0600`), and GNOME invokes a tiny `~16 KB` C binary that connects, writes `"toggle\n"` or `"quick-dump\n"`, and exits in **`< 1 ms`**. If the daemon was ever killed, the C trigger automatically `fork()`/`setsid()`/`execl()`s the daemon on demand.
2. **Walking the X11 Window Tree for True Source App Identity (`x11_bridge.py`):**
   On X11, the `CLIPBOARD` selection owner (`XGetSelectionOwner`) is often an invisible unmapped child helper window with no `WM_CLASS`. ClipFloat walks up up to 8 ancestors via `XQueryTree`, checking both `WM_CLASS` and `_NET_WM_PID` → `/proc/<pid>/comm`. That's how it reliably catches **KeePassXC** (privacy shield) and **Terminator / Kitty / GNOME Terminal** (terminal-aware `Ctrl+Shift+V`).
3. **64-bit LP64 Xlib Struct Safety & Error Immunity (`x11_bridge.py`):**
   - On 64-bit Linux, `XGetWindowProperty` with `format == 32` returns arrays of `unsigned long` (**8 bytes** per item, not 4!). `x11_bridge.py` accounts for `ctypes.sizeof(c_ulong)` explicitly and always calls `XFree`.
   - `XClientMessageEvent` is padded to the full 192-byte `XEvent` union size before `XSendEvent`.
   - Installs an `XSetErrorHandler` callback so transient `BadWindow` errors (if the previous window closed milliseconds before focus restore) never crash the daemon.
4. **Layout-Agnostic Synthetic Paste (`AZERTY` / `QWERTY` / Held Modifiers):**
   When you trigger `Win + Alt + V`, your fingers may still be releasing `Super` or `Alt` 50 ms later. Before synthesizing paste, `X11Bridge` reads the live hardware key state via `XQueryKeymap` (32-byte bitmask), explicitly releases only modifiers whose bits are currently down, resolves `XK_v` (`0x0076`) via `XKeysymToKeycode` for your active X11 layout, and emits clean `XTestFakeKeyEvent` keystrokes.
5. **Bypassing GNOME Mutter Focus-Stealing & Placement Overrides (`ui_popup.py`):**
   - Uses `Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool` (not `Qt.Popup`, which breaks dragging and file dialogs!) with a 220 ms activation grace window so Mutter's async focus handoff never immediately auto-dismisses the popup.
   - Asserts `move(x, y)` both before and after `show()` plus EWMH `_NET_ACTIVE_WINDOW` so the popup lands pixel-accurately at your mouse cursor across multi-monitor layouts.
6. **Zero-Tofu Icons & Full-Color Emojis Without System Emoji Fonts (`icons.py` + `media_loader.py`):**
   - Every UI icon is rendered from inline 24×24 monoline SVGs via `QSvgRenderer` onto a **2x DPR `QPixmap`** for razor-sharp edges at any scale.
   - Because Qt5 + FreeType on minimal Linux images often lack color emoji fonts, the Emoji tab fetches **72×72 Twemoji PNGs** asynchronously in an 8-worker thread pool and caches them in `~/.local/share/clipfloat/emoji_cache/`, while inserting real Unicode characters on click.
   - Every Kaomoji & Symbol glyph was audited against `fc-list : charset` to ensure **0 missing glyphs**.
7. **`pyenv` / Virtualenv Isolation in `install.sh`:**
   On developer machines with `pyenv` in `$PATH`, `python3` may point to a shim lacking system `PyQt5`. `install.sh` probes `/usr/bin/python3` first and pins the exact working interpreter inside `~/.local/bin/clipfloat`.

---

## Libraries & Tech Stack Explained

**Zero `pip install` required** on standard Ubuntu / Debian / Fedora / Arch desktops with Qt5:

| Layer | Library / Tool | Why We Used It |
| :--- | :--- | :--- |
| **GUI Framework** | `PyQt5` (`QtWidgets`, `QtGui`, `QtCore`) | Frameless `WA_TranslucentBackground` custom `QPainter` Fluent surfaces, `QPropertyAnimation` fade-ins, `QMovie` animated GIF playback, smooth `QScrollArea` & QSS styling. |
| **Vector Icons** | `PyQt5.QtSvg` (`QSvgRenderer`) | Renders inline monoline Fluent SVGs at 2x DPI with dynamic theme tinting — zero font dependency. |
| **IPC Server** | `PyQt5.QtNetwork` (`QLocalServer`) | Event-driven Unix domain socket integrated directly into Qt's event loop — zero polling threads. |
| **Instant Trigger** | POSIX C (`sys/socket.h`, `sys/un.h`) + `gcc` | `< 1 ms` hotkey wakeup binary; zero Python startup overhead on keypress. |
| **X11 Native Bridge** | `ctypes` → `libX11.so.6` + `libXtst.so.6` | Direct native calls for cursor position, active window, selection owner, EWMH focus restore, keymap inspection, and XTest paste — no `xdotool`, `python-xlib`, or `pynput` needed. |
| **Database** | Python stdlib `sqlite3` (WAL mode) | ACID persistence for history & pinned items, fast `LIKE` search, indexed ordering (`pinned DESC, updated_at DESC`). |
| **Media & GIF Client** | Python stdlib `urllib.request` + `concurrent.futures` | Background Twemoji PNG & KLIPY v2 / GIPHY API fetching with zero `requests` dependency and a 30 MB LRU disk cache. |
| **Desktop Integration** | `gsettings` + XDG `.desktop` | Unlocks `Super+V` (preserving GNOME's `Super+M` notifications) and binds `Super+Alt+V` cleanly in user space + login autostart. |

---

## Repository Structure

```text
ClipFloat/
├── install.sh                    # Standalone clone-anywhere user-space installer (no sudo)
├── uninstall.sh                  # Clean uninstaller (--purge removes data/config)
├── README.md                     # You are here!
├── LICENSE                       # MIT License
├── docs/
│   └── screenshots/              # Rendered UI screenshots for documentation
├── scripts/
│   └── warm_cache.py             # Parallel pre-warmer for Twemoji PNGs & starter GIFs
├── src/
│   ├── trigger/
│   │   └── clipfloat_trigger.c   # < 1 ms C Unix-socket hotkey trigger
│   └── clipfloat/
│       ├── __init__.py           # App metadata, version & GitHub repo slug
│       ├── main.py               # CLI flags (--daemon, --start, --toggle, --update...)
│       ├── daemon.py             # Background daemon, XFixes watcher, IPC, CursorToast
│       ├── updater.py            # Zero-SSH GitHub HTTPS update checker & atomic installer
│       ├── x11_bridge.py         # ctypes libX11 + libXtst + Wayland wtype/ydotool bridge
│       ├── hotkey_manager.py     # Multi-DE (GNOME/Cinnamon/XFCE/MATE) hotkey & autostart
│       ├── config.py             # Dataclass config, atomic JSON save, XDG paths
│       ├── storage.py            # SQLite3 WAL store, limit/quota pruner, TXT/MD/JSON export
│       ├── classifier.py         # Code / Color / URL / File / Text classifier & Dump joiner
│       ├── expressions_data.py   # 736 Emojis (11 cats), 194 Kaomojis/ASCII Art, Symbols & GIFs
│       ├── media_loader.py       # Async ThreadPool Twemoji + keyless/API GIF search + 50MB LRU
│       ├── icons.py              # Inline 2x DPI Fluent vector SVG icon library
│       ├── styles.py             # Windows 11 Fluent Dark QSS + animated ToggleSwitch
│       ├── ui_popup.py           # Main floating popup, master tabs, keyboard & privacy shield
│       ├── ui_cards.py           # Rich cards (thumbnails, color swatches, badges, hover bar)
│       ├── ui_drawers.py         # Inline Dump All, Settings + Updates, Edit & Image drawers
│       └── ui_tabs.py            # Paginated Emoji, Modern GIF, Kaomoji/ASCII Art & Symbols tabs
└── tests/
    └── test_clipfloat.py         # 24 automated unit, IPC, updater, security & memory-leak tests
```

---

## Keyboard Shortcuts & Controls

| Shortcut | Scope | Action |
| :--- | :--- | :--- |
| **`Super + V`** | Global (anywhere) | Open / dismiss ClipFloat at your mouse cursor |
| **`Super + Alt + V`** | Global (anywhere) | **Instant Dump Everything** into active app (no popup!) |
| `Ctrl + 1` – `Ctrl + 5` | Inside popup | Switch Master Tabs (`Clipboard`, `Emoji`, `GIF`, `Kaomoji`, `Symbols`) |
| `↑` / `↓` | Clipboard tab | Move card selection |
| `Enter` / Left-Click | Clipboard tab | Paste item into previous window (terminal-aware) |
| `1` – `9` | Clipboard tab *(empty search)* | Instant-paste top 9 items |
| `Shift + Enter` / `Shift + Click` | Clipboard tab | Copy only (no auto-paste) |
| `Ctrl + Click` / `Ctrl + Space` | Clipboard tab | Multi-select cards for batch Dump / Pin / Delete |
| `Ctrl + P` | Clipboard tab | Pin / unpin selected item |
| `Ctrl + D` | Inside popup | Open **Dump Everything** drawer |
| `Ctrl + Shift + D` | Inside popup | Quick-dump immediately using last settings |
| `Ctrl + ,` | Inside popup | Open **Settings** drawer |
| `Delete` | Clipboard tab | Remove selected item |
| `Type anything` | Any master tab | Instant live search across active tab |
| `Esc` | Inside popup | Close drawer → clear search → clear selection → dismiss |

---

## CLI Reference

```bash
clipfloat --status                     # Show live PID, total/unpinned/pinned counts & limit
clipfloat --start                      # Launch background daemon cleanly detached
clipfloat --stop                       # Gracefully stop background daemon
clipfloat --restart                    # Restart background daemon cleanly
clipfloat --toggle                     # Toggle floating popup at current mouse cursor
clipfloat --dump                       # Open popup directly on the Dump Everything drawer
clipfloat --quick-dump                 # Instantly dump & paste (or pop next item if Paste Queue active)
clipfloat --paste-next                 # Pop and paste the next item in the FIFO Paste Queue
clipfloat --check-update               # Check GitHub over HTTPS for a newer build (no SSH)
clipfloat --update                     # Download, verify & install latest build over HTTPS
clipfloat --setup-hotkey "<Super>v"    # Rebind desktop popup hotkey
clipfloat --setup-dump-hotkey "<Super><Alt>v"  # Rebind desktop global instant-dump hotkey
clipfloat --setup-autostart            # Re-write ~/.config/autostart/clipfloat.desktop
```

---

## Configuration Reference (`config.json`)

Stored at `~/.local/share/clipfloat/config.json` (most options are editable live inside **Settings `⚙`**):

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
# Editable dev install (edits to src/ take effect on daemon restart)
./install.sh --dev

# Run all 24 automated unit, SVG, C-trigger IPC, HTTPS updater, security & memory-leak stress tests
QT_QPA_PLATFORM=offscreen /usr/bin/python3 -m unittest discover -s tests -v
```

---

## Troubleshooting & Uninstall

- **Popup didn't open on `Super+V`?** Run `clipfloat --status` to confirm the daemon is running, or `clipfloat --start`. You can also check logs at `~/.local/share/clipfloat/daemon.log`.
- **Want unlimited GIF search?** Grab a free API key from [KLIPY](https://klipy.com) (Tenor drop-in replacement) or [GIPHY Developers](https://developers.giphy.com) and paste it in **Settings → GIF Live Search**.
- **Auto-paste feels too fast/slow for a heavy Electron app?** Increase `paste_delay_ms` (e.g., `120`–`150`) in `~/.local/share/clipfloat/config.json`.
- **Uninstall cleanly:**
  ```bash
  ./uninstall.sh          # Removes binaries, app files, hotkeys & autostart (keeps history)
  ./uninstall.sh --purge  # Also deletes ~/.local/share/clipfloat/
  ```

---

<div align="center">

<img src="https://media.giphy.com/media/l3q2XhfQ8oCkm1Ts4/200w.gif" width="150" alt="Slow Clap" />

**Built for Linux X11 power users who refuse to settle for a broken clipboard.**

MIT License · [github.com/ysorazx/ClipFloat](https://github.com/ysorazx/ClipFloat)

</div>
