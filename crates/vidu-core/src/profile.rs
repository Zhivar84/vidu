use serde::{Deserialize, Serialize};

/// Tunable memory & quality profile so Vidu stays lean without compromising UX.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MemoryProfile {
    /// Strict low-RAM profile for older phones or low-memory laptops.
    LowRam,
    /// Recommended default: low idle RAM, smooth seeking, crisp rendering.
    #[default]
    Balanced,
    /// Larger readahead cache and higher-quality scaling for capable devices.
    HighQuality,
}

impl MemoryProfile {
    pub const ALL: [Self; 3] = [Self::LowRam, Self::Balanced, Self::HighQuality];

    pub fn next(self) -> Self {
        match self {
            Self::LowRam => Self::Balanced,
            Self::Balanced => Self::HighQuality,
            Self::HighQuality => Self::LowRam,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::LowRam => "low-ram",
            Self::Balanced => "balanced",
            Self::HighQuality => "high-quality",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            Self::LowRam => "Low RAM",
            Self::Balanced => "Balanced",
            Self::HighQuality => "High Quality",
        }
    }

    pub fn label_fa(self) -> &'static str {
        match self {
            Self::LowRam => "کم‌مصرف",
            Self::Balanced => "متعادل",
            Self::HighQuality => "کیفیت بالا",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "low" | "low-ram" | "lowram" | "lite" | "eco" => Some(Self::LowRam),
            "balanced" | "bal" | "default" | "normal" => Some(Self::Balanced),
            "high" | "high-quality" | "hq" | "quality" => Some(Self::HighQuality),
            _ => None,
        }
    }

    /// Concrete libmpv options applied for this profile.
    pub fn tuning(self) -> ProfileTuning {
        match self {
            Self::LowRam => ProfileTuning {
                demuxer_max_bytes: "16MiB",
                demuxer_max_back_bytes: "4MiB",
                demuxer_readahead_secs: "5",
                cache_local: "no",
                hwdec: "auto-safe",
                lavc_threads: "2",
                icc_cache: "no",
                scale: "bilinear",
                dscale: "bilinear",
                cscale: "bilinear",
                video_sync: "audio",
            },
            Self::Balanced => ProfileTuning {
                demuxer_max_bytes: "48MiB",
                demuxer_max_back_bytes: "16MiB",
                demuxer_readahead_secs: "15",
                cache_local: "auto",
                hwdec: "auto-safe",
                lavc_threads: "4",
                icc_cache: "yes",
                scale: "spline36",
                dscale: "mitchell",
                cscale: "bilinear",
                video_sync: "audio",
            },
            Self::HighQuality => ProfileTuning {
                demuxer_max_bytes: "128MiB",
                demuxer_max_back_bytes: "32MiB",
                demuxer_readahead_secs: "30",
                cache_local: "yes",
                hwdec: "auto-safe",
                lavc_threads: "0",
                icc_cache: "yes",
                scale: "ewa_lanczos",
                dscale: "mitchell",
                cscale: "spline36",
                video_sync: "display-resample",
            },
        }
    }

    /// Hardware decoding mode for a platform. On Android, `auto-safe` can pick
    /// direct MediaCodec surfaces that are incompatible with mpv's GPU video
    /// output (black picture, audio keeps playing on real phones while the
    /// x86_64 emulator still works). `mediacodec-copy` is the mode mpv's own
    /// Android app uses with `vo=gpu`.
    pub fn hwdec_for(self, android: bool) -> &'static str {
        if android {
            "mediacodec-copy"
        } else {
            self.tuning().hwdec
        }
    }

    /// Returns `(key, value)` option pairs ready to send directly to libmpv.
    pub fn mpv_options(self, audio_only: bool) -> Vec<(&'static str, &'static str)> {
        let t = self.tuning();
        let mut opts = vec![
            ("demuxer-max-bytes", t.demuxer_max_bytes),
            ("demuxer-max-back-bytes", t.demuxer_max_back_bytes),
            // Prevent empty forward buffer space from silently expanding back-buffer RAM.
            ("demuxer-donate-buffer", "no"),
            ("demuxer-readahead-secs", t.demuxer_readahead_secs),
            ("cache", t.cache_local),
            ("hwdec", self.hwdec_for(cfg!(target_os = "android"))),
            ("vd-lavc-threads", t.lavc_threads),
            ("icc-cache", t.icc_cache),
            ("keep-open", "no"),
            ("idle", "yes"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("osc", "no"),
            ("osd-level", "0"),
        ];

        if audio_only {
            // Avoid spinning up video output and GPU textures for pure audio playback.
            opts.push(("vid", "no"));
            opts.push(("vo", "null"));
        } else {
            opts.push(("vid", "auto"));
            opts.push(("scale", t.scale));
            opts.push(("dscale", t.dscale));
            opts.push(("cscale", t.cscale));
            opts.push(("video-sync", t.video_sync));
        }
        opts
    }

    /// Approximate budget label shown in UI/CLI diagnostics (excluding GPU textures).
    pub fn cache_budget_mib(self) -> u32 {
        match self {
            Self::LowRam => 20,
            Self::Balanced => 64,
            Self::HighQuality => 160,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileTuning {
    pub demuxer_max_bytes: &'static str,
    pub demuxer_max_back_bytes: &'static str,
    pub demuxer_readahead_secs: &'static str,
    pub cache_local: &'static str,
    pub hwdec: &'static str,
    pub lavc_threads: &'static str,
    pub icc_cache: &'static str,
    pub scale: &'static str,
    pub dscale: &'static str,
    pub cscale: &'static str,
    pub video_sync: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_uses_mediacodec_copy_for_every_profile() {
        for profile in MemoryProfile::ALL {
            assert_eq!(profile.hwdec_for(true), "mediacodec-copy");
            assert_eq!(profile.hwdec_for(false), "auto-safe");
        }
    }
}
