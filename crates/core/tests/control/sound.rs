//! EQ and sound settings, with what each room supports.

use wtfsonos_core::{Caller, Controller, Error, types::*};
use wtfsonos_fake::rooms::*;

use crate::{setup, setup_as};

#[tokio::test]
async fn only_what_a_room_supports_has_a_value() {
    let s = setup().await;
    let cinema = s.controller.get_sound(s.room(CINEMA)).await.unwrap();
    assert_eq!((cinema.bass, cinema.treble, cinema.loudness), (Some(0), Some(0), Some(true)));
    assert_eq!(cinema.night_sound, Some(false));
    assert_eq!(cinema.speech_enhancement, Some(0));
    assert_eq!(cinema.surround_music_mode, Some(SurroundMusicMode::Full));
    assert_eq!((cinema.sub_enabled, cinema.sub_level), (Some(true), Some(0)));
    assert_eq!(cinema.sub_crossover, Some(0));
    assert_eq!((cinema.trueplay, cinema.volume_limit), (Some(true), Some(100)));
    assert_eq!(cinema.output_fixed, None);

    let boathouse = s.controller.get_sound(s.room(BOATHOUSE)).await.unwrap();
    assert_eq!(boathouse.bass, Some(0));
    assert_eq!(boathouse.night_sound, None);
    assert_eq!(boathouse.speech_enhancement, None);
    assert_eq!(
        (boathouse.sub_level, boathouse.height_level, boathouse.trueplay),
        (None, None, None)
    );
}

#[tokio::test]
async fn each_setting_is_written_as_the_speaker_names_it() {
    use SoundChange as C;
    let s = setup().await;
    let room = s.room(CINEMA);
    let changes = [
        C::Bass(-3),
        C::Treble(4),
        C::Loudness(false),
        C::NightSound(true),
        C::SpeechEnhancement(3),
        C::LipSync(2),
        C::SurroundsEnabled(false),
        C::SurroundTvLevel(-15),
        C::SurroundMusicLevel(15),
        C::SurroundMusicMode(SurroundMusicMode::Ambient),
        C::SubEnabled(false),
        C::SubLevel(5),
        C::SubCrossover(80),
        C::HeightLevel(-10),
        C::Trueplay(false),
        C::VolumeLimit(70),
    ];
    for change in changes {
        s.controller.set_sound(room.clone(), change).await.unwrap();
    }
    let sent = s.sent();
    assert_eq!(sent[0], "Cinema SetBass DesiredBass=-3");
    assert!(sent.contains(&"Cinema SetEQ EQType=SubGain DesiredValue=5".to_owned()), "{sent:?}");
    let sound = s.controller.get_sound(room).await.unwrap();
    assert_eq!(
        sound,
        Sound {
            bass: Some(-3),
            treble: Some(4),
            loudness: Some(false),
            balance: None,
            night_sound: Some(true),
            speech_enhancement: Some(3),
            lip_sync: Some(2),
            surrounds_enabled: Some(false),
            surround_tv_level: Some(-15),
            surround_music_level: Some(15),
            surround_music_mode: Some(SurroundMusicMode::Ambient),
            sub_enabled: Some(false),
            sub_level: Some(5),
            sub_crossover: Some(80),
            height_level: Some(-10),
            trueplay: Some(false),
            volume_limit: Some(70),
            output_fixed: None,
        }
    );
}

#[tokio::test]
async fn speech_enhancement_is_switched_off_on_its_own() {
    let s = setup().await;
    let room = s.room(CINEMA);
    s.controller.set_sound(room.clone(), SoundChange::SpeechEnhancement(0)).await.unwrap();
    assert_eq!(s.sent(), ["Cinema SetEQ EQType=SpeechEnhanceEnabled DesiredValue=0"]);
}

#[tokio::test]
async fn unsupported_and_out_of_range_settings_send_nothing() {
    use SoundChange as C;
    let s = setup().await;
    for change in [C::NightSound(true), C::SubLevel(1), C::Trueplay(true), C::SubCrossover(80)] {
        let result = s.controller.set_sound(s.room(BOATHOUSE), change).await;
        assert!(matches!(result, Err(Error::NotSupported(_))), "{change:?}: {result:?}");
    }
    for change in [C::Bass(11), C::SubCrossover(40), C::SpeechEnhancement(5), C::VolumeLimit(0)] {
        let result = s.controller.set_sound(s.room(CINEMA), change).await;
        assert!(matches!(result, Err(Error::InvalidInput(_))), "{change:?}: {result:?}");
    }
    s.assert_nothing_sent();
}

