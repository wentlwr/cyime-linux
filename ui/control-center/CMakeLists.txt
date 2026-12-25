cmake_minimum_required(VERSION 3.21)
project(cyime-control-center VERSION 1.16.13 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 6.5 REQUIRED COMPONENTS Core Gui Network Qml Quick QuickControls2)
qt_standard_project_setup(REQUIRES 6.5)
qt_policy(SET QTP0004 NEW)

get_filename_component(CYIME_REPO_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../.." ABSOLUTE)
set(CYIME_SOURCE_DATA_DIR "${CYIME_REPO_ROOT}/data" CACHE PATH "CyIME data/ directory (themes)")
if(NOT EXISTS "${CYIME_SOURCE_DATA_DIR}/themes")
  message(WARNING "未找到 ${CYIME_SOURCE_DATA_DIR}/themes，主题选择器可能为空；运行时仍会尝试读取 CYIME_DATA_DIR 与安装目录。")
endif()

qt_add_executable(cyime-control-center
    src/main.cpp
    src/DaemonClient.cpp
    src/DaemonClient.h
    src/SettingsBridge.cpp
    src/SettingsBridge.h
    src/ThemeBridge.cpp
    src/ThemeBridge.h
    src/KeySpec.cpp
    src/KeySpec.h
    src/Paths.h
)

if(NOT DEFINED ENV{CYIME_PACKAGED})
    target_compile_definitions(cyime-control-center PRIVATE CYIME_SOURCE_DATA_DIR="${CYIME_SOURCE_DATA_DIR}")
endif()
target_include_directories(cyime-control-center PRIVATE src)
target_link_libraries(cyime-control-center PRIVATE
    Qt6::Core
    Qt6::Gui
    Qt6::Network
    Qt6::Qml
    Qt6::Quick
    Qt6::QuickControls2
)

qt_add_qml_module(cyime-control-center
    URI Cyime.ControlCenter
    VERSION 1.0
    QML_FILES
        qml/Main.qml
        qml/SettingsCard.qml
        qml/KeyCapture.qml
        qml/FeedbackBar.qml
        qml/CandidatePreview.qml
        qml/ThemedComboBox.qml
        qml/GeneralPage.qml
        qml/AppearancePage.qml
        qml/KeymapPage.qml
        qml/SpeechPage.qml
        qml/ModelsPage.qml
        qml/BackupPage.qml
        qml/DiagnosticsPage.qml
        qml/AboutPage.qml
)

qt_add_resources(cyime-control-center "cc_conf"
    PREFIX "/"
    FILES qtquickcontrols2.conf
)

include(GNUInstallDirs)
install(TARGETS cyime-control-center RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
set(CYIME_DESKTOP_FILE "${CYIME_REPO_ROOT}/packaging/desktop/cyime-control-center.desktop")
if(EXISTS "${CYIME_DESKTOP_FILE}")
    install(FILES "${CYIME_DESKTOP_FILE}"
        DESTINATION ${CMAKE_INSTALL_DATADIR}/applications)
endif()
if(EXISTS "${CYIME_SOURCE_DATA_DIR}/themes")
    install(DIRECTORY "${CYIME_SOURCE_DATA_DIR}/themes/"
        DESTINATION ${CMAKE_INSTALL_DATADIR}/cyime/themes
        FILES_MATCHING PATTERN "*.json")
endif()
