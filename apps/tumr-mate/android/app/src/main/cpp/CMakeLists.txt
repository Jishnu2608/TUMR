cmake_minimum_required(VERSION 3.22)
project(appmodules CXX)

# REACT_ANDROID_DIR: node_modules/react-native/ReactAndroid of the same React Native version
include(${REACT_ANDROID_DIR}/cmake-utils/folly-flags.cmake)
include(${REACT_ANDROID_DIR}/../ReactCommon/cmake-utils/react-native-flags.cmake)
find_package(ReactAndroid REQUIRED CONFIG)
find_package(fbjni REQUIRED CONFIG)

# Android 15 and newer may use 16 KB memory pages
add_link_options("-Wl,-z,max-page-size=16384")
add_library(appmodules SHARED OnLoad.cpp)

# The libraries of React Native projects that Mate has (MATE-068). Not through their own
# CMakeLists.txt: that puts the whole path of every source into its object's name, more than Windows'
# 260 characters. The few sources are copied here instead; configure_file runs this again when one
# changes. `sources`: patterns inside the library; `includes`: folders, the first ones win.
function(add_react_native_library name module)
  cmake_parse_arguments(LIB "" "" "SOURCES;INCLUDES" ${ARGN})
  set(root ${MODULES_DIR}/${module})
  set(copies)
  set(folders)
  set(number 0)
  foreach(pattern ${LIB_SOURCES})
    file(GLOB sources CONFIGURE_DEPENDS ${root}/${pattern})
    foreach(source ${sources})
      get_filename_component(file ${source} NAME)
      get_filename_component(folder ${source} DIRECTORY)
      configure_file(${source} ${CMAKE_BINARY_DIR}/${name}/${number}/${file} COPYONLY)
      list(APPEND copies ${CMAKE_BINARY_DIR}/${name}/${number}/${file})
      list(APPEND folders ${folder})
    endforeach()
    math(EXPR number "${number} + 1")
  endforeach()
  if(NOT copies)
    message(FATAL_ERROR "${module}: no sources; its generateCodegenArtifactsFromSchema runs before this")
  endif()
  list(REMOVE_DUPLICATES folders)
  list(TRANSFORM LIB_INCLUDES PREPEND ${root}/)
  add_library(react_codegen_${name} SHARED ${copies})
  target_include_directories(react_codegen_${name} PUBLIC ${LIB_INCLUDES} PRIVATE ${folders})
  target_link_libraries(react_codegen_${name} fbjni::fbjni ReactAndroid::jsi ReactAndroid::reactnative)
  target_compile_reactnative_options(react_codegen_${name} PRIVATE)
  target_compile_options(react_codegen_${name} PRIVATE ${folly_FLAGS})
  target_link_libraries(appmodules react_codegen_${name})
endfunction()

set(GENERATED android/build/generated/source/codegen/jni)
set(COMPONENTS react/renderer/components)

# TMW-05: libraries that a custom Mate has in another version; parts.cmake adds them
set(MATE_REPLACED)
if(DEFINED MATE_CUSTOM)
  include(${MATE_CUSTOM}/replaced.cmake)
endif()

