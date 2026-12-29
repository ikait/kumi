cmake_minimum_required(VERSION 3.22.1)

project(pine_native_bridge_sample)

add_library(pine_native_bridge_sample SHARED
    app/src/main/cpp/pine_native_bridge_sample.cpp)

if(PINE_NATIVE_PROFILE)
    target_compile_definitions(pine_native_bridge_sample PRIVATE PINE_NATIVE_PROFILE=1)
endif()

target_include_directories(pine_native_bridge_sample PRIVATE
    ${CMAKE_CURRENT_LIST_DIR}/../../../crates/pine-ffi/include)

if(NOT TARGET pine_ffi)
    if(NOT DEFINED PINE_FFI_LIB_DIR OR PINE_FFI_LIB_DIR STREQUAL "")
        message(FATAL_ERROR "Set PINE_FFI_LIB_DIR to the jniLibs directory containing ABI subdirectories")
    endif()
    add_library(pine_ffi SHARED IMPORTED)
    set_target_properties(pine_ffi PROPERTIES
        IMPORTED_LOCATION "${PINE_FFI_LIB_DIR}/${ANDROID_ABI}/libpine_ffi.so")
endif()

find_library(log-lib log)

target_link_libraries(pine_native_bridge_sample
    pine_ffi
    ${log-lib})
