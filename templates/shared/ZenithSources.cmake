get_filename_component(ZENITH_PROJECT_DIR "${CMAKE_CURRENT_SOURCE_DIR}/.." ABSOLUTE)

if(NOT ZENITH_COMPILER AND NOT "$ENV{ZENITH_COMPILER}" STREQUAL "")
    set(ZENITH_COMPILER "$ENV{ZENITH_COMPILER}")
endif()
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
    message(FATAL_ERROR "Zenith compiler was not found. Build it or set ZENITH_COMPILER.")
endif()

if(NOT ZENITH_SDK_ROOT AND NOT "$ENV{ZENITH_SDK_ROOT}" STREQUAL "")
    set(ZENITH_SDK_ROOT "$ENV{ZENITH_SDK_ROOT}")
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
    message(FATAL_ERROR "Set ZENITH_SDK_ROOT to the Zenith SDK directory.")
endif()

foreach(candidate IN ITEMS lib/main.zen src/main.zen main.zen)
    if(EXISTS "${ZENITH_PROJECT_DIR}/${candidate}")
        set(ZENITH_ENTRY "${ZENITH_PROJECT_DIR}/${candidate}")
        break()
    endif()
endforeach()
if(NOT ZENITH_ENTRY)
    message(FATAL_ERROR "Zenith entry point is missing.")
endif()

file(GLOB_RECURSE zenith_sources CONFIGURE_DEPENDS "${ZENITH_PROJECT_DIR}/lib/*.zen" "${ZENITH_PROJECT_DIR}/src/*.zen")
set(ZENITH_CPP "${CMAKE_CURRENT_BINARY_DIR}/zenith_main.cpp")
add_custom_command(
    OUTPUT "${ZENITH_CPP}"
    COMMAND "${ZENITH_COMPILER}" "${ZENITH_ENTRY}" -target cpp -o "${ZENITH_CPP}"
    WORKING_DIRECTORY "${ZENITH_PROJECT_DIR}"
    DEPENDS "${ZENITH_COMPILER}" "${ZENITH_ENTRY}" ${zenith_sources}
    VERBATIM
)
set_source_files_properties("${ZENITH_CPP}" PROPERTIES
    COMPILE_DEFINITIONS "main=zenith_game_main"
    COMPILE_OPTIONS "-Werror=return-type"
)

get_filename_component(project_slug "${ZENITH_PROJECT_DIR}" NAME)
string(TOLOWER "${project_slug}" project_slug)
string(REGEX REPLACE "[^a-z0-9-]" "-" project_slug "${project_slug}")
set(ZENITH_BUNDLE_ID "com.zenith.game.p-${project_slug}" CACHE STRING "Apple bundle identifier")

function(zenith_bundle_assets target)
    set(asset_root "${ZENITH_PROJECT_DIR}/assets")
    file(GLOB_RECURSE assets LIST_DIRECTORIES false CONFIGURE_DEPENDS "${asset_root}/*")
    foreach(asset IN LISTS assets)
        file(RELATIVE_PATH asset_path "${asset_root}" "${asset}")
        get_filename_component(asset_directory "${asset_path}" DIRECTORY)
        set_source_files_properties("${asset}" PROPERTIES
            MACOSX_PACKAGE_LOCATION "Resources/assets/${asset_directory}")
    endforeach()
    if(assets)
        target_sources("${target}" PRIVATE ${assets})
    endif()
endfunction()
