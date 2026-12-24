cmake_minimum_required(VERSION 3.22.1)
project(vidu_jni C)

set(VIDU_FFI_INCLUDE "${CMAKE_CURRENT_SOURCE_DIR}/../../../../../../crates/vidu-ffi/include")
set(VIDU_JNI_LIBS "${CMAKE_CURRENT_SOURCE_DIR}/../jniLibs/${ANDROID_ABI}")

add_library(vidu_ffi_prebuilt SHARED IMPORTED)
set_target_properties(vidu_ffi_prebuilt PROPERTIES
    IMPORTED_NO_SONAME TRUE
    IMPORTED_LOCATION "${VIDU_JNI_LIBS}/libvidu_ffi.so"
)

add_library(vidu_jni SHARED vidu_jni.c)
target_include_directories(vidu_jni PRIVATE "${VIDU_FFI_INCLUDE}")
target_link_libraries(vidu_jni vidu_ffi_prebuilt dl log)
target_link_options(vidu_jni PRIVATE "-Wl,-z,max-page-size=16384")
