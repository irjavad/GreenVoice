pub mod config;
pub mod decode;
pub mod diarize;
pub mod engine;
pub mod models;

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
    fn srt_formatting_ok() {
        let words = vec![(
            Some(1),
            tinyasr::Word { text: "سلام.".to_string(), start: 0.5, end: 1.2, join: false },
        )];
        let srt = engine::words_to_srt(&words);
        assert!(srt.contains("[گوینده 1] سلام."));
        assert!(srt.contains("00:00:00,500 --> 00:00:01,200"));
    }
}