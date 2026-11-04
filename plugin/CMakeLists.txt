cmake_minimum_required(VERSION 3.21)
# Keep in sync with app/Cargo.toml (tools/build-release.ps1 checks it).
project(mixxxaccess VERSION 1.1.0 LANGUAGES CXX)

# Must match the Qt major/minor shipped with the targeted Mixxx release
# (Mixxx 2.5.x ships Qt 6.5.3). Our minor must be <= Mixxx's minor.
find_package(Qt6 6.5 REQUIRED COMPONENTS Core Gui Widgets Network Qml)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

# Mixxx ships its own (older) MSVC runtime DLLs next to mixxx.exe and those are
# what gets loaded into the process. Link the CRT statically so a newer
# toolset doesn't need runtime exports Mixxx's copy lacks.
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")

qt_add_plugin(mixxxaccess SHARED
    PLUGIN_TYPE generic
    CLASS_NAME MixxxAccessPlugin
)

target_sources(mixxxaccess PRIVATE
    src/plugin.cpp
    src/log.cpp
    src/log.h
    src/controls.cpp
    src/controls.h
    src/bridge.cpp
    src/bridge.h
    src/widgetinfo.cpp
    src/widgetinfo.h
    src/accessible.cpp
    src/accessible.h
    src/widgetkind.cpp
    src/widgetkind.h
    src/navigation.cpp
    src/formlabels.cpp
    src/formlabels.h
    src/navigation.h
)

# Version shown to users: "1.0" for 1.0.0, the full version otherwise.
if(PROJECT_VERSION_PATCH EQUAL 0)
    set(MIXXXACCESS_DISPLAY_VERSION "${PROJECT_VERSION_MAJOR}.${PROJECT_VERSION_MINOR}")
else()
    set(MIXXXACCESS_DISPLAY_VERSION "${PROJECT_VERSION}")
endif()
configure_file(src/version.rc.in "${CMAKE_CURRENT_BINARY_DIR}/version.rc" @ONLY)
target_sources(mixxxaccess PRIVATE "${CMAKE_CURRENT_BINARY_DIR}/version.rc")

target_link_libraries(mixxxaccess PRIVATE
    Qt6::Core Qt6::Gui Qt6::Widgets Qt6::Network Qt6::Qml)

target_compile_definitions(mixxxaccess PRIVATE QT_NO_CAST_FROM_ASCII QT_NO_URL_CAST_FROM_STRING)

if(MSVC)
    # /Zc:__cplusplus and /permissive- are required by Qt 6 headers.
    target_compile_options(mixxxaccess PRIVATE /utf-8 /Zc:__cplusplus /permissive-
        "/FI${CMAKE_CURRENT_SOURCE_DIR}/src/msvc_stdext_compat.h")
endif()

# Qt looks for generic plugins in <QT_PLUGIN_PATH>/generic. The generator
# expression stops multi-config generators from appending /Release.
set_target_properties(mixxxaccess PROPERTIES
    LIBRARY_OUTPUT_DIRECTORY "$<1:${CMAKE_BINARY_DIR}/plugins/generic>"
    RUNTIME_OUTPUT_DIRECTORY "$<1:${CMAKE_BINARY_DIR}/plugins/generic>"
)
