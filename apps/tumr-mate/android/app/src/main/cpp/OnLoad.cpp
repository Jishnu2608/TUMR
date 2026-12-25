// Tells React Native which native modules this app has: React Native's own ones and those of the
// libraries in CMakeLists.txt. Expo's modules register themselves in Kotlin.
#include <DefaultComponentsRegistry.h>
#include <DefaultTurboModuleManagerDelegate.h>
#include <FBReactNativeSpec.h>
#include <fbjni/fbjni.h>
#include <react/renderer/components/rngesturehandler_codegen/ComponentDescriptors.h>
#include <react/renderer/components/rnreanimated/ComponentDescriptors.h>
#include <react/renderer/components/rnscreens/ComponentDescriptors.h>
#include <react/renderer/components/safeareacontext/ComponentDescriptors.h>
#include <react/renderer/components/safeareacontext/RNCSafeAreaViewComponentDescriptor.h>
#include <rngesturehandler_codegen.h>
#include <rnreanimated.h>
#include <rnscreens.h>
#include <rnworklets.h>
#include <safeareacontext.h>

// Gesture Handler 3 has a detector of its own; Mate for Expo SDK 57 carries version 2
#if __has_include(<react/renderer/components/rngesturehandler_codegen/RNGestureHandlerDetectorComponentDescriptor.h>)
#define GESTURE_HANDLER_3
#endif

namespace facebook::react {

std::shared_ptr<TurboModule> javaModuleProvider(const std::string& name, const JavaTurboModule::InitParams& params) {
  // each library says whether the module is its own
  for (auto provider : {rngesturehandler_codegen_ModuleProvider, rnreanimated_ModuleProvider, rnscreens_ModuleProvider,
                        rnworklets_ModuleProvider, safeareacontext_ModuleProvider}) {
    if (auto module = provider(name, params)) return module;
  }
  return FBReactNativeSpec_ModuleProvider(name, params);
}

void registerComponents(std::shared_ptr<const ComponentDescriptorProviderRegistry> registry) {
  // from each library's react-native.config.js, else the names in its src/specs
  registry->add(concreteComponentDescriptorProvider<RNSFullWindowOverlayComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSScreenContainerComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSScreenNavigationContainerComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSScreenStackHeaderConfigComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSScreenStackHeaderSubviewComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSScreenStackComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSSearchBarComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSScreenComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSScreenFooterComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSScreenContentWrapperComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSModalScreenComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSTabsHostComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSSafeAreaViewComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSStackScreenComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSStackHeaderConfigComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSStackHeaderSubviewComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSFormSheetHostComponentDescriptor>());
#ifdef GESTURE_HANDLER_3
  registry->add(concreteComponentDescriptorProvider<RNGestureHandlerDetectorComponentDescriptor>());
#else
  registry->add(concreteComponentDescriptorProvider<RNGestureHandlerButtonComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNGestureHandlerRootViewComponentDescriptor>());
#endif
  registry->add(concreteComponentDescriptorProvider<REASharedTransitionBoundaryComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNCSafeAreaProviderComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNCSafeAreaViewComponentDescriptor>());
}

}  // namespace facebook::react

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM* vm, void*) {
  return facebook::jni::initialize(vm, [] {
    facebook::react::DefaultTurboModuleManagerDelegate::javaModuleProvider = &facebook::react::javaModuleProvider;
    facebook::react::DefaultComponentsRegistry::registerComponentDescriptorsFromEntryPoint = &facebook::react::registerComponents;
  });
}
