// Tells React Native which native modules this app has: React Native's own ones and those of the
// libraries in CMakeLists.txt. Expo's modules register themselves in Kotlin.
#include <DefaultComponentsRegistry.h>
#include <DefaultTurboModuleManagerDelegate.h>
#include <FBReactNativeSpec.h>
#include <fbjni/fbjni.h>
#ifndef MATE_CUSTOM
#include <react/renderer/components/rngesturehandler_codegen/ComponentDescriptors.h>
#include <react/renderer/components/rnreanimated/ComponentDescriptors.h>
#include <react/renderer/components/rnscreens/ComponentDescriptors.h>
#include <react/renderer/components/safeareacontext/ComponentDescriptors.h>
#include <react/renderer/components/safeareacontext/RNCSafeAreaViewComponentDescriptor.h>
#include <react/renderer/components/RNCSlider/ComponentDescriptors.h>
#include <react/renderer/components/RNCWebViewSpec/ComponentDescriptors.h>
#include <react/renderer/components/pagerview/ComponentDescriptors.h>
#include <react/renderer/components/rnsvg/ComponentDescriptors.h>
#include <RNCNetInfoSpec.h>
#include <RNCSlider.h>
#include <RNCWebViewSpec.h>
#include <RNDateTimePickerCGen.h>
#include <pagerview.h>
#include <rnasyncstorage.h>
#include <rngesturehandler_codegen.h>
#include <rnreanimated.h>
#include <rnscreens.h>
#include <rnsvg.h>
#include <rnworklets.h>
#include <safeareacontext.h>

// Gesture Handler 3 has a detector of its own; Mate for Expo SDK 57 carries version 2
#if __has_include(<react/renderer/components/rngesturehandler_codegen/RNGestureHandlerDetectorComponentDescriptor.h>)
#define GESTURE_HANDLER_3
#endif
#endif

namespace facebook::react {

#ifdef MATE_CUSTOM
// parts.cpp, written by `tumr mate build`: the libraries of a custom Mate, in its projects' versions
std::shared_ptr<TurboModule> customModuleProvider(const std::string& name, const JavaTurboModule::InitParams& params);
void registerCustomComponents(std::shared_ptr<const ComponentDescriptorProviderRegistry> registry);
#endif

std::shared_ptr<TurboModule> javaModuleProvider(const std::string& name, const JavaTurboModule::InitParams& params) {
#ifdef MATE_CUSTOM
  if (auto module = customModuleProvider(name, params)) return module;
#else
  // each library says whether the module is its own
  for (auto provider : {RNCNetInfoSpec_ModuleProvider, RNCSlider_ModuleProvider, RNCWebViewSpec_ModuleProvider,
                        RNDateTimePickerCGen_ModuleProvider, pagerview_ModuleProvider, rnasyncstorage_ModuleProvider,
                        rngesturehandler_codegen_ModuleProvider, rnreanimated_ModuleProvider, rnscreens_ModuleProvider,
                        rnsvg_ModuleProvider, rnworklets_ModuleProvider, safeareacontext_ModuleProvider}) {
    if (auto module = provider(name, params)) return module;
  }
#endif
  return FBReactNativeSpec_ModuleProvider(name, params);
}

void registerComponents(std::shared_ptr<const ComponentDescriptorProviderRegistry> registry) {
#ifdef MATE_CUSTOM
  registerCustomComponents(registry);
#else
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
  registry->add(concreteComponentDescriptorProvider<RNCSliderComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNCViewPagerComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNCWebViewComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGCircleComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGClipPathComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGDefsComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGFeBlendComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGFeColorMatrixComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGFeCompositeComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGFeFloodComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGFeGaussianBlurComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGFeMergeComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGFeOffsetComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGFilterComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGEllipseComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGForeignObjectComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGGroupComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGImageComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGLinearGradientComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGLineComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGMarkerComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGMaskComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGPathComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGPatternComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGRadialGradientComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGRectComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGSvgViewAndroidComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGSymbolComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGTextComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGTextPathComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGTSpanComponentDescriptor>());
  registry->add(concreteComponentDescriptorProvider<RNSVGUseComponentDescriptor>());
#endif
}

}  // namespace facebook::react

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM* vm, void*) {
  return facebook::jni::initialize(vm, [] {
    facebook::react::DefaultTurboModuleManagerDelegate::javaModuleProvider = &facebook::react::javaModuleProvider;
    facebook::react::DefaultComponentsRegistry::registerComponentDescriptorsFromEntryPoint = &facebook::react::registerComponents;
  });
}
