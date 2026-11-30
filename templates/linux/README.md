# Linux

For the Game and Package templates, run `sh linux/build.sh` from the project root on Linux. The script builds with the host C++17 toolchain and stages the executable and game assets in `build/linux`. From `build/linux`, run the executable named for your project. Use `zenith run -d linux` for the development run.

The current Linux game loop uses terminal output. The script locates Zenith in the project’s ancestor directories or on PATH. Set `ZENITH_COMPILER` to override it.

For the App template, run `zenith build -d linux --output-dir build/linux` from the project root to use the CLI build.
