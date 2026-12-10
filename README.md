<h1 align="center">
  <img src="docs/banner.png" alt="Matrix Dreams: the code rain, as a screen saver for macOS and Windows" width="820">
</h1>

The code rain of the Matrix films as a native screensaver for macOS and
Windows, written in Rust, made to look like the footage rather than like
the usual approximations, and built for several monitors: every screen
shows its part of one rain that covers the whole desktop.

**An unofficial fan project.** Matrix Dreams is a derivative work built on
open-source projects: Rezmason's [matrix](https://github.com/Rezmason/matrix)
(MIT) for the glyphs and much of the rain's look, Courier Prime and Orbitron (SIL Open
Font License) for the trace program's digits and the title, and the author's own NoSignal
and Drivey screensavers (MIT) for the screensaver shell (see NOTICE). It is
not affiliated with, endorsed by or connected to the Matrix films, their
makers, Warner Bros. or any other studio. "The Matrix" is a trademark of
Warner Bros. Entertainment Inc.

The four films' rain, numbered as the project numbers them:

| | |
|---|---|
| **1** | The Matrix (1999): taller glyphs, one flat green, few white heads, glyphs that switch together |
| **2** | The Matrix Reloaded (2003): the rain people remember, the default |
| **3** | The Matrix Revolutions (2003): as 2 |
| **4** | The Matrix Resurrections (2021): Andrew Glass's 135 glyphs, a cooler green |

Looks: the rain itself; the rain on an operator's CRT monitor (grille,
soft focus, afterglow); 1's trace program, where every screen traces a
phone number, then another, now and then (about every 16 minutes on the
whole desk) interrupted by SYSTEM FAILURE; the flight, where the rain
breaks up into 3D and the camera flies through it, across every screen,
before coming to rest before a new wall of rain; the same flight in 3's
golden light; both also in 3D all the time, flying on without ever
coming to rest; and 1's Neo-vision corridor, an endless corridor of code
walked slowly down, where now and then a woman in a red dress walks away
ahead, far off and faint. The showcase opens with the title and then
shows every look in turn, each raining in over the last, round and round.
Now and then an effect crosses the whole desk: an expanding square of
bright glyphs, thunder, a sweep of light.

It is meant to be light on the machine: it runs at idle priority, draws
30 frames a second by default, and draws nothing while the displays are
off or every window is covered.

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

**Options** (the Options button on macOS, Settings on Windows): what to
show (any film's look, or the showcase), effects on or off and how often,
the frame rate (30 by default; 10 or 15 lighter still, 60 smoother at
twice the CPU, or Auto: 60 only while something moves and the computer is
free), and which screens run it.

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
