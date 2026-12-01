cmake_minimum_required(VERSION 3.19)
project(ALLBlueConsumer LANGUAGES C CXX)

if(ALLBLUE_SDK_SOURCE)
    include(FetchContent)
    FetchContent_Declare(allblue SOURCE_DIR "${ALLBLUE_SDK_SOURCE}")
    FetchContent_MakeAvailable(allblue)
else()
    find_package(ALLBlue CONFIG REQUIRED)
endif()

add_executable(consumer main.cpp)
target_link_libraries(consumer PRIVATE ALLBlue::cpp ALLBlue::hid_cpp)
