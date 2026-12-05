cmake_minimum_required(VERSION 3.16)
project(allblue_node LANGUAGES C)
add_library(allblue_node MODULE native/access.c native/accessory.c native/addon.c native/jobs.c native/open.c native/flow.c
  native/net.c native/net_discovery.c native/net_detail.c native/radio.c
  native/pairing.c native/open_control.c native/discovery_access.c native/discovery_state.c
  native/advertisement.c native/ble.c native/watch.c native/device.c native/lock.c native/lifetime.c
  native/write_report.c native/channel_state.c)
set_target_properties(allblue_node PROPERTIES C_STANDARD 11 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF
  PREFIX "" SUFFIX ".node" LIBRARY_OUTPUT_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}/build"
  LIBRARY_OUTPUT_DIRECTORY_RELEASE "${CMAKE_CURRENT_SOURCE_DIR}/build")
target_include_directories(allblue_node PRIVATE "${NODE_INCLUDE}" "${ALLBLUE_INCLUDE}" "${CMAKE_BINARY_DIR}")
target_compile_definitions(allblue_node PRIVATE NAPI_VERSION=8)
if(WIN32)
  find_library(NODE_LIBRARY node REQUIRED)
  target_link_libraries(allblue_node PRIVATE "${NODE_LIBRARY}")
elseif(APPLE)
  target_link_options(allblue_node PRIVATE "-undefined" "dynamic_lookup")
else()
  target_compile_definitions(allblue_node PRIVATE _POSIX_C_SOURCE=200809L)
endif()
if(NOT MSVC)
  target_compile_options(allblue_node PRIVATE -Wall -Wextra -Wpedantic -Werror)
elseif(CMAKE_C_COMPILER_ID STREQUAL "MSVC")
  target_compile_options(allblue_node PRIVATE /experimental:c11atomics)
endif()
