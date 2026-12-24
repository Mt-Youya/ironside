cmake_minimum_required(VERSION 3.16.0)
project(ironside_napi LANGUAGES C)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_C_EXTENSIONS OFF)

# Prebuilt Rust library produced for HarmonyOS (e.g. aarch64-unknown-linux-ohos -> arm64-v8a)
set(IRONSIDE_UI_LIB
    "${CMAKE_CURRENT_SOURCE_DIR}/../libs/${OHOS_ARCH}/libironside_ui.so"
    CACHE FILEPATH "Path to prebuilt libironside_ui.so for OHOS_ARCH"
)

add_library(ironside_ui SHARED IMPORTED)
set_target_properties(
    ironside_ui
    PROPERTIES IMPORTED_LOCATION "${IRONSIDE_UI_LIB}"
)

add_library(ironside_napi SHARED ironside_napi.c)

target_include_directories(
    ironside_napi
    PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/../../ios"
)

target_compile_options(
    ironside_napi
    PRIVATE -Wall -Wextra -Werror
)

target_link_libraries(
    ironside_napi
    PRIVATE
        ironside_ui
        ace_napi.z
        ace_ndk.z
)
