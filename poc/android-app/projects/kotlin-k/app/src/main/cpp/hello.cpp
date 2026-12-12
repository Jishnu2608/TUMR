#include <jni.h>

extern "C" JNIEXPORT jstring JNICALL
Java_com_example_kotlink_Native_hello(JNIEnv* env, jobject) {
  return env->NewStringUTF("hello from K's C++");
}
