// POC-03: tells React Native which native modules this app has. Here: React Native's own ones only.
// These hooks are static, so every ReactHost in a process shares one set of native modules.
#include <DefaultTurboModuleManagerDelegate.h>
#include <FBReactNativeSpec.h>
#include <fbjni/fbjni.h>

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM* vm, void*) {
  return facebook::jni::initialize(vm, [] {
    facebook::react::DefaultTurboModuleManagerDelegate::javaModuleProvider =
        [](const std::string& name, const facebook::react::JavaTurboModule::InitParams& params) {
          return facebook::react::FBReactNativeSpec_ModuleProvider(name, params);
        };
  });
}
