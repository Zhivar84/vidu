package app.vidu.player

import android.os.Bundle
import android.net.Uri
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
    private var profile = 1
    private var audioOnly = false
    private var resumeAt = 0.0
    private val picker = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            source = uri
            resumeAt = 0.0
            startPlayer()
        }
    }

    private fun releasePlayer() {
        if (handle != 0L) ViduBridge.destroy(handle)
        handle = 0L
        runCatching { descriptor?.close() }
        descriptor = null
    }

    private fun startPlayer() {
        // Launching from the home screen must not load JNI, mpv or a GPU context.
        val uri = source ?: return
        val target = surface?.takeIf { it.isValid } ?: return
        releasePlayer()
        error = null
        try {
            handle = ViduBridge.create(profile, audioOnly, target)
            if (handle == 0L) {
                error = "موتور پخش آماده نشد"
                return
            }
            // The picker grants access to this item only. Keep the descriptor alive
            // until the player stops using it, including asynchronous reads.
            require(uri.scheme == "content")
            val file = requireNotNull(contentResolver.openFileDescriptor(uri, "r"))
            descriptor = file
            if (ViduBridge.open(handle, "fd://"+file.fd) != 0) {
                error = "فایل باز نشد"
            } else if (resumeAt > 0) {
                ViduBridge.seekAbsolute(handle, resumeAt)
            }
        } catch (e: LinkageError) {
            Log.e("Vidu", "Native startup failed", e)
            error = "کتابخانهٔ پخش بارگذاری نشد"
        } catch (e: Exception) {
            Log.w("Vidu", "Cannot open media", e)
            error = "فایل در دسترس نیست. از دکمهٔ انتخاب فایل استفاده کن."
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        source = intent?.takeIf { it.action == android.content.Intent.ACTION_VIEW }
            ?.data?.takeIf { it.scheme == "content" }
        setContent {
            LaunchedEffect(handle) {
                while (handle != 0L) {
                    val position = ViduBridge.position(handle)
                    if (position < 0) {
                        error = "خطای پخش فایل"
                        break
                    }
                    if (position > 0) resumeAt = position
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
                        onOpen = { picker.launch(arrayOf("video/*", "audio/*")) },
                        onSurfaceChanged = { next ->
                            surface = next
                            if (next == null) releasePlayer() else startPlayer()
                        },
                        onTogglePlay = { if (handle != 0L) ViduBridge.playPause(handle) },
                        onSeekDelta = { delta -> if (handle != 0L) ViduBridge.seekRelative(handle, delta) },
                        onSelectProfile = { p -> profile = p; if (handle != 0L) ViduBridge.setProfile(handle, p) },
                        onToggleAudioOnly = { ao -> audioOnly = ao; startPlayer() },
                    )
                }
            }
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
    onSurfaceChanged: (android.view.Surface?) -> Unit,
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
                            onSurfaceChanged(holder.surface)
                        }

                        override fun surfaceChanged(
                            holder: SurfaceHolder,
                            format: Int,
                            width: Int,
                            height: Int,
                        ) {
                        }

                        override fun surfaceDestroyed(holder: SurfaceHolder) {
                            onSurfaceChanged(null)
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
