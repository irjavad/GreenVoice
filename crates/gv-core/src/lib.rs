pub mod config;
pub mod decode;
pub mod diarize;
pub mod engine;
pub mod library;
pub mod models;
pub mod themes;
pub mod voiceprints;

pub use tinyasr;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fbank_shape_ok() {
        let pcm = vec![0.01f32; 16000];
        let (frames, feats) = diarize::compute_fbank_80(&pcm);
        assert!(frames >= 95);
        assert_eq!(feats.len(), frames * 80);
    }

    #[test]
    fn catalog_has_persian_and_english() {
        assert!(models::find_spec("fa").is_some());
        assert!(models::find_spec("en-fa").is_some());
        assert!(models::find_spec("en").is_some());
        assert!(models::find_spec("campplus").is_some());
    }

    #[test]
    fn srt_formatting_and_rtl_ok() {
        let words = vec![(
            Some(1),
            tinyasr::Word { text: "سلام.".to_string(), start: 0.5, end: 1.2, join: false },
        )];
        let srt = engine::words_to_srt(&words);
        assert!(srt.contains("\u{200F}[گوینده 1] سلام."));
        assert!(srt.contains("00:00:00,500 --> 00:00:01,200"));
    }

    #[test]
    fn ffmpeg_duration_parser_ok() {
        let sample = "  Duration: 01:23:45.50, start: 0.000000, bitrate: 128 kb/s";
        let sec = decode::parse_ffmpeg_duration(sample).unwrap();
        assert!((sec - 5025.5).abs() < 0.01);
        assert!(decode::parse_ffmpeg_duration("  Duration: N/A, bitrate: N/A").is_none());
    }

    #[test]
    fn theme_palettes_valid() {
        assert_eq!(themes::list_palettes().len(), 5);
        assert_eq!(themes::find_palette("terracotta").id, "terracotta");
        assert_eq!(themes::find_palette("unknown_name").id, "emerald");
        let dark = themes::resolve_tokens("cobalt", true);
        assert!(dark.bg.starts_with('#'));
        assert!(dark.primary.starts_with('#'));
    }
}