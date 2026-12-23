# Verdance

An experimental planetary renderer and game engine for Windows and macOS, planned in Rust with wgpu.

The first milestone is a continuous trip from orbit to the surface of one planet. Pick a landmark, fly down, land, walk on uneven ground, and take off again. The same terrain should stay recognizable throughout the trip.

## Status

A rough planet draws from orbit to the ground. Expect stand-in art, missing pieces and daily changes.

## Reporting problems

For a bug, include the build or commit, what you did, and what you expected to happen. For terrain or rendering issues, include a location and screenshot if you can share them publicly.

## Running it

You need a current stable Rust toolchain. `cargo run --release` opens a window. See [docs/architecture.md](docs/architecture.md) for headless captures and how the engine fits together.
