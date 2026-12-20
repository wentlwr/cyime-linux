cmake_minimum_required(VERSION 3.16)
project(fcitx5-cyime LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

find_package(Fcitx5Core REQUIRED)
find_package(PkgConfig REQUIRED)
pkg_check_modules(JSONC REQUIRED json-c)

set(FCITX5_ADDON_DIR "${CMAKE_INSTALL_PREFIX}/lib/fcitx5" CACHE PATH
    "Install directory for fcitx5 addon shared libraries")
set(FCITX5_ADDON_CONF_DIR "${CMAKE_INSTALL_PREFIX}/share/fcitx5/addon" CACHE PATH
    "Install directory for fcitx5 addon configuration files")

# Path of the Rust core staticlib (built by `cargo build -p cyime-core --features ffi`).
# May be overridden with -DCYIME_CORE_STATICLIB=/path/to/libcyime_core.a.
set(CYIME_CORE_STATICLIB "" CACHE FILEPATH "Path to libcyime_core.a")
if(NOT CYIME_CORE_STATICLIB AND DEFINED ENV{CYIME_CORE_STATICLIB} AND EXISTS "$ENV{CYIME_CORE_STATICLIB}")
  set(CYIME_CORE_STATICLIB "$ENV{CYIME_CORE_STATICLIB}")
endif()
if(NOT CYIME_CORE_STATICLIB)
  set(_cargo_candidates "")
  if(DEFINED ENV{CARGO_TARGET_DIR} AND NOT "$ENV{CARGO_TARGET_DIR}" STREQUAL "")
    list(APPEND _cargo_candidates
      "$ENV{CARGO_TARGET_DIR}/release/libcyime_core.a"
      "$ENV{CARGO_TARGET_DIR}/debug/libcyime_core.a")
  endif()
  foreach(_candidate
      ${_cargo_candidates}
      "${CMAKE_CURRENT_SOURCE_DIR}/../../target-work/addon/release/libcyime_core.a"
      "${CMAKE_CURRENT_SOURCE_DIR}/../../target-work/addon/debug/libcyime_core.a"
      "${CMAKE_CURRENT_SOURCE_DIR}/../../target/release/libcyime_core.a"
      "${CMAKE_CURRENT_SOURCE_DIR}/../../target/debug/libcyime_core.a")
    if(EXISTS "${_candidate}")
      set(CYIME_CORE_STATICLIB "${_candidate}")
      break()
    endif()
  endforeach()
endif()
if(NOT EXISTS "${CYIME_CORE_STATICLIB}")
  message(FATAL_ERROR
    "libcyime_core.a not found. Build it first: "
    "cargo build --release -p cyime-core --features ffi "
    "(or pass -DCYIME_CORE_STATICLIB=/abs/path/libcyime_core.a, or export CARGO_TARGET_DIR)")
endif()
message(STATUS "CyIME core staticlib: ${CYIME_CORE_STATICLIB}")

set(CYIME_CORE_LINK_LIBS "${CYIME_CORE_STATICLIB}" dl m pthread)

add_library(cyime MODULE
  cyime_addon.cpp
  cyime_engine.cpp
  cyime_ipc.cpp)
target_include_directories(cyime PRIVATE
  "${CMAKE_CURRENT_SOURCE_DIR}"
  ${Fcitx5Core_INCLUDE_DIRS}
  ${JSONC_INCLUDE_DIRS})
target_compile_options(cyime PRIVATE ${JSONC_CFLAGS_OTHER} -Wall -Wextra)
target_link_directories(cyime PRIVATE ${JSONC_LIBRARY_DIRS})
target_link_libraries(cyime PRIVATE
  Fcitx5::Core
  ${JSONC_LIBRARIES}
  ${CYIME_CORE_LINK_LIBS})
target_link_options(cyime PRIVATE
  "-Wl,--exclude-libs,ALL"
  "-Wl,--no-undefined")
set_target_properties(cyime PROPERTIES
  PREFIX "lib"
  OUTPUT_NAME "cyime")

install(TARGETS cyime
  LIBRARY DESTINATION "${FCITX5_ADDON_DIR}")
install(FILES cyime.conf
  DESTINATION "${FCITX5_ADDON_CONF_DIR}")

# Minimal smoke test (no fcitx5 runtime needed).
add_executable(cyime_engine_smoke
  tests/engine_smoke.cpp
  cyime_engine.cpp)
target_include_directories(cyime_engine_smoke PRIVATE
  "${CMAKE_CURRENT_SOURCE_DIR}"
  ${JSONC_INCLUDE_DIRS})
target_compile_options(cyime_engine_smoke PRIVATE ${JSONC_CFLAGS_OTHER} -Wall -Wextra)
target_link_directories(cyime_engine_smoke PRIVATE ${JSONC_LIBRARY_DIRS})
target_link_libraries(cyime_engine_smoke PRIVATE
  ${JSONC_LIBRARIES}
  ${CYIME_CORE_LINK_LIBS})

add_executable(cyime_ipc_smoke
  tests/ipc_smoke.cpp
  cyime_ipc.cpp)
target_include_directories(cyime_ipc_smoke PRIVATE
  "${CMAKE_CURRENT_SOURCE_DIR}"
  ${JSONC_INCLUDE_DIRS})
target_compile_options(cyime_ipc_smoke PRIVATE ${JSONC_CFLAGS_OTHER} -Wall -Wextra)
target_link_directories(cyime_ipc_smoke PRIVATE ${JSONC_LIBRARY_DIRS})
target_link_libraries(cyime_ipc_smoke PRIVATE
  ${JSONC_LIBRARIES}
  pthread)

enable_testing()
add_test(NAME cyime_engine_smoke COMMAND cyime_engine_smoke)
add_test(NAME cyime_ipc_smoke COMMAND cyime_ipc_smoke)
