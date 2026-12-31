# Recbird v1.1.0

## What's New

- **Auto Stop and Start (Zero-Gap Segment Rotation)**: Automatically stops the current recording file and starts the next one at the exact same instant to free/offload memory and encoder resources during multi-hour recordings.
  - **Configurable Segment Duration**: Enable **Auto stop and start** under **Output** and set the interval in **Seconds**, **Minutes**, or **Hours** (minimum 5 seconds).
  - **Seamless Handover**: Keeps capture and audio streams active across splits while asynchronously flushing, finalizing, and releasing the previous encoder and MKV file in the background—preserving video frames, audio from `0.000s`, and per-part `.markers.json` sidecars.
  - **Live Part & Total Time Tracking**: Displays the active `Part` number and total session duration in the recording footer and floating bar.

## Installation

Download and run `Recbird-setup.exe` from the [GitHub Releases](https://github.com/Tijil-Das/Recbird/releases/latest/download/Recbird-setup.exe) or [recbird.pages.dev](https://recbird.pages.dev/).