# what each library's own CMakeLists.txt names
add_react_native_library(safeareacontext react-native-safe-area-context
  SOURCES android/src/main/jni/*.cpp common/cpp/${COMPONENTS}/safeareacontext/*.cpp ${GENERATED}/*.cpp ${GENERATED}/${COMPONENTS}/safeareacontext/*.cpp
  INCLUDES ${GENERATED} ${GENERATED}/${COMPONENTS}/safeareacontext common/cpp common/cpp/${COMPONENTS}/safeareacontext android/src/main/jni)
add_react_native_library(rnscreens react-native-screens
  SOURCES android/src/main/jni/*.cpp common/cpp/${COMPONENTS}/rnscreens/*.cpp common/cpp/${COMPONENTS}/rnscreens/utils/*.cpp ${GENERATED}/${COMPONENTS}/rnscreens/*.cpp
  INCLUDES android/src/main/jni common/cpp ${GENERATED} ${GENERATED}/${COMPONENTS}/rnscreens)
add_react_native_library(rngesturehandler_codegen react-native-gesture-handler
  SOURCES shared/shadowNodes/${COMPONENTS}/rngesturehandler_codegen/*.cpp ${GENERATED}/*.cpp ${GENERATED}/${COMPONENTS}/rngesturehandler_codegen/*.cpp
  INCLUDES shared/shadowNodes ${GENERATED})
add_react_native_library(rnreanimated react-native-reanimated
  SOURCES Common/NativeView/*.cpp Common/NativeView/${COMPONENTS}/rnreanimated/*.cpp ${GENERATED}/*.cpp ${GENERATED}/${COMPONENTS}/rnreanimated/*.cpp
  INCLUDES Common/NativeView Common/NativeView/${COMPONENTS}/rnreanimated ${GENERATED} ${GENERATED}/${COMPONENTS}/rnreanimated)
add_react_native_library(rnworklets react-native-worklets
  SOURCES ${GENERATED}/*.cpp ${GENERATED}/${COMPONENTS}/rnworklets/*.cpp
  INCLUDES ${GENERATED})
add_react_native_library(rnsvg react-native-svg
  SOURCES android/src/main/jni/*.cpp common/cpp/${COMPONENTS}/rnsvg/*.cpp ${GENERATED}/${COMPONENTS}/rnsvg/*.cpp
  INCLUDES android/src/main/jni common/cpp ${GENERATED} ${GENERATED}/${COMPONENTS}/rnsvg)
target_compile_definitions(react_codegen_rnsvg PRIVATE REACT_NATIVE_MINOR_VERSION=${ReactAndroid_VERSION_MINOR})
add_react_native_library(RNCSlider @react-native-community/slider
  SOURCES common/cpp/${COMPONENTS}/RNCSlider/*.cpp ${GENERATED}/*.cpp ${GENERATED}/${COMPONENTS}/RNCSlider/*.cpp
  INCLUDES android/src/main/jni common/cpp ${GENERATED} ${GENERATED}/${COMPONENTS}/RNCSlider)
# all their C++ is generated
foreach(library "rnasyncstorage;@react-native-async-storage/async-storage" "RNDateTimePickerCGen;@react-native-community/datetimepicker"
                "RNCNetInfoSpec;@react-native-community/netinfo" "pagerview;react-native-pager-view" "RNCWebViewSpec;react-native-webview")
  list(GET library 0 name)
  list(GET library 1 module)
  if(NOT module IN_LIST MATE_REPLACED)
    add_react_native_library(${name} ${module}
      SOURCES ${GENERATED}/*.cpp ${GENERATED}/${COMPONENTS}/${name}/*.cpp
      INCLUDES ${GENERATED} ${GENERATED}/${COMPONENTS}/${name})
  endif()
endforeach()

# TMW-05: the modules of a custom Mate, written by `tumr mate build`
if(DEFINED MATE_CUSTOM)
  # what React Native's own app setup gives the modules' CMakeLists.txt
  add_library(jsi ALIAS ReactAndroid::jsi)
  add_library(reactnative ALIAS ReactAndroid::reactnative)
  add_library(fbjni ALIAS fbjni::fbjni)
  add_compile_options(${folly_FLAGS})
  include(${MATE_CUSTOM}/parts.cmake)
  target_sources(appmodules PRIVATE ${MATE_CUSTOM}/parts.cpp)
  target_include_directories(appmodules PRIVATE ${MATE_CUSTOM})
  target_compile_definitions(appmodules PRIVATE MATE_CUSTOM=1)
endif()

target_compile_reactnative_options(appmodules PRIVATE)
target_compile_options(appmodules PRIVATE ${folly_FLAGS})
target_link_libraries(appmodules fbjni::fbjni ReactAndroid::jsi ReactAndroid::reactnative)
