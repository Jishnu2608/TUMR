package com.tumr.mate.engine

import android.app.Application
import android.content.Context
import android.content.ContextWrapper
import android.content.res.AssetManager
import android.content.res.Configuration
import android.content.res.Resources
import android.content.res.loader.ResourcesLoader
import android.content.res.loader.ResourcesProvider
import java.io.File

/** The `assets` in a project's folder: a Flutter project's images and fonts, an Expo project's `app.config`. */
internal fun assetsIn(folder: File) =
  ResourcesLoader().apply { addProvider(ResourcesProvider.loadFromDirectory(folder.path, null)) }

/** Mate's context with one project's own `assets` next to the APK's. */
internal class ProjectContext(app: Application, folder: File) : ContextWrapper(app) {
  private val projectResources: Resources = app.createConfigurationContext(Configuration()).resources.apply {
    addLoaders(assetsIn(folder))
  }

  override fun getResources() = projectResources

  override fun getAssets(): AssetManager = projectResources.assets

  /** `FlutterEngine` takes its assets from here. */
  override fun createPackageContext(packageName: String, flags: Int): Context = this
}
