cmake_minimum_required(VERSION 3.16)
project(allblue_jni C)
set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_C_EXTENSIONS OFF)
if(NOT ANDROID)
    find_package(JNI REQUIRED)
endif()
add_library(allblue_jni SHARED runtime.c channel.c discovery.c advertisement.c callbacks.c hid.c hid_open.c loopback.c
    open_control.c access.c pairing.c custom_driver.c custom_gatt.c write_report.c discovery_state.c ble_open.c ble_capability.c
    net_args.c net_open.c net_discover.c net_results.c wifi_hotspot.c process_network.c accessory.c usb_hotplug.c)
target_include_directories(allblue_jni PRIVATE ${JNI_INCLUDE_DIRS} ../../../../../c/include)
target_link_libraries(allblue_jni PRIVATE ${CMAKE_DL_LIBS})
if(MSVC)
    target_compile_options(allblue_jni PRIVATE /W4)
else()
    target_compile_options(allblue_jni PRIVATE -Wall -Wextra -Wpedantic -Werror -Wno-unused-parameter)
endif()
if(BRIDGE_OUTPUT)
set_target_properties(allblue_jni PROPERTIES
    LIBRARY_OUTPUT_DIRECTORY "${BRIDGE_OUTPUT}"
    RUNTIME_OUTPUT_DIRECTORY "${BRIDGE_OUTPUT}"
    RUNTIME_OUTPUT_DIRECTORY_RELEASE "${BRIDGE_OUTPUT}"
    LIBRARY_OUTPUT_DIRECTORY_RELEASE "${BRIDGE_OUTPUT}")
endif()
