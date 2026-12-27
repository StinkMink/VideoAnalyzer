# Visor Video Analyzer 0.4.0

Passive game/video analysis prototype. Windows Game Capture uses Windows Graphics Capture for the Overwatch.exe window. No game injection, memory reading or input automation. Video files require ffmpeg on PATH (or its executable path in the UI).

## Build (Windows)
Install Rust stable (MSVC), Visual Studio C++ desktop build tools and Windows SDK. Extract the archive, open PowerShell in the folder containing Cargo.toml, and run:

```
cargo test
cargo build --release
.\target\release\visor-video-analyzer.exe
```

## Recognition
1. Start Overwatch and choose Game Capture, or enter a video path and choose Video file. Start analysis.
2. Load reference portraits using the Reference folder or Dataset Studio ZIP field and Load references. The ZIP must contain a v1 manifest.json with samples having `label` and `image` fields; image paths must be PNGs under portraits/. Alternatively use a folder with one subfolder per hero, each containing cropped PNGs. Use at least two distinct hero labels. Reference images must be cropped portraits, not full screenshots.
3. Add or select a region, drag/resize it in the preview, and check Hero portrait region. Mark only portrait crops, not ultimate meters or entire rows. Save the profile to retain regions. Older profiles load with portrait flags off.
4. Enable recognition before starting capture. Recognition runs on each received frame; the best and second distinct hero distances are displayed. Lower is better, not a calibrated probability. Defaults are experimental; tune against labeled samples. A match needs both a distance threshold and a margin, for the specified consecutive frames. Unknown includes the initial confirmation period. If fewer than two heroes load, no match is accepted.
5. Unknown collection saves original-resolution crops and JSON metadata to samples/<session>/unknown (or your output folder). Near-duplicates are skipped against the last saved crop for each region, not against the entire dataset. Identity changes are appended to events.jsonl. Review unknowns manually before using as training data. The separate automatic selected-region sampler still works as in 0.3.

Frame size controls apply to FFmpeg video input only; game capture uses the window's native size. Video timestamps are estimated from the resampled frame rate. Session output is relative to the working directory unless an absolute path is entered. This is an early prototype; Windows compilation and live recognition require local validation.

## Freeze frame (0.4.1)
Start capture, open the scoreboard in Overwatch, then click Freeze frame in the analyzer. The displayed frame and recognition/sample processing stay frozen while you edit regions. Capture continues in the background; Resume preview displays the latest incoming frame. Save the profile after positioning regions. Use one portrait region per slot; enable Hero portrait region for each. Freeze does not pause the game itself.

## Timed freeze (0.4.2)

Set Freeze delay to 0–30 seconds (default 5), then click Freeze frame. Switch to Overwatch and hold the scoreboard open until the countdown expires. Return to the analyzer to edit regions on the frozen preview. Cancel countdown stops a pending freeze; Resume preview resumes live analysis. A zero-second delay freezes immediately.
