<h1 align="center">
  <img src="docs/banner.png" alt="Matrix Dreams: the code rain, as a screen saver for macOS and Windows" width="820">
</h1>

[![Licence][badge-licence]](./LICENSE)
[![Rust][badge-rust]](https://www.rust-lang.org/)
[![Release][badge-release]](../../releases)
[![Build][badge-ci]](../../actions/workflows/release.yml)
[![Platforms][badge-platforms]](../../releases)
[![Patreon](docs/patreon.svg)](https://patreon.com/k_dutch)

The code rain of the Matrix films as a native screensaver for macOS and
Windows, written in Rust, made to look like the footage rather than like
the usual approximations, and built for several monitors: every screen
shows its part of one rain that covers the whole desktop.

[▶ Watch the demo on YouTube](https://www.youtube.com/watch?v=iSS57w3aqw8&t=50s)

<img src="docs/panorama-rain.png" alt="Three monitors side by side: the plain green rain of the second movie, one continuous rain across all three screens" width="820">

<sub>Lightest 2D rain without effects on three monitors.</sub>

<img src="docs/panorama.png" alt="Three monitors side by side: an endless corridor of green code, its far end on the middle screen, its walls carrying on across the left and right ones" width="820">

<sub>With three monitors, the corridor of code extends all around you.</sub>

**An unofficial fan project.** Matrix Dreams is a fan-made screensaver that incorporates and adapts open-source software and freely licensed fonts:

- **[Rezmason's matrix](https://github.com/Rezmason/matrix) (MIT License)** - source for the glyph artwork and much of the digital rain rendering.
- **Courier Prime and Orbitron (SIL Open Font License)** - used for the trace program's digits and the title.
- **[NoSignal](https://github.com/kay-dutch/nosignal-scr) and [Drivey](https://github.com/kay-dutch/drivey-scr) (MIT License)** - the author's own screensavers, providing the screensaver shell.

See [NOTICE](NOTICE) for third-party attributions, license texts, and acknowledgements.

Matrix Dreams is an independent fan project. It is not affiliated with, endorsed by, sponsored by, or connected to Warner Bros. Entertainment Inc., the filmmakers, or any other rights holders associated with The Matrix films.

"The Matrix" is a trademark of Warner Bros. Entertainment Inc. References to the films are for identification and descriptive purposes only.

The four films' rain, numbered as the project numbers them:

| | |
|---|---|
| **1** | Inspired by The Matrix (1999): taller glyphs, uniform green, sparse white highlights, synchronized glyph changes. |
| **2** | Inspired by The Matrix Reloaded (2003): the classic digital rain look, with richer glyph variations. |
| **3** | Inspired by The Matrix Revolutions (2003): a variation on the visual style of Reloaded. |
| **4** | Inspired by The Matrix Resurrections (2021): Andrew Glass's 135-glyph set and a cooler green palette. |

### Looks

The rain itself, and the trace program from the first film, where each screen traces a phone number, then another, occasionally interrupted by **SYSTEM FAILURE** (roughly every 16 minutes across the entire desk).

The flight sequences, where the rain breaks apart into 3D and the camera sweeps through it, across every screen, before coming to rest in front of a new wall of rain. The same flight in the golden light of the third film. Both sequences are also available as continuous 3D flights, moving endlessly without coming to rest.

And the corridor: an endless passage of code from the first film, slowly advancing into the distance.

The showcase opens with the title, then cycles through every look in turn, each one raining in over the previous one, round and round. Occasionally, an effect sweeps across the entire desk: an expanding square of bright glyphs, a sweep of light, or interference like an old TV's.

### Performance

Designed to be light on the machine. Matrix Dreams runs at idle process priority, renders at 30 FPS by default, and stops drawing when displays are off or every window is covered.

<img src="docs/infographic.jpg" alt="Light on the machine: idle process priority, 30 fps by default, and no drawing while the displays are off or every window is covered" width="820">

## Installing

Download the latest release from the
[Releases](https://github.com/kay-dutch/matrixdreams-scr/releases) page.

**Windows:** run **MatrixDreams-Setup-*version*.exe**. It installs for the
current user, with no administrator rights needed, and can make Matrix
Dreams the active screen saver. The installer is not code-signed, so
Windows warns that the publisher is unknown: choose **More info → Run
anyway**. The zip holds the bare `MatrixDreams.scr` instead (right-click
it → Install).

**macOS:** unzip **MatrixDreams.saver-*version*.zip** and double-click
`MatrixDreams.saver`; System Settings offers to install it, then pick
Matrix Dreams in System Settings > Wallpaper > Screen Saver. The bundle
is not notarized, so macOS may refuse it as from an unidentified
developer; clear the quarantine flag first:

```
xattr -dr com.apple.quarantine ~/Downloads/MatrixDreams.saver
```

**Options** (the Options button on macOS, Settings on Windows): choose what to display (any film-inspired look or the full showcase), enable or disable effects and set how often they occur, adjust the frame rate (30 FPS by default; 10 or 15 for lower resource usage, 60 for smoother animation at roughly twice the CPU cost, or Auto, which switches to 60 FPS only when something is moving and the computer has spare capacity), and choose which screens to use.

### From source

With [Rust](https://rustup.rs) installed:

**macOS:** `scripts/build-mac-saver.sh install` builds `dist/MatrixDreams.saver`
and copies it to `~/Library/Screen Savers`.

**Windows:** `powershell -ExecutionPolicy Bypass -File scripts\build-windows-scr.ps1 -Install`
builds `dist\MatrixDreams.scr` and installs it (to System32 from an
elevated prompt).

## Running it

```
cargo run --release -- --window            # one window; 1-4 pick the film, Space the next, s a snapshot
cargo run --release -- --test 3            # three windows as three monitors of one desktop
cargo run --release -- --dump out.png --film 1 --seconds 20
cargo run --release -- --dump desk.png --screens 1280x720+0+0,1280x720+0+720
```

## Recording a video

```
swiftc -O scripts/bgra2mp4.swift -o /tmp/bgra2mp4
cargo run --release -- --record - --film 1 --look trace --size 1920x1080 --seconds 30 \
  | /tmp/bgra2mp4 1920 1080 30 trace.mp4
```

Frames are rendered offscreen at exact times, so the video is smooth on any
machine, and faster than real time on most.

## Credits

The glyph atlases are Rezmason's (https://github.com/Rezmason/matrix,
MIT), whose careful study of the films this project builds on. See NOTICE.

[badge-licence]: https://img.shields.io/github/license/kay-dutch/matrixdreams-scr?style=for-the-badge&color=013220
[badge-rust]: https://img.shields.io/badge/Rust-%23000000.svg?style=for-the-badge&logo=rust&logoColor=white
[badge-release]: https://img.shields.io/github/v/release/kay-dutch/matrixdreams-scr?style=for-the-badge&color=013220&label=release
[badge-ci]: https://img.shields.io/github/actions/workflow/status/kay-dutch/matrixdreams-scr/release.yml?style=for-the-badge&label=build
[badge-platforms]: https://img.shields.io/badge/macOS%20%7C%20Windows-screen%20saver-3CC244?style=for-the-badge
