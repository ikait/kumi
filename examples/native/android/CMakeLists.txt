cmake_minimum_required(VERSION 3.22.1)

project(kumi_native_bridge_sample)

add_library(kumi_native_bridge_sample SHARED
    app/src/main/cpp/kumi_native_bridge_sample.cpp)

if(KUMI_NATIVE_PROFILE)
    target_compile_definitions(kumi_native_bridge_sample PRIVATE KUMI_NATIVE_PROFILE=1)
endif()

target_include_directories(kumi_native_bridge_sample PRIVATE
    ${CMAKE_CURRENT_LIST_DIR}/../../../crates/kumi-ffi/include)

if(NOT TARGET kumi_ffi)
    if(NOT DEFINED KUMI_FFI_LIB_DIR OR KUMI_FFI_LIB_DIR STREQUAL "")
        message(FATAL_ERROR "Set KUMI_FFI_LIB_DIR to the jniLibs directory containing ABI subdirectories")
    endif()
    add_library(kumi_ffi SHARED IMPORTED)
    set_target_properties(kumi_ffi PROPERTIES
        IMPORTED_LOCATION "${KUMI_FFI_LIB_DIR}/${ANDROID_ABI}/libkumi_ffi.so")
endif()

find_library(log-lib log)

target_link_libraries(kumi_native_bridge_sample
    kumi_ffi
    ${log-lib})
