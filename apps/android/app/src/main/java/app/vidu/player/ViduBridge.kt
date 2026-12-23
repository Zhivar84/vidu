package app.vidu.player

import android.view.Surface

/**
 * Thin JNI bridge wrapper for `libvidu_jni.so` -> `libvidu_ffi.so`.
 *
 * Uses the OS native Android UI runtime (no Dart VM / no WebView) so RAM usage
 * stays minimal while reusing the exact same Rust `vidu-core` + `libmpv` engine.
 */
object ViduBridge {
    init {
        // Ensure bundled libmpv.so is registered with Android's linker before vidu-core opens it.
        try {
            System.loadLibrary("mpv")
        } catch (_: UnsatisfiedLinkError) {
            // Falls back cleanly to preview mode when libmpv.so is absent.
        }
        System.loadLibrary("vidu_ffi")
        System.loadLibrary("vidu_jni")
    }

    external fun create(profile: Int, audioOnly: Boolean, forceMock: Boolean): Long
    external fun destroy(handle: Long)
    external fun open(handle: Long, uri: String): Int
    external fun playPause(handle: Long): Int
    external fun stop(handle: Long): Int
    external fun seekAbsolute(handle: Long, seconds: Double): Int
    external fun seekRelative(handle: Long, deltaSeconds: Double): Int
    external fun setVolume(handle: Long, volume: Double): Int
    external fun setSpeed(handle: Long, speed: Double): Int
    external fun setProfile(handle: Long, profile: Int): Int
    external fun setAudioOnly(handle: Long, audioOnly: Boolean): Int
    external fun setVideoSurface(handle: Long, surface: Surface?): Int
    external fun tracksJson(handle: Long): String
    external fun diagnostic(handle: Long): String
}
