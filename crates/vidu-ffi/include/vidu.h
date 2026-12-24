#ifndef VIDU_H
#define VIDU_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ViduHandle ViduHandle;

/* Status codes returned by Vidu C API functions. */
#define VIDU_OK              0
#define VIDU_ERR_NULL       -1
#define VIDU_ERR_UTF8       -2
#define VIDU_ERR_ENGINE     -3
#define VIDU_ERR_PANIC      -4

/* Memory profiles (matches vidu_core::MemoryProfile). */
#define VIDU_PROFILE_LOW_RAM       0
#define VIDU_PROFILE_BALANCED      1
#define VIDU_PROFILE_HIGH_QUALITY  2

/* Playback state values returned in ViduSnapshot.status. */
#define VIDU_STATUS_IDLE     0
#define VIDU_STATUS_LOADING  1
#define VIDU_STATUS_PLAYING  2
#define VIDU_STATUS_PAUSED   3
#define VIDU_STATUS_STOPPED  4
#define VIDU_STATUS_ENDED    5
#define VIDU_STATUS_ERROR    6

typedef struct ViduSnapshot {
    int32_t status;
    int32_t mpv_available;
    int32_t profile;
    int32_t audio_only;
    int32_t muted;
    int32_t video_width;
    int32_t video_height;
    double position_secs;
    double duration_secs;
    double buffered_secs;
    double volume;
    double speed;
    int64_t selected_audio_track;
    int64_t selected_sub_track;
} ViduSnapshot;

/* Creates a new Vidu player instance. Pass profile 0/1/2, audio_only 0/1, force_mock 0/1. */
ViduHandle *vidu_create(int32_t profile, int32_t audio_only, int32_t force_mock);

#ifdef __ANDROID__
/* The caller retains the Surface global reference until vidu_destroy returns. */
ViduHandle *vidu_create_android(int32_t profile, int32_t audio_only, uintptr_t surface);
#endif

/* Destroys a Vidu player instance and releases all resources. */
void vidu_destroy(ViduHandle *handle);

/* Opens a local file path or network stream URL (UTF-8). */
int32_t vidu_open(ViduHandle *handle, const char *uri_utf8);

/* Enqueues a media item at the end of the playlist. */
int32_t vidu_enqueue(ViduHandle *handle, const char *uri_utf8, int32_t autoplay_if_idle);

int32_t vidu_play(ViduHandle *handle);
int32_t vidu_pause(ViduHandle *handle);
int32_t vidu_toggle_pause(ViduHandle *handle);
int32_t vidu_stop(ViduHandle *handle);
int32_t vidu_next(ViduHandle *handle);
int32_t vidu_prev(ViduHandle *handle);

int32_t vidu_seek_absolute(ViduHandle *handle, double seconds);
int32_t vidu_seek_relative(ViduHandle *handle, double delta_seconds);
int32_t vidu_set_volume(ViduHandle *handle, double volume);
int32_t vidu_toggle_mute(ViduHandle *handle);
int32_t vidu_set_speed(ViduHandle *handle, double speed);
int32_t vidu_set_profile(ViduHandle *handle, int32_t profile);
int32_t vidu_set_audio_only(ViduHandle *handle, int32_t audio_only);

/* Pass track_id < 0 to disable the track. */
int32_t vidu_select_audio_track(ViduHandle *handle, int64_t track_id);
int32_t vidu_select_subtitle_track(ViduHandle *handle, int64_t track_id);
int32_t vidu_add_subtitle(ViduHandle *handle, const char *path_utf8);

/* Binds a native video surface/window handle (HWND / XID / UIView*). */
int32_t vidu_set_video_window(ViduHandle *handle, uintptr_t native_handle);

/* Advanced mpv-style playback controls. */
int32_t vidu_cycle_aspect_ratio(ViduHandle *handle);
int32_t vidu_cycle_hwdec(ViduHandle *handle);
int32_t vidu_cycle_audio_eq(ViduHandle *handle);
int32_t vidu_set_audio_delay(ViduHandle *handle, double secs);
int32_t vidu_adjust_sub_scale(ViduHandle *handle, double delta);
int32_t vidu_adjust_sub_delay(ViduHandle *handle, double delta_secs);
int32_t vidu_set_video_zoom(ViduHandle *handle, double delta_zoom);
int32_t vidu_cycle_video_rotate(ViduHandle *handle);
int32_t vidu_toggle_deinterlace(ViduHandle *handle);
int32_t vidu_cycle_ab_loop(ViduHandle *handle);
int32_t vidu_frame_step(ViduHandle *handle, int32_t forward);
int32_t vidu_next_chapter(ViduHandle *handle);
int32_t vidu_prev_chapter(ViduHandle *handle);
int32_t vidu_set_sleep_timer_minutes(ViduHandle *handle, uint64_t minutes);
int32_t vidu_screenshot(ViduHandle *handle, int32_t include_subtitles);
int32_t vidu_toggle_deband(ViduHandle *handle);
int32_t vidu_toggle_hflip(ViduHandle *handle);
int32_t vidu_cycle_tone_mapping(ViduHandle *handle);
int32_t vidu_toggle_sub_visibility(ViduHandle *handle);
int32_t vidu_cycle_audio_channels(ViduHandle *handle);
int32_t vidu_toggle_pitch_correction(ViduHandle *handle);

/* Versioned telemetry extension (v2) preserving ViduSnapshot binary layout. */
typedef struct ViduTelemetryV2 {
    uint64_t queued_packet_bytes;
    uint64_t live_video_frames;
    uint64_t presented_frames;
    uint64_t dropped_frames;
    uint64_t consumed_audio_samples;
    uint64_t generation;
} ViduTelemetryV2;

/* Drains backend events and fills out_snapshot. Call on UI tick (~30-60 Hz or on event). */
int32_t vidu_poll_snapshot(ViduHandle *handle, ViduSnapshot *out_snapshot);

/* Returns live queue/frame/audio telemetry (v2 extension). */
int32_t vidu_poll_telemetry_v2(ViduHandle *handle, ViduTelemetryV2 *out_telemetry);

/* Returns the active subtitle cue as UTF-8, or NULL if none. Free with vidu_string_free(). */
char *vidu_active_subtitle_string(ViduHandle *handle);

/* Returns a newly allocated UTF-8 JSON array of tracks; free with vidu_string_free(). */
char *vidu_tracks_json(ViduHandle *handle);

/* Returns a newly allocated UTF-8 diagnostic string; free with vidu_string_free(). */
char *vidu_diagnostic_string(ViduHandle *handle);

/* Frees strings returned by vidu_tracks_json() and vidu_diagnostic_string(). */
void vidu_string_free(char *ptr);

#ifdef __cplusplus
}
#endif

#endif /* VIDU_H */
