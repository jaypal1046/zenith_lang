cmake_minimum_required(VERSION 3.22.1)
project(ZenithAndroid LANGUAGES CXX)

if(NOT ANDROID)
    message(FATAL_ERROR "Use the Android NDK toolchain to configure this project.")
endif()

if(NOT ZENITH_PROJECT_DIR)
    get_filename_component(ZENITH_PROJECT_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../../../../.." ABSOLUTE)
endif()
file(TO_CMAKE_PATH "${ZENITH_PROJECT_DIR}" ZENITH_PROJECT_DIR)

if(NOT ZENITH_COMPILER)
    set(search_dir "${ZENITH_PROJECT_DIR}")
    while(TRUE)
        list(APPEND compiler_hints "${search_dir}" "${search_dir}/build")
        get_filename_component(parent_dir "${search_dir}" DIRECTORY)
        if(parent_dir STREQUAL search_dir)
            break()
        endif()
        set(search_dir "${parent_dir}")
    endwhile()
    find_program(ZENITH_COMPILER NAMES zenith HINTS ${compiler_hints} NO_CMAKE_FIND_ROOT_PATH)
endif()
if(NOT EXISTS "${ZENITH_COMPILER}")
    message(FATAL_ERROR "Zenith compiler is missing. Build the SDK or set ZENITH_COMPILER to its executable.")
endif()

if(NOT ZENITH_SDK_ROOT)
    get_filename_component(compiler_dir "${ZENITH_COMPILER}" DIRECTORY)
    foreach(candidate IN ITEMS "${compiler_dir}" "${compiler_dir}/..")
        if(EXISTS "${candidate}/include/zenith_runtime.h")
            set(ZENITH_SDK_ROOT "${candidate}")
            break()
        endif()
    endforeach()
endif()
if(NOT EXISTS "${ZENITH_SDK_ROOT}/include/zenith_runtime.h")
    message(FATAL_ERROR "Set ZENITH_SDK_ROOT to the Zenith SDK directory containing include/zenith_runtime.h.")
endif()
file(TO_CMAKE_PATH "${ZENITH_SDK_ROOT}" ZENITH_SDK_ROOT)

foreach(candidate IN ITEMS lib/main.zen src/main.zen main.zen)
    if(EXISTS "${ZENITH_PROJECT_DIR}/${candidate}")
        set(game_entry "${ZENITH_PROJECT_DIR}/${candidate}")
        break()
    endif()
endforeach()
if(NOT game_entry)
    message(FATAL_ERROR "Zenith game entry point is missing under ${ZENITH_PROJECT_DIR}.")
endif()

file(GLOB_RECURSE zenith_sources CONFIGURE_DEPENDS
    "${ZENITH_PROJECT_DIR}/lib/*.zen" "${ZENITH_PROJECT_DIR}/src/*.zen")
set(generated_source "${CMAKE_CURRENT_BINARY_DIR}/zenith_main.cpp")
add_custom_command(
    OUTPUT "${generated_source}"
    COMMAND "${ZENITH_COMPILER}" "${game_entry}" -target cpp -o "${generated_source}"
    WORKING_DIRECTORY "${ZENITH_PROJECT_DIR}"
    DEPENDS "${ZENITH_COMPILER}" "${game_entry}" ${zenith_sources}
    VERBATIM
)
set_source_files_properties("${generated_source}" PROPERTIES
    COMPILE_DEFINITIONS "main=zenith_android_main"
    COMPILE_OPTIONS "-Werror=return-type"
)

add_library(zenith_main SHARED NativeActivity.cpp "${generated_source}")
target_compile_features(zenith_main PRIVATE cxx_std_17)
target_include_directories(zenith_main PRIVATE "${ZENITH_SDK_ROOT}/include" "${ZENITH_PROJECT_DIR}/include")
target_link_libraries(zenith_main PRIVATE android log)
