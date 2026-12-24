package app.vidu.player

import android.content.Intent
import android.os.Bundle
import android.os.SystemClock
import android.net.Uri
import android.media.MediaPlayer
import android.os.ParcelFileDescriptor
import android.util.Log
import android.view.Surface
import androidx.activity.result.contract.ActivityResultContracts
import kotlinx.coroutines.delay
import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView

class MainActivity : ComponentActivity() {
    private var handle by mutableLongStateOf(0L)
    private var error by mutableStateOf<String?>(null)
    private var surface: Surface? = null
    private var source: Uri? = null
    private var descriptor: ParcelFileDescriptor? = null
    private var fallback: MediaPlayer? = null
    private var ready = false
    private var profile = 1
    private var audioOnly = false
    private var resumeAt = 0.0
    private var surfaceWidth = 0
    private var surfaceHeight = 0
    private var userPaused = false
    private var playbackStartedAt = 0L
    private val picker = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            source = uri
            resumeAt = 0.0
            startPlayer()
        }
    }

    private fun releasePlayer() {
        ready = false
        fallback?.release()
        fallback = null
        if (handle != 0L) ViduBridge.destroy(handle)
        handle = 0L
        runCatching { descriptor?.close() }
        descriptor = null
    }

    // If mpv cannot initialize the video output, let Android decode the same
    // user-selected content URI. Keep only one player attached to the surface.
    private fun useSystemPlayer() {
        val uri = source ?: return
        val target = surface?.takeIf { it.isValid }
        if (!audioOnly && target == null) return
        releasePlayer()
        error = null
        Log.i("Vidu", "Switching to Android MediaPlayer")
        try {
            val player = MediaPlayer()
            fallback = player
            player.setOnErrorListener { failed, _, _ ->
                if (fallback === failed) {
                    releasePlayer()
                    error = "پخش این فایل ممکن نیست"
                }
                true
            }
            player.setOnPreparedListener { prepared ->
                if (fallback === prepared) {
                    ready = true
                    if (resumeAt > 0) prepared.seekTo((resumeAt * 1000).toInt())
                    prepared.start()
                }
            }
            if (!audioOnly && target != null) player.setSurface(target)
            player.setDataSource(this, uri)
            player.prepareAsync()
        } catch (e: Exception) {
            releasePlayer()
            error = "فایل در دسترس نیست یا پشتیبانی نمی‌شود"
        }
    }

    private fun togglePlayback() {
        userPaused = !userPaused
        if (handle != 0L) ViduBridge.playPause(handle)
        else if (ready) fallback?.let { if (it.isPlaying) it.pause() else it.start() }
    }

    private fun seek(delta: Double) {
        if (handle != 0L) ViduBridge.seekRelative(handle, delta)
        else if (ready) fallback?.let {
            it.seekTo((it.currentPosition + (delta * 1000).toInt()).coerceIn(0, it.duration.coerceAtLeast(0)))
        }
    }

    private fun savePosition() {
        if (ready) fallback?.let { resumeAt = it.currentPosition / 1000.0 }
    }

    private fun startPlayer() {
        // Launching from the home screen must not load JNI, mpv or a GPU context.
        val uri = source ?: return
        val target = surface?.takeIf { it.isValid }
        if (target == null) {
            // The native engine needs a Surface even for audio; without one,
            // Android's player can still play audio-only content.
            if (audioOnly) useSystemPlayer()
            return
        }
        releasePlayer()
        error = null
        userPaused = false
        playbackStartedAt = SystemClock.elapsedRealtime()
        try {
            handle = ViduBridge.create(profile, audioOnly, target)
            if (handle == 0L) {
                useSystemPlayer()
                return
            }
            // The picker grants access to this item only. Keep the descriptor alive
            // until the player stops using it, including asynchronous reads.
            val mediaSource = when (uri.scheme) {
                "content" -> {
                    val file = requireNotNull(contentResolver.openFileDescriptor(uri, "r"))
                    descriptor = file
                    "fd://" + file.fd
                }
                "file" -> requireNotNull(uri.path)
                else -> uri.toString()
            }
            if (ViduBridge.open(handle, mediaSource) != 0) {
                useSystemPlayer()
            } else if (resumeAt > 0) {
                ViduBridge.seekAbsolute(handle, resumeAt)
            }
        } catch (e: LinkageError) {
            Log.e("Vidu", "Native startup failed", e)
            useSystemPlayer()
        } catch (e: Exception) {
            Log.w("Vidu", "Cannot open media", e)
            error = "فایل در دسترس نیست. از دکمهٔ انتخاب فایل استفاده کن."
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        source = viewIntentSource(intent)
        setContent {
            LaunchedEffect(handle) {
                while (handle != 0L) {
                    val position = ViduBridge.position(handle)
                    if (position < 0) {
                        useSystemPlayer()
                        break
                    }
                    if (position > 0) resumeAt = position
                    // A failed video output can leave mpv "playing" with a
                    // black picture and a position stuck at zero, which never
                    // raises an error event. Fall back to Android's player
                    // instead of leaving the user on a black screen.
                    if (position <= 0 && resumeAt <= 0 && !userPaused &&
                        SystemClock.elapsedRealtime() - playbackStartedAt > 10_000
                    ) {
                        Log.w("Vidu", "No playback progress; switching to system player")
                        useSystemPlayer()
                        break
                    }
                    delay(500)
                }
            }
            MaterialTheme(
                colorScheme = darkColorScheme(
                    background = Color(0xFF080A0F),
                    surface = Color(0xFF131823),
                    primary = Color(0xFF52D9E8),
                    secondary = Color(0xFF6D8BFF),
                )
            ) {
                CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
                    ViduMobileScreen(
                        title = applicationInfo.loadLabel(packageManager).toString(),
                        message = error,
                        onOpen = { picker.launch(arrayOf("video/*", "audio/*", "video/x-matroska", "application/x-matroska")) },
                        onSurfaceChanged = { next, width, height ->
                            val resized = next != null && surfaceWidth > 0 &&
                                (width != surfaceWidth || height != surfaceHeight)
                            val unchanged = next != null && next === surface &&
                                width == surfaceWidth && height == surfaceHeight &&
                                (handle != 0L || fallback != null)
                            surface = next
                            if (unchanged) {
                                // surfaceCreated is followed by surfaceChanged
                                // with the same size; do not restart playback.
                            } else if (next == null) {
                                surfaceWidth = 0
                                surfaceHeight = 0
                                savePosition(); releasePlayer()
                            } else if (resized && (handle != 0L || fallback != null)) {
                                // Rotation/resize: mpv and MediaPlayer keep the
                                // old surface size unless playback restarts on
                                // the resized surface.
                                if (handle != 0L) {
                                    ViduBridge.position(handle).takeIf { it > 0 }
                                        ?.let { resumeAt = it }
                                } else savePosition()
                                surfaceWidth = width
                                surfaceHeight = height
                                startPlayer()
                            } else {
                                surfaceWidth = width
                                surfaceHeight = height
                                startPlayer()
                            }
                        },
                        onTogglePlay = ::togglePlayback,
                        onSeekDelta = ::seek,
                        onSelectProfile = { p -> profile = p; if (handle != 0L) ViduBridge.setProfile(handle, p) },
                        onToggleAudioOnly = { ao -> savePosition(); audioOnly = ao; startPlayer() },
                    )
                }
            }
        }
    }

    private fun viewIntentSource(intent: Intent?): Uri? =
        intent?.takeIf { it.action == Intent.ACTION_VIEW }
            ?.data?.takeIf { it.scheme in setOf("content", "file", "http", "https") }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        // singleTop: "Open with Vidu" while the app is already running must
        // switch to the new file instead of being silently ignored.
        viewIntentSource(intent)?.let {
            source = it
            resumeAt = 0.0
            startPlayer()
        }
    }

    override fun onDestroy() {
        releasePlayer()
        super.onDestroy()
    }
}

