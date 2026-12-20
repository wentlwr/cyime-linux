cmake_minimum_required(VERSION 3.16)
project(cyime-ui VERSION 0.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_AUTOMOC ON)

if(NOT CMAKE_BUILD_TYPE AND NOT CMAKE_CONFIGURATION_TYPES)
    set(CMAKE_BUILD_TYPE RelWithDebInfo CACHE STRING "" FORCE)
endif()

include(GNUInstallDirs)

option(CYIME_UI_BUILD_TESTS "Build the Qt6 QML smoke test" ON)
option(CYIME_UI_INSTALL_ADDON "Install the fcitx5 addon" ON)

find_package(Fcitx5Core REQUIRED)
find_package(Qt6 REQUIRED COMPONENTS Core Gui Qml Quick QuickControls2 Widgets)
set(FCITX5_CORE_VERSION "")
find_package(PkgConfig QUIET)
if(PkgConfig_FOUND)
    pkg_search_module(FCITX5_PC QUIET Fcitx5Core)
    if(FCITX5_PC_VERSION)
        set(FCITX5_CORE_VERSION "${FCITX5_PC_VERSION}")
    endif()
endif()
if(NOT FCITX5_CORE_VERSION)
    set(FCITX5_CORE_VERSION "5.1.0")
endif()
message(STATUS "cyime-ui: Fcitx5Core ${FCITX5_CORE_VERSION}, Qt6 ${Qt6_VERSION}")

# fcitx5 loads UI addons from its own library directory, normally <prefix>/lib/fcitx5.
set(FCITX5_ADDON_DIR "${CMAKE_INSTALL_LIBDIR}/fcitx5" CACHE PATH "Install directory for fcitx5 addon modules")
set(FCITX5_ADDON_CONF_DIR "${CMAKE_INSTALL_DATADIR}/fcitx5/addon" CACHE PATH "Install directory for fcitx5 addon configuration")

get_filename_component(CYIME_QML_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../../ui/qml" ABSOLUTE)
get_filename_component(CYIME_THEME_SOURCE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../../data/themes" ABSOLUTE)

set(CYIME_QML_FILES
    Theme.qml
    CandidateList.qml
    CandidateBar.qml
    ExtendedPanel.qml
    DictationOverlay.qml
    qmldir
)

# The QML tree lives outside this directory, so embed it through an object library
# shared by the addon module and the smoke test. Aliases keep the resource URLs flat:
# qrc:/cyime/ui/<file>.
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

add_library(cyime-ui MODULE
    cyime_ui.cpp
    cyime_ui.h
    theme_config.cpp
    theme_config.h
)
target_compile_definitions(cyime-ui PRIVATE
    CYIME_UI_SOURCE_THEME_DIR="${CYIME_THEME_SOURCE_DIR}"
    CYIME_UI_QML_RESOURCE_PREFIX="/cyime/ui"
)
target_link_libraries(cyime-ui PRIVATE
    Fcitx5::Core
    Qt6::Core
    Qt6::Gui
    Qt6::Quick
    Qt6::Qml
    Qt6::QuickControls2
    Qt6::Widgets
    cyime_ui_qml
)
# CMake adds the "lib" prefix for MODULE libraries, so OUTPUT_NAME cyime-ui gives
# libcyime-ui.so as referenced by Library=libcyime-ui in cyime-ui.conf.
set_target_properties(cyime-ui PROPERTIES
    OUTPUT_NAME "cyime-ui"
    INSTALL_RPATH "$ORIGIN"
)

configure_file("${CMAKE_CURRENT_SOURCE_DIR}/cyime-ui.conf.in"
               "${CMAKE_CURRENT_BINARY_DIR}/cyime-ui.conf"
               @ONLY)

if(CYIME_UI_INSTALL_ADDON)
    install(TARGETS cyime-ui LIBRARY DESTINATION "${FCITX5_ADDON_DIR}")
    install(FILES "${CMAKE_CURRENT_BINARY_DIR}/cyime-ui.conf"
            DESTINATION "${FCITX5_ADDON_CONF_DIR}")
endif()

if(CYIME_UI_BUILD_TESTS)
    enable_testing()
    find_package(Qt6 QUIET COMPONENTS Test)
    add_executable(qml_smoke tests/qml_smoke.cpp)
    target_compile_definitions(qml_smoke PRIVATE
        CYIME_UI_SOURCE_THEME_DIR="${CYIME_THEME_SOURCE_DIR}"
    )
    target_link_libraries(qml_smoke PRIVATE
        cyime_ui_qml
        Qt6::Core
        Qt6::Gui
        Qt6::Qml
        Qt6::Quick
    )
    if(TARGET Qt6::Test)
        target_link_libraries(qml_smoke PRIVATE Qt6::Test)
        target_compile_definitions(qml_smoke PRIVATE CYIME_UI_HAVE_QTEST=1)
    endif()
    add_test(NAME qml_smoke COMMAND qml_smoke)
    set_tests_properties(qml_smoke PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen"
        PASS_REGULAR_EXPRESSION "qml_smoke: PASS"
    )
    add_executable(theme_config_test
        tests/theme_config_test.cpp
        theme_config.cpp
        theme_config.h
    )
    target_include_directories(theme_config_test PRIVATE
        "${CMAKE_CURRENT_SOURCE_DIR}"
    )
    target_link_libraries(theme_config_test PRIVATE Qt6::Core)
    add_test(NAME theme_config_test COMMAND theme_config_test)
    set_tests_properties(theme_config_test PROPERTIES
        PASS_REGULAR_EXPRESSION "theme_config_test: PASS"
    )
endif()
