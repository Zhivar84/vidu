package app.vidu.player

import android.os.Bundle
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

/**
 * Thin native Android shell (Kotlin + Material 3) backed by `vidu-core` + `libmpv`.
 *
 * Zero extra VM overhead: relies on the system Android UI toolkit, hardware
 * MediaCodec decoding via `libmpv`, and configurable memory profiles (`Low RAM`,
 * `Balanced`, `High Quality`).
 */
class MainActivity : ComponentActivity() {
    private var handle: Long = 0L

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        handle = ViduBridge.create(profile = 1, audioOnly = false, forceMock = false)

        intent?.dataString?.let { uri ->
            if (handle != 0L) ViduBridge.open(handle, uri)
        }

        setContent {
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
                        onSurfaceChanged = { surface ->
                            if (handle != 0L) ViduBridge.setVideoSurface(handle, surface)
                        },
                        onTogglePlay = { if (handle != 0L) ViduBridge.playPause(handle) },
                        onSeekDelta = { delta -> if (handle != 0L) ViduBridge.seekRelative(handle, delta) },
                        onSelectProfile = { p -> if (handle != 0L) ViduBridge.setProfile(handle, p) },
                        onToggleAudioOnly = { ao -> if (handle != 0L) ViduBridge.setAudioOnly(handle, ao) },
                    )
                }
            }
        }
    }

    override fun onDestroy() {
        if (handle != 0L) {
            ViduBridge.destroy(handle)
            handle = 0L
        }
        super.onDestroy()
    }
}

@Composable
private fun ViduMobileScreen(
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
            .fillMaxSize()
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
                "Vidu",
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
                            onSurfaceChanged(holder.surface)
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
