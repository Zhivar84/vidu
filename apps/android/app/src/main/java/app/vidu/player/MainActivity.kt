package app.vidu.player

import android.os.Bundle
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
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView

/**
 * Thin native Android shell (Kotlin + Material 3) backed by `vidu-core` + `libmpv`.
 *
 * Zero extra VM overhead: relies on the system Android UI toolkit, hardware
 * MediaCodec decoding via `libmpv`, and strict memory profiles (`Low RAM`,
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
                ViduMobileScreen(
                    onTogglePlay = { if (handle != 0L) ViduBridge.playPause(handle) },
                    onSeekDelta = { _ -> /* wire poll snapshot position + seekAbsolute */ },
                    onSelectProfile = { p -> if (handle != 0L) ViduBridge.setProfile(handle, p) },
                )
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
    onTogglePlay: () -> Unit,
    onSeekDelta: (Double) -> Unit,
    onSelectProfile: (Int) -> Unit,
) {
    var profile by remember { mutableIntStateOf(1) }
    val profileLabels = listOf("کم‌مصرف", "متعادل", "کیفیت بالا")

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(Color(0xFF080A0F))
    ) {
        // Header bar
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(Color(0xFF131823))
                .padding(horizontal = 16.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text("Vidu", color = Color(0xFFF1F5F9), style = MaterialTheme.typography.titleMedium)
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

        // Hardware-accelerated video surface
        AndroidView(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f),
            factory = { context -> SurfaceView(context) },
        )

        // Bottom dock controls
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
