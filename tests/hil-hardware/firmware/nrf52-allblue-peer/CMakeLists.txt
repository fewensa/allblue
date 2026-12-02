cmake_minimum_required(VERSION 3.20.0)
find_package(Zephyr 4.1 REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(allblue_hil_peer)
target_sources(app PRIVATE src/main.c src/gatt_profiles.c)
