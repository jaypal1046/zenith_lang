# iOS

Run `sh ios/build-simulator.sh` from the project root on a Mac with CMake, Xcode, and an installed iOS simulator runtime. The script generates `build/ios-simulator/ZenithIOS.xcodeproj` and builds the simulator bundle.

Open the generated project in Xcode for simulator launch and debugging. Edit `AppInfo.plist` for the app’s name and version. Set `ZENITH_BUNDLE_ID` through CMake to choose a bundle identifier. A physical-device build requires an iPhoneOS configuration and signing.

The UIKit starter opens a native window and runs the Zenith entry point in the background. The current iOS runtime uses a headless game loop, with rendering and touch input still pending.
