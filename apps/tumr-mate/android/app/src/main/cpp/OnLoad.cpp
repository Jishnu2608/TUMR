// Tells React Native which native modules this app has: React Native's own ones. Expo's modules
// register themselves in Kotlin.
#include <DefaultComponentsRegistry.h>
#include <DefaultTurboModuleManagerDelegate.h>
#include <FBReactNativeSpec.h>
#include <fbjni/fbjni.h>

namespace facebook::react {

std::shared_ptr<TurboModule> javaModuleProvider(const std::string& name, const JavaTurboModule::InitParams& params) {
  return FBReactNativeSpec_ModuleProvider(name, params);
}

void registerComponents(std::shared_ptr<const ComponentDescriptorProviderRegistry>) {}

}  // namespace facebook::react

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM* vm, void*) {
  return facebook::jni::initialize(vm, [] {
    facebook::react::DefaultTurboModuleManagerDelegate::javaModuleProvider = &facebook::react::javaModuleProvider;
    facebook::react::DefaultComponentsRegistry::registerComponentDescriptorsFromEntryPoint = &facebook::react::registerComponents;
  });
}