#[tokio::test]
async fn balance_turns_one_side_down_for_anyone() {
    for caller in [Caller::Person, Caller::Assistant] {
        let s = setup_as(caller).await;
        let room = s.room(OBSERVATORY);
        s.controller.set_sound(room.clone(), SoundChange::Balance(-40)).await.unwrap();
        assert_eq!(
            s.sent(),
            [
                "Observatory SetVolume Channel=LF DesiredVolume=100",
                "Observatory SetVolume Channel=RF DesiredVolume=60",
            ]
        );
        assert_eq!(s.controller.get_sound(room.clone()).await.unwrap().balance, Some(-40));
        s.controller.set_sound(room, SoundChange::Balance(0)).await.unwrap();
        let sent = s.sent();
        assert!(sent.iter().all(|c| c.ends_with("DesiredVolume=100")), "{sent:?}");
    }
}

#[tokio::test]
async fn a_fixed_output_is_set_and_shown() {
    let s = setup().await;
    let room = s.room(WORKSHOP);
    s.controller.set_sound(room.clone(), SoundChange::OutputFixed(true)).await.unwrap();
    assert!(s.read_room(WORKSHOP).await.fixed_volume);
    assert_eq!(s.controller.get_sound(room).await.unwrap().output_fixed, Some(true));
}

#[tokio::test]
async fn basic_settings_are_reset() {
    let s = setup().await;
    let room = s.room(BOATHOUSE);
    s.controller.set_sound(room.clone(), SoundChange::Bass(6)).await.unwrap();
    let sound = s.controller.reset_sound(room).await.unwrap();
    assert_eq!((sound.bass, sound.loudness), (Some(0), Some(true)));
}

#[tokio::test]
async fn an_assistant_cannot_change_the_limit_or_the_output() {
    let s = setup_as(Caller::Assistant).await;
    let limit = s.controller.set_sound(s.room(CINEMA), SoundChange::VolumeLimit(100)).await;
    assert!(matches!(limit, Err(Error::AssistantNotAllowed(_))));
    let output = s.controller.set_sound(s.room(WORKSHOP), SoundChange::OutputFixed(true)).await;
    assert!(matches!(output, Err(Error::AssistantNotAllowed(_))));
    s.assert_nothing_sent();
}

/// Real speakers answer for parts they do not have: a soundbar without a Sub or surrounds, and
/// lamps, both return values. Only bonded parts and capable models make a control.
#[tokio::test]
async fn an_answer_alone_does_not_make_a_sound_control() {
    use SoundChange as C;
    let s = setup().await;
    {
        let mut state = s.fake.state();
        let answered = [
            ("SubEnable", 1),
            ("SubGain", 0),
            ("SubCrossover", 0),
            ("SurroundEnable", 1),
            ("SurroundLevel", 0),
            ("MusicSurroundLevel", 0),
            ("SurroundMode", 1),
            ("HeightChannelLevel", 0),
        ];
        state.primary_mut(BOATHOUSE).eq.extend(answered);
        // The soundbar on its own, without its surrounds and Sub.
        let soundbar = state.primary(CINEMA).id.clone();
        state.players.retain(|p| p.bond.as_ref().is_none_or(|bond| bond.primary != soundbar));
    }

    for (room, height) in [(BOATHOUSE, None), (CINEMA, Some(0))] {
        let sound = s.controller.get_sound(s.room(room)).await.unwrap();
        assert_eq!(
            (sound.sub_enabled, sound.sub_level, sound.sub_crossover),
            (None, None, None),
            "{room}"
        );
        assert_eq!(
            (sound.surrounds_enabled, sound.surround_tv_level, sound.surround_music_mode),
            (None, None, None),
            "{room}"
        );
        assert_eq!(sound.height_level, height, "{room}");
    }
    for change in [C::SubLevel(1), C::SurroundTvLevel(1), C::HeightLevel(1)] {
        let result = s.controller.set_sound(s.room(BOATHOUSE), change).await;
        assert!(matches!(result, Err(Error::NotSupported(_))), "{change:?}: {result:?}");
    }
}
