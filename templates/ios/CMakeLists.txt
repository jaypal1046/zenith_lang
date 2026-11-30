cmake_minimum_required(VERSION 3.22)
if(NOT CMAKE_HOST_SYSTEM_NAME STREQUAL "Darwin" OR NOT CMAKE_SYSTEM_NAME STREQUAL "iOS")
    message(FATAL_ERROR "Configure the iOS bundle on macOS with Xcode and CMAKE_SYSTEM_NAME=iOS.")
endif()
project(ZenithIOS LANGUAGES CXX OBJCXX)
include(ZenithSources.cmake)

add_executable(ZenithGame MACOSX_BUNDLE Launch.mm "${ZENITH_CPP}")
target_compile_features(ZenithGame PRIVATE cxx_std_17)
set_target_properties(ZenithGame PROPERTIES
    OBJCXX_STANDARD 17
    MACOSX_BUNDLE_INFO_PLIST "${CMAKE_CURRENT_SOURCE_DIR}/AppInfo.plist"
    MACOSX_BUNDLE_GUI_IDENTIFIER "${ZENITH_BUNDLE_ID}"
    XCODE_ATTRIBUTE_PRODUCT_BUNDLE_IDENTIFIER "${ZENITH_BUNDLE_ID}"
    XCODE_ATTRIBUTE_TARGETED_DEVICE_FAMILY "1,2"
)
target_compile_options(ZenithGame PRIVATE "$<$<COMPILE_LANGUAGE:OBJCXX>:-fobjc-arc>")
target_include_directories(ZenithGame PRIVATE "${ZENITH_SDK_ROOT}/include" "${ZENITH_PROJECT_DIR}/include")
target_link_libraries(ZenithGame PRIVATE "-framework UIKit" "-framework Foundation" "-framework CoreFoundation")
zenith_bundle_assets(ZenithGame)
