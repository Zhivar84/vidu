#include <jni.h>
#include <dlfcn.h>
#include <stdlib.h>
#include <stdint.h>
#include "vidu.h"

/* Complete JNI glue bridging ViduBridge.kt to libvidu_ffi.so */

// mpv expects a Java Surface (global jobject), not an ANativeWindow pointer.
typedef struct {
    ViduHandle *player;
    jobject surface;
} Session;

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *vm, void *reserved) {
    (void)reserved;
    void *mpv = dlopen("libmpv.so", RTLD_NOW);
    if (!mpv) return JNI_ERR;
    int (*set_vm)(void *, void *) = dlsym(mpv, "av_jni_set_java_vm");
    int result = set_vm ? set_vm(vm, NULL) : -1;
    dlclose(mpv); // System.loadLibrary keeps the library loaded.
    return result < 0 ? JNI_ERR : JNI_VERSION_1_6;
}

JNIEXPORT jlong JNICALL
Java_app_vidu_player_ViduBridge_create(JNIEnv *env, jobject thiz, jint profile, jboolean audioOnly, jobject surface) {
    (void)thiz;
    Session *s = calloc(1, sizeof(*s));
    if (!s) return 0;
    s->surface = (*env)->NewGlobalRef(env, surface);
    if (s->surface) s->player = vidu_create_android(profile, audioOnly, (uintptr_t)s->surface);
    if (!s->player) {
        if (s->surface) (*env)->DeleteGlobalRef(env, s->surface);
        free(s);
        return 0;
    }
    return (jlong)(uintptr_t)s;
}

JNIEXPORT void JNICALL
Java_app_vidu_player_ViduBridge_destroy(JNIEnv *env, jobject thiz, jlong handle) {
    (void)thiz;
    Session *s = (Session *)(uintptr_t)handle;
    if (!s) return;
    vidu_destroy(s->player);
    (*env)->DeleteGlobalRef(env, s->surface);
    free(s);
}

static ViduHandle *player(jlong handle) {
    return handle ? ((Session *)(uintptr_t)handle)->player : NULL;
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_open(JNIEnv *env, jobject thiz, jlong handle, jstring uri) {
    (void)thiz;
    if (!uri) return VIDU_ERR_NULL;
    const char *cstr = (*env)->GetStringUTFChars(env, uri, NULL);
    if (!cstr) return VIDU_ERR_UTF8;
    int32_t rc = vidu_open(player(handle), cstr);
    (*env)->ReleaseStringUTFChars(env, uri, cstr);
    return rc;
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_playPause(JNIEnv *env, jobject thiz, jlong handle) {
    (void)env; (void)thiz;
    return vidu_toggle_pause(player(handle));
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_stop(JNIEnv *env, jobject thiz, jlong handle) {
    (void)env; (void)thiz;
    return vidu_stop(player(handle));
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_seekAbsolute(JNIEnv *env, jobject thiz, jlong handle, jdouble seconds) {
    (void)env; (void)thiz;
    return vidu_seek_absolute(player(handle), seconds);
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_seekRelative(JNIEnv *env, jobject thiz, jlong handle, jdouble deltaSeconds) {
    (void)env; (void)thiz;
    return vidu_seek_relative(player(handle), deltaSeconds);
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_setVolume(JNIEnv *env, jobject thiz, jlong handle, jdouble volume) {
    (void)env; (void)thiz;
    return vidu_set_volume(player(handle), volume);
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_setSpeed(JNIEnv *env, jobject thiz, jlong handle, jdouble speed) {
    (void)env; (void)thiz;
    return vidu_set_speed(player(handle), speed);
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_setProfile(JNIEnv *env, jobject thiz, jlong handle, jint profile) {
    (void)env; (void)thiz;
    return vidu_set_profile(player(handle), profile);
}

JNIEXPORT jint JNICALL
Java_app_vidu_player_ViduBridge_setAudioOnly(JNIEnv *env, jobject thiz, jlong handle, jboolean audioOnly) {
    (void)env; (void)thiz;
    return vidu_set_audio_only(player(handle), audioOnly ? 1 : 0);
}

JNIEXPORT jstring JNICALL
Java_app_vidu_player_ViduBridge_tracksJson(JNIEnv *env, jobject thiz, jlong handle) {
    (void)thiz;
    char *raw = vidu_tracks_json(player(handle));
    if (!raw) return (*env)->NewStringUTF(env, "[]");
    jstring out = (*env)->NewStringUTF(env, raw);
    vidu_string_free(raw);
    return out;
}

JNIEXPORT jstring JNICALL
Java_app_vidu_player_ViduBridge_diagnostic(JNIEnv *env, jobject thiz, jlong handle) {
    (void)thiz;
    char *raw = vidu_diagnostic_string(player(handle));
    if (!raw) return (*env)->NewStringUTF(env, "");
    jstring out = (*env)->NewStringUTF(env, raw);
    vidu_string_free(raw);
    return out;
}

JNIEXPORT jdouble JNICALL
Java_app_vidu_player_ViduBridge_position(JNIEnv *env, jobject thiz, jlong handle) {
    (void)env; (void)thiz;
    ViduSnapshot snapshot;
    if (vidu_poll_snapshot(player(handle), &snapshot) != VIDU_OK || snapshot.status == VIDU_STATUS_ERROR)
        return -1;
    return snapshot.position_secs;
}
