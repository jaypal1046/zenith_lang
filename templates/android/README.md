# Android

Open this folder in Android Studio or run the included Gradle Wrapper. Install Android SDK Platform 36, SDK Build Tools 35.0.0, NDK 28.2.13676358, and CMake 3.22.1 using the SDK Manager. Gradle requires JDK 17 or newer.

From this folder on Windows, run `.\gradlew.bat assembleDebug`. On macOS or Linux, run `sh gradlew assembleDebug`. The debug APK is written to `../build/android/app/outputs/apk/debug/app-debug.apk`. Use `bundleRelease` to build a release bundle and configure signing for distribution.

Gradle uses CMake to translate the Zenith entry point and compile against the shared SDK for ARM64 devices and x86-64 emulators. Zenith is discovered from the project’s ancestor directories or PATH. If needed, set `ZENITH_COMPILER` to the compiler executable and `ZENITH_SDK_ROOT` to the SDK directory. The Gradle properties `zenithCompiler` and `zenithSdkDir` are equivalent.

Set the application ID and version in `app/build.gradle`. Edit the launcher name, theme, and icon under `app/src/main/res/`. Add any permissions your app needs in `app/src/main/AndroidManifest.xml`.

The NativeActivity starts the current Zenith Android runtime and reports output to Logcat under `ZenithAndroid`. The runtime currently uses a headless game loop. On-screen game rendering, touch input, and reading game assets from the installed APK require runtime support.
