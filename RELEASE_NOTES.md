# Recbird v1.1.1

## What's Fixed

- **Crisp Multi-Size App & Installer Icons**: Rebuilt the Recbird icon from a supersampled high-resolution master with stepped-down PNGs (`16×16` through `512×512`) and a multi-size `icon.ico` (`16`, `24`, `32`, `48`, `64`, `128`, `256`), eliminating jagged edges in Windows Search, Explorer, Taskbar, and the NSIS installer/uninstaller.
- **UI Spacing & Layout Fixes**:
  - Fixed uneven grid gaps on Window/Screen source cards (`Tooltip` / `SourceCard` width alignment).
  - Fixed `Input` and `Slider` custom widths being overridden by default `w-full` / `w-28` classes.
  - Improved `SettingRow` wrapping, long path wrapping (`[overflow-wrap:anywhere]`), `Select` max-width truncation for long audio device names, and `Section` dropdown overflow so menus aren't clipped.

## Installation

Download and run `Recbird-setup.exe` from the [GitHub Releases](https://github.com/Tijil-Das/Recbird/releases/latest/download/Recbird-setup.exe) or [recbird.pages.dev](https://recbird.pages.dev/).
