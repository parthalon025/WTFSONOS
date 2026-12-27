use super::contract;

contract! {
    /// Current sound settings. A null value means the room does not support it.
    #[derive(Default)]
    pub struct Sound {
        /// -10 to 10.
        pub bass: Option<i8>,
        /// -10 to 10.
        pub treble: Option<i8>,
        pub loudness: Option<bool>,
        /// -100 (left) to 100 (right).
        pub balance: Option<i8>,
        pub night_sound: Option<bool>,
        /// 0 is off. The highest level is `Capabilities.speechEnhancementLevels`.
        pub speech_enhancement: Option<u8>,
        /// 0 to 5.
        pub lip_sync: Option<u8>,
        pub surrounds_enabled: Option<bool>,
        /// -15 to 15.
        pub surround_tv_level: Option<i8>,
        /// -15 to 15.
        pub surround_music_level: Option<i8>,
        pub surround_music_mode: Option<SurroundMusicMode>,
        pub sub_enabled: Option<bool>,
        /// -15 to 15.
        pub sub_level: Option<i8>,
        /// 0 (automatic) or 50 to 110 Hz.
        pub sub_crossover: Option<u8>,
        /// -10 to 10.
        pub height_level: Option<i8>,
        /// Null when the room has no Trueplay tuning.
        pub trueplay: Option<bool>,
        /// 1 to 100: the level that full volume maps to.
        pub volume_limit: Option<u8>,
        pub output_fixed: Option<bool>,
    }

    #[derive(Copy, Eq)]
    pub enum SurroundMusicMode {
        Ambient,
        Full,
    }

    /// One sound setting to change. Ranges are those of `Sound`.
    #[derive(Copy, Eq)]
    #[serde(tag = "setting", content = "value")]
    pub enum SoundChange {
        Bass(i8),
        Treble(i8),
        Loudness(bool),
        Balance(i8),
        NightSound(bool),
        SpeechEnhancement(u8),
        LipSync(u8),
        SurroundsEnabled(bool),
        SurroundTvLevel(i8),
        SurroundMusicLevel(i8),
        SurroundMusicMode(SurroundMusicMode),
        SubEnabled(bool),
        SubLevel(i8),
        SubCrossover(u8),
        HeightLevel(i8),
        Trueplay(bool),
        VolumeLimit(u8),
        OutputFixed(bool),
    }
}
