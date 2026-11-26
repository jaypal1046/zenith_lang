# Zenith Documentation

Zenith is a code-first game SDK and language. Start with game examples; use subsystem guides when working on compiler or runtime code.

After building the compiler, run `python scripts/build_docs.py` from the repository root and open `build/docs-site/index.html`. Follow the 2D token collection and first 3D scene tutorials, or browse the language guides, game systems, development and deployment, and troubleshooting. The site generates its Scene signature index and source catalogs from the compiler, game headers, and examples in your checkout.

## Getting started

- [Engine guide](ENGINE_GUIDE.md)
- [Project overview and commands](../README.md)
- [Installation](getting-started/installation.md)
- [Quick start](getting-started/quickstart.md)
- [Game SDK examples](../examples/game_sdk/README.md)
- [Cookbook](cookbook/README.md)

## Language and runtime

- [Language syntax](features/01_core_language_syntax.md)
- [Compiler and code generation](features/02_compiler_and_codegen.md)
- [Game engine and ECS](features/04_game_engine_ecs.md)
- [Asset pipeline](features/05_asset_pipeline.md)
- [Standard library and FFI](features/06_stdlib_and_ffi.md)
- [Compiler architecture](../ARCHITECTURE_GUIDE.md)
- [Subsystem guide](ZENITH_PROGRAMMING_AND_CONTROL_GUIDE.md)
- [Implementation summary](../IMPLEMENTATION_SUMMARY.md)

## Tools and development

- [SDK input verification and remaining control checks](SDK_INPUT_VERIFICATION.md)
- [CLI and LSP](features/07_tooling_cli_lsp.md)
- [Tools](../tools/README.md)
- [CLI helper](../tools/README_CLI.md)
- [VS Code extension](../editors/vscode/extension/README.md)
- [Contributing](../CONTRIBUTING.md)

## Project direction

- [Game SDK direction](../plan/game_sdk_pivot.md)
- [Action plan](../plan/action_plan.md)
- [Feature roadmap](../plan/zenith_feature_roadmap.md)
