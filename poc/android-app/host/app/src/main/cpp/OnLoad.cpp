// POC-03: tells React Native which native modules this app has. React Native's own ones, and in a
// custom Mate also those of the projects it was built for (POC-17, autolinking.cpp).
// These hooks are static, so every ReactHost in a process shares one set of native modules.
#include <DefaultComponentsRegistry.h>
#include <DefaultTurboModuleManagerDelegate.h>
#include <FBReactNativeSpec.h>
#include <fbjni/fbjni.h>
#ifdef MATE_CUSTOM
#include <autolinking.h>
#endif

namespace facebook::react {

std::shared_ptr<TurboModule> javaModuleProvider(const std::string& name, const JavaTurboModule::InitParams& params) {
  if (auto module = FBReactNativeSpec_ModuleProvider(name, params)) return module;
#ifdef MATE_CUSTOM
  if (auto module = autolinking_ModuleProvider(name, params)) return module;
#endif
  return nullptr;
}

void registerComponents(std::shared_ptr<const ComponentDescriptorProviderRegistry> registry) {
#ifdef MATE_CUSTOM
  autolinking_registerProviders(registry);
#endif
}

}  // namespace facebook::react

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM* vm, void*) {
  return facebook::jni::initialize(vm, [] {
    facebook::react::DefaultTurboModuleManagerDelegate::javaModuleProvider = &facebook::react::javaModuleProvider;
    facebook::react::DefaultComponentsRegistry::registerComponentDescriptorsFromEntryPoint = &facebook::react::registerComponents;
  });
}
