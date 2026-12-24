package com.tumr.mate.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

// TUMR's Studio / Signal colours (webapp/frontend/design-system/tokens.css)
private val Ink = Color(0xFF20252B)
private val Porcelain = Color(0xFFF2F0EA)

private val Light = lightColorScheme(
  primary = Color(0xFF4263EB), onPrimary = Color.White,
  background = Porcelain, onBackground = Ink,
  surface = Color.White, onSurface = Ink, onSurfaceVariant = Color(0xFF626970),
  surfaceContainer = Color.White, outlineVariant = Color(0xFFD8D5CC),
  error = Color(0xFFA8261B), errorContainer = Color(0xFFF7E0DC), onErrorContainer = Ink,
)

private val Dark = darkColorScheme(
  primary = Color(0xFF9DAEF7), onPrimary = Ink,
  background = Ink, onBackground = Porcelain,
  surface = Color(0xFF2C333B), onSurface = Porcelain, onSurfaceVariant = Color(0xFFB6BBC0),
  surfaceContainer = Color(0xFF2C333B), outlineVariant = Color(0xFF41474E),
  error = Color(0xFFF4978E), errorContainer = Color(0xFF4B2A29), onErrorContainer = Porcelain,
)

@Composable
fun MateTheme(content: @Composable () -> Unit) =
  MaterialTheme(colorScheme = if (isSystemInDarkTheme()) Dark else Light, content = content)
