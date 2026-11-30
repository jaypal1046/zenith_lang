# macOS

Run `sh mac/build-bundle.sh` from the project root on a Mac with CMake and the Xcode command-line tools. It translates the Zenith entry point and builds `build/mac/ZenithGame.app` with the project assets in its Resources folder.

Edit `Info.plist` for the app’s name and version. Set `ZENITH_BUNDLE_ID` through CMake to choose a bundle identifier. The template discovers Zenith and its shared SDK automatically, with `ZENITH_COMPILER` and `ZENITH_SDK_ROOT` available as overrides.

The current macOS game loop uses terminal output. Run `build/mac/ZenithGame.app/Contents/MacOS/ZenithGame` from Terminal to see it.
