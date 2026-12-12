cmake_minimum_required(VERSION 3.22)
project(appmodules CXX)

# REACT_ANDROID_DIR: node_modules/react-native/ReactAndroid of the same React Native version
include(${REACT_ANDROID_DIR}/cmake-utils/folly-flags.cmake)
include(${REACT_ANDROID_DIR}/../ReactCommon/cmake-utils/react-native-flags.cmake)
find_package(ReactAndroid REQUIRED CONFIG)
find_package(fbjni REQUIRED CONFIG)

add_library(appmodules SHARED OnLoad.cpp)
target_compile_reactnative_options(appmodules PRIVATE)
target_compile_options(appmodules PRIVATE ${folly_FLAGS})
target_link_libraries(appmodules fbjni::fbjni ReactAndroid::jsi ReactAndroid::reactnative)
# Android 15 and newer may use 16 KB memory pages (found on the phone: Android warned about this file)
target_link_options(appmodules PRIVATE "-Wl,-z,max-page-size=16384")
