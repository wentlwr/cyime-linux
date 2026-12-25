cmake_minimum_required(VERSION 3.16)
project(cyime-ui LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_AUTOMOC ON)

if(NOT CMAKE_BUILD_TYPE AND NOT CMAKE_CONFIGURATION_TYPES)
    set(CMAKE_BUILD_TYPE RelWithDebInfo CACHE STRING "" FORCE)
endif()

include(GNUInstallDirs)

option(CYIME_UI_INSTALL_ADDON "Install the fcitx5 addon" ON)

find_package(Fcitx5Core REQUIRED)
find_package(Qt6 REQUIRED COMPONENTS Core Gui Qml Quick QuickControls2 Widgets)
find_package(PkgConfig QUIET)
set(CYIME_UI_WAYLAND OFF)
if(PkgConfig_FOUND)
    pkg_check_modules(WAYLAND_CLIENT QUIET IMPORTED_TARGET wayland-client)
    find_program(WAYLAND_SCANNER_EXECUTABLE NAMES wayland-scanner)
    if(WAYLAND_CLIENT_FOUND AND WAYLAND_SCANNER_EXECUTABLE)
        set(CYIME_UI_WAYLAND ON)
    endif()
endif()
message(STATUS "cyime-ui: Fcitx5Core ${Fcitx5Core_VERSION}, Qt6 ${Qt6_VERSION}, Wayland tracking ${CYIME_UI_WAYLAND}")

set(CYIME_UI_WAYLAND_SOURCES)
set(CYIME_UI_WAYLAND_HEADERS)
if(CYIME_UI_WAYLAND)
    set(CYIME_UI_PWM_XML "${CMAKE_CURRENT_SOURCE_DIR}/protocols/plasma-window-management.xml")
    set(CYIME_UI_PWM_HEADER "${CMAKE_CURRENT_BINARY_DIR}/plasma-window-management-client-protocol.h")
    set(CYIME_UI_PWM_SOURCE "${CMAKE_CURRENT_BINARY_DIR}/plasma-window-management-protocol.c")
    add_custom_command(
        OUTPUT "${CYIME_UI_PWM_HEADER}" "${CYIME_UI_PWM_SOURCE}"
        COMMAND "${WAYLAND_SCANNER_EXECUTABLE}" client-header
                "${CYIME_UI_PWM_XML}" "${CYIME_UI_PWM_HEADER}"
        COMMAND "${WAYLAND_SCANNER_EXECUTABLE}" private-code
                "${CYIME_UI_PWM_XML}" "${CYIME_UI_PWM_SOURCE}"
        DEPENDS "${CYIME_UI_PWM_XML}"
        VERBATIM
    )
    set(CYIME_UI_WAYLAND_SOURCES "${CYIME_UI_PWM_SOURCE}")
    set(CYIME_UI_WAYLAND_HEADERS "${CYIME_UI_PWM_HEADER}")
endif()

# fcitx5 loads UI addons from its own library directory, normally <prefix>/lib/fcitx5.
set(FCITX5_ADDON_DIR "${CMAKE_INSTALL_LIBDIR}/fcitx5" CACHE PATH "Install directory for fcitx5 addon modules")
set(FCITX5_ADDON_CONF_DIR "${CMAKE_INSTALL_DATADIR}/fcitx5/addon" CACHE PATH "Install directory for fcitx5 addon configuration")

