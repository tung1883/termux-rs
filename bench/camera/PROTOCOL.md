# True on-screen (photon) latency with a high-speed camera

Software timestamps stop at "SurfaceFlinger says this frame was presented". They cannot see the panel's own scan-out and
response time, nor the touch controller. A camera can. This is the only measurement in the suite that needs hardware.

## Setup
- Any camera that records >= 240 fps (many phones: "slow motion" 240 fps). Lock exposure/focus, bright even room.
- Phone under test on a stand, screen facing the camera, terminal app in the foreground (stock Termux, then the fork).
  Same font size, same brightness, "Show taps/touches" ON (Developer options) so the finger contact is visible on screen.
- A hardware reference for "input time" is needed. Use ONE of:
  1. **Finger tap** on a soft key; contact is the frame where the touch dot appears (system-drawn, ~1 frame late; same for both apps).
  2. **Bluetooth/USB keyboard key**: film the key travel together with the screen (keydown = frame where the key bottoms out).
  3. **adb-triggered**: `adb shell input keyevent 70` while a laptop LED toggles on the same command line (`echo`-driven GPIO/LED)
     in the camera's view; use the LED frame as t0. (Best repeatability.)

## Procedure
1. Start the video. Perform 30 key presses ('=' then Backspace, spaced ~1 s apart, irregularly).
2. Repeat for: idle prompt; flood running in background (`sh /data/local/tmp/flood.sh`, see `bench/scripts/flood.sh`); touch-scroll through 6000 lines.
3. Do the same for stock Termux and for the fork (install each in turn).
4. For each event, write down two frame numbers in `samples.csv`: `t0_frame` (input) and `t1_frame` (first frame where the
   new glyph / scrolled content is visible). One row per event: `t0_frame,t1_frame`.
5. `python bench/camera/frames_to_ms.py samples.csv --fps 240` prints median/p90/max in ms.

## Interpreting
- Expect camera latency ~= software "present" latency + panel scan-out (up to one refresh period, ~11 ms at 90 Hz, since the
  panel updates top-to-bottom) + pixel response (~few ms) + touch controller (~5-10 ms for taps).
- Compare *differences* between builds, not absolutes; the reference event cancels in the difference.
- Scan-out position matters: put the cursor row at the same screen height for both builds (the top of the panel is scanned first).
