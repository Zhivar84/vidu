import Foundation
import Combine

/// Observable wrapper around the panic-safe C ABI exported by `vidu-ffi`.
final class ViduPlayerStore: ObservableObject {
    @Published var statusText: String = "آماده"
    @Published var profile: Int32 = VIDU_PROFILE_BALANCED
    @Published var positionSecs: Double = 0
    @Published var durationSecs: Double = 0
    @Published var isPlaying: Bool = false
    @Published var audioOnly: Bool = false

    private var handle: OpaquePointer?
    private var timer: Timer?

    init() {
        handle = vidu_create(VIDU_PROFILE_BALANCED, 0, 0)
        timer = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { [weak self] _ in
            self?.refreshSnapshot()
        }
    }

    deinit {
        timer?.invalidate()
        if let handle {
            vidu_destroy(handle)
        }
    }

    func open(uri: String) {
        guard let handle else { return }
        _ = uri.withCString { vidu_open(handle, $0) }
        refreshSnapshot()
    }

    func togglePlayPause() {
        guard let handle else { return }
        _ = vidu_toggle_pause(handle)
        refreshSnapshot()
    }

    func seek(delta: Double) {
        guard let handle else { return }
        _ = vidu_seek_relative(handle, delta)
        refreshSnapshot()
    }

    func cycleProfile() {
        guard let handle else { return }
        profile = (profile + 1) % 3
        _ = vidu_set_profile(handle, profile)
    }

    func toggleAudioOnly() {
        guard let handle else { return }
        audioOnly.toggle()
        _ = vidu_set_audio_only(handle, audioOnly ? 1 : 0)
    }

    private func refreshSnapshot() {
        guard let handle else { return }
        var snap = ViduSnapshot()
        guard vidu_poll_snapshot(handle, &snap) == VIDU_OK else { return }
        DispatchQueue.main.async {
            self.positionSecs = snap.position_secs
            self.durationSecs = snap.duration_secs
            self.isPlaying = snap.status == VIDU_STATUS_PLAYING
            self.statusText = snap.mpv_available == 1 ? "libmpv فعال" : "پیش‌نمایش"
        }
    }
}