@Composable
private fun ViduMobileScreen(
    title: String,
    message: String?,
    onOpen: () -> Unit,
    onSurfaceChanged: (android.view.Surface?, Int, Int) -> Unit,
    onTogglePlay: () -> Unit,
    onSeekDelta: (Double) -> Unit,
    onSelectProfile: (Int) -> Unit,
    onToggleAudioOnly: (Boolean) -> Unit,
) {
    var profile by remember { mutableIntStateOf(1) }
    var audioOnly by remember { mutableStateOf(false) }
    val profileLabels = listOf("کم‌مصرف", "متعادل", "کیفیت بالا")

    Column(
        modifier = Modifier
            .fillMaxSize().safeDrawingPadding()
            .background(Color(0xFF080A0F))
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(Color(0xFF131823))
                .padding(horizontal = 16.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                title,
                color = Color(0xFFF1F5F9),
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.weight(1f),
            )
            FilterChip(
                selected = audioOnly,
                onClick = {
                    audioOnly = !audioOnly
                    onToggleAudioOnly(audioOnly)
                },
                label = { Text(if (audioOnly) "فقط صوت" else "ویدیو") },
            )
            FilledTonalButton(
                onClick = {
                    profile = (profile + 1) % 3
                    onSelectProfile(profile)
                },
                shape = RoundedCornerShape(16.dp),
            ) {
                Text(profileLabels[profile])
            }
        }

        Row(verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = onOpen) { Text("انتخاب فایل") }
            if (message != null) Text(message, color = MaterialTheme.colorScheme.error)
        }

        AndroidView(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f),
            factory = { context ->
                SurfaceView(context).apply {
                    holder.addCallback(object : SurfaceHolder.Callback {
                        override fun surfaceCreated(holder: SurfaceHolder) {
                            onSurfaceChanged(holder.surface, holder.surfaceFrame.width(), holder.surfaceFrame.height())
                        }

                        override fun surfaceChanged(
                            holder: SurfaceHolder,
                            format: Int,
                            width: Int,
                            height: Int,
                        ) {
                            onSurfaceChanged(holder.surface, width, height)
                        }

                        override fun surfaceDestroyed(holder: SurfaceHolder) {
                            onSurfaceChanged(null, 0, 0)
                        }
                    })
                }
            },
        )

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(Color(0xFF131823))
                .padding(horizontal = 20.dp, vertical = 18.dp),
            horizontalArrangement = Arrangement.SpaceEvenly,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TextButton(onClick = { onSeekDelta(-10.0) }) { Text("-10s") }
            Button(
                onClick = onTogglePlay,
                shape = RoundedCornerShape(24.dp),
            ) {
                Text("پخش / توقف")
            }
            TextButton(onClick = { onSeekDelta(10.0) }) { Text("+10s") }
        }
    }
}
