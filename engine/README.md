# Zenith engine

The native game runtime lives in `include/zenith/game/` within this directory. It owns scenes, rendering, input, physics, audio, and the game window.

The repository-level `include/zenith/game/` headers forward to this implementation. Generated projects receive the implementation headers directly so their SDK copies work outside this checkout. The compiler and Studio have separate source directories.

Implementation headers are grouped under `include/zenith/game/` by subsystem.

| Folders | Responsibility |
| --- | --- |
| `core`, `platform`, `diagnostics` | Runtime services, window and system integration, development tools |
| `world`, `physics`, `input` | Scenes and entities, simulation, input devices |
| `rendering`, `effects`, `animation` | Rendering, visual effects, character animation |
| `assets`, `audio` | Asset loading, audio playback and processing |
| `gameplay`, `ui` | Gameplay systems and HUD components |

Use the flat `zenith/game/zenith_*.h` include paths in SDK consumers. These entry points also ship in generated projects.
