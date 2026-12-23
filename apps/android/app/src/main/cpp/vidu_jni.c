#include <jni.h>
#include <android/native_window_jni.h>
#include <stdint.h>
#include "vidu.h"

/* Complete JNI glue bridging ViduBridge.kt to libvidu_ffi.so */

JNIEXPORT jlong JNICALL
Java_app_vidu_player_ViduBridge_create(JNIEnv *env, jobject thiz, jint profile, jboolean audioOnly, jboolean forceMock) {
    (void)env; (void)thiz;
    return (jlong)(uintptr_t)vidu_create((int32_t)profile, audioOnly ? 1 : 0, forceMock ? 1 : 0);
}

JNIEXPORT void JNICALL
Java_app_vidu_player_ViduBridge_destroy(JNIEnv *env, jobject thiz, jlong handle) {
    (void)env; (void)thiz;
    vidu_destroy((ViduHandle *)(uintptr_t)handle);
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_open(JNIEnv *env, jobject thiz, jlong handle, jstring uri) {
    (void)thiz;
    if (!uri) return VIDU_ERR_NULL;
    const char *cstr = (*env)->GetStringUTFChars(env, uri, NULL);
    if (!cstr) return VIDU_ERR_UTF8;
    int32_t rc = vidu_open((ViduHandle *)(uintptr_t)handle, cstr);
    (*env)->ReleaseStringUTFChars(env, uri, cstr);
    return rc;
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_playPause(JNIEnv *env, jobject thiz, jlong handle) {
    (void)env; (void)thiz;
    return vidu_toggle_pause((ViduHandle *)(uintptr_t)handle);
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_stop(JNIEnv *env, jobject thiz, jlong handle) {
    (void)env; (void)thiz;
    return vidu_stop((ViduHandle *)(uintptr_t)handle);
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_seekAbsolute(JNIEnv *env, jobject thiz, jlong handle, jdouble seconds) {
    (void)env; (void)thiz;
    return vidu_seek_absolute((ViduHandle *)(uintptr_t)handle, seconds);
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_seekRelative(JNIEnv *env, jobject thiz, jlong handle, jdouble deltaSeconds) {
    (void)env; (void)thiz;
    return vidu_seek_relative((ViduHandle *)(uintptr_t)handle, deltaSeconds);
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_setVolume(JNIEnv *env, jobject thiz, jlong handle, jdouble volume) {
    (void)env; (void)thiz;
    return vidu_set_volume((ViduHandle *)(uintptr_t)handle, volume);
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_setSpeed(JNIEnv *env, jobject thiz, jlong handle, jdouble speed) {
    (void)env; (void)thiz;
    return vidu_set_speed((ViduHandle *)(uintptr_t)handle, speed);
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_setProfile(JNIEnv *env, jobject thiz, jlong handle, jint profile) {
    (void)env; (void)thiz;
    return vidu_set_profile((ViduHandle *)(uintptr_t)handle, profile);
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_setAudioOnly(JNIEnv *env, jobject thiz, jlong handle, jboolean audioOnly) {
    (void)env; (void)thiz;
    return vidu_set_audio_only((ViduHandle *)(uintptr_t)handle, audioOnly ? 1 : 0);
}

static ANativeWindow *g_current_window = NULL;

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_setVideoSurface(JNIEnv *env, jobject thiz, jlong handle, jobject surface) {
    (void)thiz;
    if (g_current_window) {
        ANativeWindow_release(g_current_window);
        g_current_window = NULL;
    }
    if (!surface) {
        return vidu_set_video_window((ViduHandle *)(uintptr_t)handle, 0);
    }
    ANativeWindow *win = ANativeWindow_fromSurface(env, surface);
    if (!win) return VIDU_ERR_NULL;
    g_current_window = win;
    return vidu_set_video_window((ViduHandle *)(uintptr_t)handle, (uintptr_t)win);
}

JNIEXPORT jstring JNICALL
Java_app_vidu_player_ViduBridge_tracksJson(JNIEnv *env, jobject thiz, jlong handle) {
    (void)thiz;
    char *raw = vidu_tracks_json((ViduHandle *)(uintptr_t)handle);
    if (!raw) return (*env)->NewStringUTF(env, "[]");
    jstring out = (*env)->NewStringUTF(env, raw);
    vidu_string_free(raw);
    return out;
}

JNIEXPORT jstring JNICALL
Java_app_vidu_player_ViduBridge_diagnostic(JNIEnv *env, jobject thiz, jlong handle) {
    (void)thiz;
    char *raw = vidu_diagnostic_string((ViduHandle *)(uintptr_t)handle);
    if (!raw) return (*env)->NewStringUTF(env, "");
    jstring out = (*env)->NewStringUTF(env, raw);
    vidu_string_free(raw);
    return out;
}
