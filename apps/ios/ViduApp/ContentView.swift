import SwiftUI

struct ContentView: View {
    @StateObject private var store = ViduPlayerStore()

    private var profileLabel: String {
        switch store.profile {
        case 0: return "کم‌مصرف"
        case 2: return "کیفیت بالا"
        default: return "متعادل"
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            // Header
            HStack {
                Text("Vidu")
                    .font(.headline)
                    .foregroundColor(.white)
                Circle()
                    .fill(Color.cyan)
                    .frame(width: 7, height: 7)
                Text(store.statusText)
                    .font(.caption)
                    .foregroundColor(.secondary)
                Spacer()
                Button(profileLabel) { store.cycleProfile() }
                    .font(.caption.bold())
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(Color(red: 0.12, green: 0.15, blue: 0.22))
                    .cornerRadius(14)
            }
            .padding()
            .background(Color(red: 0.075, green: 0.094, blue: 0.137))

            // Video / Audio stage (bind UIView handle via vidu_set_video_window for VideoToolbox/Metal)
            ZStack {
                Color(red: 0.031, green: 0.039, blue: 0.059)
                VStack(spacing: 12) {
                    Image(systemName: store.audioOnly ? "waveform" : "play.rectangle.fill")
                        .font(.system(size: 56))
                        .foregroundStyle(LinearGradient(colors: [.cyan, .blue], startPoint: .topLeading, endPoint: .bottomTrailing))
                    Text("آماده پخش همه فرمت‌های ویدیویی و صوتی")
                        .font(.subheadline)
                        .foregroundColor(.secondary)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)

            // Bottom Controls
            VStack(spacing: 12) {
                ProgressView(value: store.durationSecs > 0 ? min(store.positionSecs / store.durationSecs, 1.0) : 0)
                    .tint(.cyan)
                HStack(spacing: 28) {
                    Button("-10s") { store.seek(delta: -10) }
                    Button(action: { store.togglePlayPause() }) {
                        Image(systemName: store.isPlaying ? "pause.circle.fill" : "play.circle.fill")
                            .font(.system(size: 46))
                            .foregroundStyle(.cyan)
                    }
                    Button("+10s") { store.seek(delta: 10) }
                    Button(store.audioOnly ? "فقط صوت" : "ویدیو") { store.toggleAudioOnly() }
                        .font(.caption)
                }
            }
            .padding()
            .background(Color(red: 0.075, green: 0.094, blue: 0.137))
        }
        .environment(\.layoutDirection, .rightToLeft)
        .preferredColorScheme(.dark)
    }
}
