# Verdance

An experimental planetary renderer and game engine for Windows and macOS, planned in Rust with wgpu.

The first milestone is a continuous trip from orbit to the surface of one planet. Pick a landmark, fly down, land, walk on uneven ground, and take off again. The same terrain should stay recognizable throughout the trip.

## Status

A rough planet draws from orbit to the ground. Expect stand-in art, missing pieces and daily changes.

## Reporting problems

[Open an issue](https://github.com/Programcode/verdance/issues/new/choose) and fill in the short form. For terrain or rendering, add the location and a screenshot if you can share it publicly. A maintainer adds the `engine` label once a report is ready to be worked on.

## Running it

You need a current stable Rust toolchain. `cargo run --release` opens a window. See [docs/architecture.md](docs/architecture.md) for headless captures and how the engine fits together.

| | Controller | Keyboard and mouse |
| --- | --- | --- |
| Look | Right stick | Mouse (click the window first, Escape lets go) |
| Move | Left stick | W A S D |
| Fly to the ringed place, or back to orbit when aiming at the sky | Hold A | Hold E or left mouse |
| Climb, descend | RT, LT | Space, C |
| Faster | LB or left stick click | Shift |
| Step out, get in | A | E |
| Jump | X | Space |
| Drop the course | B | Q or right mouse |

F11 switches to full screen. M turns the sound off and on. It is also silent while another window is in use.

The game keeps notes on how smoothly it ran in your last ten sessions, in `~/Library/Application Support/Verdance` on a Mac and `%LOCALAPPDATA%\Verdance` on Windows. They stay on your computer: nothing is sent anywhere.
