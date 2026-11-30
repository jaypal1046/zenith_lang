cmake_minimum_required(VERSION 3.22)
if(NOT CMAKE_HOST_SYSTEM_NAME STREQUAL "Darwin")
    message(FATAL_ERROR "Build the macOS bundle on a Mac with the Xcode command-line tools.")
endif()
project(ZenithMac LANGUAGES CXX)
include(ZenithSources.cmake)
find_package(Threads REQUIRED)

add_executable(ZenithGame MACOSX_BUNDLE Launch.cpp "${ZENITH_CPP}")
target_compile_features(ZenithGame PRIVATE cxx_std_17)
set_target_properties(ZenithGame PROPERTIES
    MACOSX_BUNDLE_INFO_PLIST "${CMAKE_CURRENT_SOURCE_DIR}/Info.plist"
    MACOSX_BUNDLE_GUI_IDENTIFIER "${ZENITH_BUNDLE_ID}"
)
target_include_directories(ZenithGame PRIVATE "${ZENITH_SDK_ROOT}/include" "${ZENITH_PROJECT_DIR}/include")
target_link_libraries(ZenithGame PRIVATE Threads::Threads "-framework CoreFoundation")
zenith_bundle_assets(ZenithGame)
