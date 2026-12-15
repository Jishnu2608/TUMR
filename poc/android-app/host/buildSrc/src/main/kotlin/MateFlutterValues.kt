/**
 * POC-17: the values Flutter's Gradle plugin gives every plugin as `flutter.…`. A custom Mate does
 * not use that plugin (it would also build a Flutter app), so it offers the same names itself.
 */
open class MateFlutterValues {
  val compileSdkVersion = 37
  val targetSdkVersion = 37
  val minSdkVersion = 24
  val ndkVersion = "27.1.12297006"
  val versionCode = 1
  val versionName = "1.0"
}