get_filename_component(CYIME_QML_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../../ui/qml" ABSOLUTE)

get_filename_component(CYIME_SYMBOL_TSV
    "${CMAKE_CURRENT_SOURCE_DIR}/../../crates/cyime-core/resources/symbols.tsv"
    ABSOLUTE)
set(CYIME_QML_FILES
    Theme.qml
    CandidateList.qml
    CandidateBar.qml
    ExtendedPanel.qml
    SymbolPanel.qml
    DictationOverlay.qml
    qmldir
)

# The QML tree lives outside this directory, so embed it through an object library.
# Aliases keep the resource URLs flat: qrc:/cyime/ui/<file>.
add_library(cyime_ui_qml OBJECT)
set_target_properties(cyime_ui_qml PROPERTIES POSITION_INDEPENDENT_CODE ON)
target_link_libraries(cyime_ui_qml PRIVATE Qt6::Core)

set(CYIME_QML_ABS_FILES)
foreach(qml IN LISTS CYIME_QML_FILES)
    set(qml_path "${CYIME_QML_DIR}/${qml}")
    if(NOT EXISTS "${qml_path}")
        message(FATAL_ERROR "Missing QML file: ${qml_path}")
    endif()
    set_source_files_properties("${qml_path}" PROPERTIES QT_RESOURCE_ALIAS "${qml}")
    list(APPEND CYIME_QML_ABS_FILES "${qml_path}")
endforeach()
qt_add_resources(cyime_ui_qml "cyime_ui_qml"
    PREFIX "/cyime/ui"
    FILES ${CYIME_QML_ABS_FILES}
)

if(NOT EXISTS "${CYIME_SYMBOL_TSV}")
    message(FATAL_ERROR "Missing symbol data: ${CYIME_SYMBOL_TSV}")
endif()
add_library(cyime_ui_data OBJECT)
set_target_properties(cyime_ui_data PROPERTIES POSITION_INDEPENDENT_CODE ON)
target_link_libraries(cyime_ui_data PRIVATE Qt6::Core)
set_source_files_properties("${CYIME_SYMBOL_TSV}" PROPERTIES QT_RESOURCE_ALIAS "symbols.tsv")
qt_add_resources(cyime_ui_data "cyime_ui_data"
    PREFIX "/cyime/data"
    FILES "${CYIME_SYMBOL_TSV}"
)

add_library(cyime-ui MODULE
    cyime_ui.cpp
    cyime_ui.h
    wayland_window_tracker.cpp
    wayland_window_tracker.h
    symbol_data.cpp
    symbol_data.h
    theme_config.cpp
    theme_config.h
    ${CYIME_UI_WAYLAND_SOURCES}
    ${CYIME_UI_WAYLAND_HEADERS}
)
target_compile_definitions(cyime-ui PRIVATE
    CYIME_UI_QML_RESOURCE_PREFIX="/cyime/ui"
)
if(NOT DEFINED ENV{CYIME_PACKAGED})
    get_filename_component(CYIME_THEME_SOURCE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../../data/themes" ABSOLUTE)
    target_compile_definitions(cyime-ui PRIVATE CYIME_UI_SOURCE_THEME_DIR="${CYIME_THEME_SOURCE_DIR}")
endif()
target_link_libraries(cyime-ui PRIVATE
    Fcitx5::Core
    Qt6::Core
    Qt6::Gui
    Qt6::Quick
    Qt6::Qml
    Qt6::QuickControls2
    Qt6::Widgets
    cyime_ui_qml
    cyime_ui_data
)
if(CYIME_UI_WAYLAND)
    target_compile_definitions(cyime-ui PRIVATE CYIME_UI_HAVE_WAYLAND=1)
    target_include_directories(cyime-ui PRIVATE "${CMAKE_CURRENT_BINARY_DIR}")
    target_link_libraries(cyime-ui PRIVATE PkgConfig::WAYLAND_CLIENT)
endif()
# CMake adds the "lib" prefix for MODULE libraries, so OUTPUT_NAME cyime-ui gives
# libcyime-ui.so as referenced by Library=libcyime-ui in cyime-ui.conf.
set_target_properties(cyime-ui PROPERTIES
    OUTPUT_NAME "cyime-ui"
    INSTALL_RPATH "$ORIGIN"
)

if(CYIME_UI_INSTALL_ADDON)
    install(TARGETS cyime-ui LIBRARY DESTINATION "${FCITX5_ADDON_DIR}")
    install(FILES "${CMAKE_CURRENT_SOURCE_DIR}/../../packaging/fcitx5/cyime-ui.conf"
            DESTINATION "${FCITX5_ADDON_CONF_DIR}")
endif()
