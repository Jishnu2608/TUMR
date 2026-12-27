/**
 * What Flutter's own Gradle plugin gives the plugins of an app as `flutter` (TMW-05). A class of the
 * build itself: a plugin's Kotlin build script does not see one that is declared in another script.
 */
public class MateFlutterValues {
  private final int sdk;

  public MateFlutterValues(int sdk) {
    this.sdk = sdk;
  }

  public int getCompileSdkVersion() {
    return sdk;
  }

  public int getTargetSdkVersion() {
    return sdk;
  }

  public int getMinSdkVersion() {
    return 30;
  }

  public String getNdkVersion() {
    return "27.1.12297006";
  }

  public int getVersionCode() {
    return 1;
  }

  public String getVersionName() {
    return "1.0";
  }
}
