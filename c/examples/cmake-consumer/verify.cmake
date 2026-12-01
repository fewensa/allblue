cmake_minimum_required(VERSION 3.19)

# Use private fixtures for all downloads, cache writes and generated pins.
# The same consumer must configure, link and execute in each resolution mode.
if(NOT IS_DIRECTORY "${sdk}/cmake" OR NOT EXISTS "${core}" OR NOT EXISTS "${hid}" OR
   NOT IS_ABSOLUTE "${work}" OR NOT work MATCHES "/resolver-test$")
    message(FATAL_ERROR "Run this integration test through CTest in a configured SDK build.")
endif()
file(REMOVE_RECURSE "${work}")
file(MAKE_DIRECTORY "${work}/mirror/v${version}" "${work}/local")
foreach(var IN ITEMS ALLBLUE_LIB_DIR ALLBLUE_BUILD_FROM_SOURCE ALLBLUE_OFFLINE ALLBLUE_MIRROR_URL)
    unset(ENV{${var}})
endforeach()
set(ENV{CARGO_BUILD_JOBS} 4)
set(ENV{ALLBLUE_CACHE_DIR} "${work}/cache")
set(consumer "${sdk}/examples/cmake-consumer")

function(run_consumer name)
    set(build "${work}/build-${name}")
    execute_process(COMMAND "${CMAKE_COMMAND}" -S "${consumer}" -B "${build}"
        "-DCMAKE_C_COMPILER=${cc}" "-DCMAKE_CXX_COMPILER=${cxx}"
        "-DCMAKE_C_FLAGS=${cflags}" "-DCMAKE_CXX_FLAGS=${cxxflags}"
        "-DCMAKE_EXE_LINKER_FLAGS=${ldflags}" ${ARGN} COMMAND_ERROR_IS_FATAL ANY)
    execute_process(COMMAND "${CMAKE_COMMAND}" --build "${build}" COMMAND_ERROR_IS_FATAL ANY)
    execute_process(COMMAND "${build}/consumer" COMMAND_ERROR_IS_FATAL ANY)
endfunction()

# Both source and release names are supported by local overrides.
configure_file("${core}" "${work}/local/liballblue.so" COPYONLY)
configure_file("${hid}" "${work}/local/liballblue_hid.so" COPYONLY)
run_consumer(local "-DALLBLUE_SDK_SOURCE=${sdk}" "-DALLBLUE_LIB_DIR=${work}/local"
             -DALLBLUE_BUILD_FROM_SOURCE=ON)

# Generate a small release from the same libraries. Pin the fixture SDK only.
set(fixture "${work}/source/c")
file(COPY "${sdk}/CMakeLists.txt" "${sdk}/cmake" "${sdk}/include" "${sdk}/pkgconfig" DESTINATION "${fixture}")
# Cargo may generate a lockfile; keep it in the test build directory.
file(COPY "${sdk}/../rust/Cargo.toml" "${sdk}/../rust/crates" DESTINATION "${work}/source/rust")
run_consumer(source "-DALLBLUE_SDK_SOURCE=${fixture}" -DALLBLUE_BUILD_FROM_SOURCE=ON)
set(CMAKE_SYSTEM_NAME Linux)
set(CMAKE_SYSTEM_PROCESSOR "${arch}")
include("${fixture}/cmake/FetchPrebuilt.cmake")
allblue_target_asset(target suffix)
foreach(pkg IN ITEMS allblue allblue-hid)
    string(REPLACE "-" "_" stem "${pkg}")
    set(payload "${work}/payload-${pkg}")
    set(asset "${pkg}-v${version}-${suffix}")
    configure_file("${work}/local/lib${stem}.so" "${payload}/lib/lib${stem}.so" COPYONLY)
    set(archive "${work}/mirror/v${version}/${asset}")
    execute_process(COMMAND "${CMAKE_COMMAND}" -E tar czf "${archive}" lib
        WORKING_DIRECTORY "${payload}" COMMAND_ERROR_IS_FATAL ANY)
    file(SHA256 "${archive}" sha)
    string(REGEX REPLACE "[^A-Za-z0-9]" "_" key "${asset}")
    file(APPEND "${fixture}/cmake/ALLBlueHashes.cmake" "set(ALLBLUE_HASH_${key} \"SHA256=${sha}\")\n")
endforeach()
set(ENV{ALLBLUE_MIRROR_URL} "file://${work}/mirror")
run_consumer(download "-DALLBLUE_SDK_SOURCE=${fixture}")
set(ENV{ALLBLUE_OFFLINE} 1)
run_consumer(warm "-DALLBLUE_SDK_SOURCE=${fixture}")

# Corrupt the warm core and the replacement archive. Never publish a bad payload.
unset(ENV{ALLBLUE_OFFLINE})
file(APPEND "${work}/cache/v${version}/allblue/${target}/lib/liballblue.so" "changed")
file(APPEND "${work}/mirror/v${version}/allblue-v${version}-${suffix}" "changed")
execute_process(COMMAND "${CMAKE_COMMAND}" -S "${consumer}" -B "${work}/bad"
    "-DALLBLUE_SDK_SOURCE=${fixture}" RESULT_VARIABLE rc OUTPUT_QUIET ERROR_VARIABLE diagnostic)
if(rc EQUAL 0 OR NOT diagnostic MATCHES "SHA-256 mismatch")
    message(FATAL_ERROR "Expected a SHA-256 rejection, got ${rc}: ${diagnostic}")
endif()
execute_process(COMMAND "${CMAKE_COMMAND}" --install "${work}/build-local" --prefix "${work}/stage"
                COMMAND_ERROR_IS_FATAL ANY)
run_consumer(installed "-DCMAKE_PREFIX_PATH=${work}/stage")
