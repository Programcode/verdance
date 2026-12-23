# Verdance

An experimental planetary renderer and game engine for Windows and macOS, planned in Rust with wgpu.

The first milestone is a continuous trip from orbit to the surface of one planet. Pick a landmark, fly down, land, walk on uneven ground, and take off again. The same terrain should stay recognizable throughout the trip.

## Status

A rough planet draws from orbit to the ground. Expect stand-in art, missing pieces and daily changes.

## Reporting problems

[Open an issue](https://github.com/Programcode/verdance/issues/new/choose) and fill in the short form. For terrain or rendering, add the location and a screenshot if you can share it publicly. A maintainer adds the `engine` label once a report is ready to be worked on.

## Running it

You need a current stable Rust toolchain. `cargo run --release` opens a window. See [docs/architecture.md](docs/architecture.md) for headless captures and how the engine fits together.
