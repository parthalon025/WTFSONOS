//! EQ and the other sound settings. Only what the room supports is read or written.

use super::{
    capabilities::{capabilities, player_info},
    optional, zone,
};
use crate::{
    controller::SonosController,
    error::{Error, Result},
    household::To,
    soap::{Args, Service, SoapResponse},
    types::{Capabilities, RoomId, Sound, SoundChange, SurroundMusicMode},
};

const MASTER: (&str, &str) = ("Channel", "Master");

pub async fn get_sound(c: &SonosController, room: RoomId) -> Result<Sound> {
    let zone = zone(c, &room).await?;
    let can = capabilities(c, &zone).await?;
    let crossover = can.sub && player_info(c, &zone.primary().id).await?.can_tune_crossover();

    let read = async |supported: bool, action: &str, args: Args<'_>| {
        if !supported {
            return Ok::<_, Error>(None);
        }
        optional(rendering(c, &room, action, args).await)
    };
    let eq = async |supported: bool, kind: &str| {
        let answer = read(supported, "GetEQ", &[("EQType", kind)]).await?;
        Ok::<_, Error>(answer.and_then(|a| a.number::<i32>("CurrentValue").ok()))
    };
    let channel = async |name: &str| {
        let answer = read(can.balance, "GetVolume", &[("Channel", name)]).await?;
        Ok::<_, Error>(answer.and_then(|a| a.number::<i32>("CurrentVolume").ok()))
    };
    let speech = can.speech_enhancement_levels;

    let (bass, treble, loudness, left, right, night) = tokio::join!(
        read(true, "GetBass", &[]),
        read(true, "GetTreble", &[]),
        read(true, "GetLoudness", &[MASTER]),
        channel("LF"),
        channel("RF"),
        eq(can.night_sound, "NightMode"),
    );
    let (dialog, speech_switch, lip_sync, surrounds, tv_level, music_level) = tokio::join!(
        eq(speech > 0, "DialogLevel"),
        eq(speech > 1, "SpeechEnhanceEnabled"),
        eq(can.lip_sync, "AudioDelay"),
        eq(can.surrounds, "SurroundEnable"),
        eq(can.surrounds, "SurroundLevel"),
        eq(can.surrounds, "MusicSurroundLevel"),
    );
    let (music_mode, sub, sub_level, sub_crossover, height, limit) = tokio::join!(
        eq(can.surrounds, "SurroundMode"),
        eq(can.sub, "SubEnable"),
        eq(can.sub, "SubGain"),
        eq(crossover, "SubCrossover"),
        eq(can.height, "HeightChannelLevel"),
        eq(can.volume_limit, "VolumeScalingFactor"),
    );
    let (trueplay, fixed) = tokio::join!(
        read(can.trueplay, "GetRoomCalibrationStatus", &[]),
        read(can.fixed_output, "GetOutputFixed", &[]),
    );

    let number =
        |answer: Option<SoapResponse>, name: &str| answer.and_then(|a| a.number::<i8>(name).ok());
    let flag = |answer: Option<SoapResponse>, name: &str| answer.and_then(|a| a.flag(name).ok());
    let signed = |value: Option<i32>| value.and_then(|v| i8::try_from(v).ok());
    let unsigned = |value: Option<i32>| value.and_then(|v| u8::try_from(v).ok());
    let on = |value: Option<i32>| value.map(|v| v != 0);

    let speech_switch = speech_switch?;
    Ok(Sound {
        bass: number(bass?, "CurrentBass"),
        treble: number(treble?, "CurrentTreble"),
        loudness: flag(loudness?, "CurrentLoudness"),
        balance: signed(left?.zip(right?).map(|(left, right)| right - left)),
        night_sound: on(night?),
        // With a separate switch the level only counts while the switch is on.
        speech_enhancement: match speech_switch {
            Some(0) => dialog?.map(|_| 0),
            Some(_) => unsigned(dialog?).map(|level| level.max(1)),
            None => unsigned(dialog?),
        },
        lip_sync: unsigned(lip_sync?),
        surrounds_enabled: on(surrounds?),
        surround_tv_level: signed(tv_level?),
        surround_music_level: signed(music_level?),
        surround_music_mode: music_mode?.map(|mode| {
            if mode == 0 { SurroundMusicMode::Ambient } else { SurroundMusicMode::Full }
        }),
        sub_enabled: on(sub?),
        sub_level: signed(sub_level?),
        sub_crossover: unsigned(sub_crossover?),
        height_level: signed(height?),
        trueplay: flag(trueplay?, "RoomCalibrationEnabled"),
        volume_limit: unsigned(limit?),
        output_fixed: flag(fixed?, "CurrentFixed"),
    })
}

pub async fn set_sound(c: &SonosController, room: RoomId, change: SoundChange) -> Result<()> {
    let zone = zone(c, &room).await?;
    let can = capabilities(c, &zone).await?;
    let crossover = can.sub && player_info(c, &zone.primary().id).await?.can_tune_crossover();
    check(&can, crossover, change)?;

    let room = &room;
    let write =
        async |action: &str, args: Args<'_>| rendering(c, room, action, args).await.map(drop);
    let eq = async |kind: &str, value: i32| {
        let value = value.to_string();
        write("SetEQ", &[("EQType", kind), ("DesiredValue", &value)]).await
    };
    match change {
        SoundChange::Bass(v) => write("SetBass", &[("DesiredBass", &v.to_string())]).await,
        SoundChange::Treble(v) => write("SetTreble", &[("DesiredTreble", &v.to_string())]).await,
        SoundChange::Loudness(on) => {
            write("SetLoudness", &[MASTER, ("DesiredLoudness", bit(on))]).await
        }
        SoundChange::Balance(balance) => {
            // Balance turns one side down: each side is a percentage of the volume.
            let left = (100 - i32::from(balance)).min(100).to_string();
            let right = (100 + i32::from(balance)).min(100).to_string();
            write("SetVolume", &[("Channel", "LF"), ("DesiredVolume", &left)]).await?;
            write("SetVolume", &[("Channel", "RF"), ("DesiredVolume", &right)]).await
        }
        SoundChange::NightSound(on) => eq("NightMode", on.into()).await,
        SoundChange::SpeechEnhancement(level) => {
            if can.speech_enhancement_levels > 1 {
                eq("SpeechEnhanceEnabled", (level > 0).into()).await?;
                if level == 0 {
                    return Ok(());
                }
            }
            eq("DialogLevel", level.into()).await
        }
        SoundChange::LipSync(v) => eq("AudioDelay", v.into()).await,
        SoundChange::SurroundsEnabled(on) => eq("SurroundEnable", on.into()).await,
        SoundChange::SurroundTvLevel(v) => eq("SurroundLevel", v.into()).await,
        SoundChange::SurroundMusicLevel(v) => eq("MusicSurroundLevel", v.into()).await,
        SoundChange::SurroundMusicMode(mode) => {
            eq("SurroundMode", (mode == SurroundMusicMode::Full).into()).await
        }
        SoundChange::SubEnabled(on) => eq("SubEnable", on.into()).await,
        SoundChange::SubLevel(v) => eq("SubGain", v.into()).await,
        SoundChange::SubCrossover(v) => eq("SubCrossover", v.into()).await,
        SoundChange::HeightLevel(v) => eq("HeightChannelLevel", v.into()).await,
        SoundChange::Trueplay(on) => {
            write("SetRoomCalibrationStatus", &[("RoomCalibrationEnabled", bit(on))]).await
        }
        SoundChange::VolumeLimit(v) => eq("VolumeScalingFactor", v.into()).await,
        SoundChange::OutputFixed(on) => write("SetOutputFixed", &[("DesiredFixed", bit(on))]).await,
    }
}

pub async fn reset_sound(c: &SonosController, room: RoomId) -> Result<Sound> {
    rendering(c, &room, "ResetBasicEQ", &[]).await?;
    get_sound(c, room).await
}

/// Refuses what the room cannot do, and values outside the ranges of `Sound`.
fn check(can: &Capabilities, crossover: bool, change: SoundChange) -> Result<()> {
    use SoundChange as C;
    let within = |value: i32, low: i32, high: i32| (low..=high).contains(&value);
    let (supported, name, fits) = match change {
        C::Bass(v) => (true, "bass", within(v.into(), -10, 10)),
        C::Treble(v) => (true, "treble", within(v.into(), -10, 10)),
        C::Loudness(_) => (true, "loudness", true),
        C::Balance(v) => (can.balance, "balance", within(v.into(), -100, 100)),
        C::NightSound(_) => (can.night_sound, "Night Sound", true),
        C::SpeechEnhancement(v) => {
            let levels = can.speech_enhancement_levels;
            (levels > 0, "Speech Enhancement", v <= levels)
        }
        C::LipSync(v) => (can.lip_sync, "lip sync", v <= 5),
        C::SurroundsEnabled(_) | C::SurroundMusicMode(_) => (can.surrounds, "surrounds", true),
        C::SurroundTvLevel(v) | C::SurroundMusicLevel(v) => {
            (can.surrounds, "surrounds", within(v.into(), -15, 15))
        }
        C::SubEnabled(_) => (can.sub, "a Sub", true),
        C::SubLevel(v) => (can.sub, "a Sub", within(v.into(), -15, 15)),
        C::SubCrossover(v) => (crossover, "Sub crossover", v == 0 || (50..=110).contains(&v)),
        C::HeightLevel(v) => (can.height, "height channels", within(v.into(), -10, 10)),
        C::Trueplay(_) => (can.trueplay, "Trueplay without a tuning", true),
        C::VolumeLimit(v) => (can.volume_limit, "a volume limit", (1..=100).contains(&v)),
        C::OutputFixed(_) => (can.fixed_output, "a fixed output level", true),
    };
    if !supported {
        return Err(Error::NotSupported(name.to_owned()));
    }
    if !fits {
        return Err(Error::InvalidInput(format!("That value for {name} is out of range.")));
    }
    Ok(())
}

fn bit(on: bool) -> &'static str {
    if on { "1" } else { "0" }
}

async fn rendering(
    c: &SonosController,
    room: &RoomId,
    action: &str,
    args: Args<'_>,
) -> Result<SoapResponse> {
    c.household.call(To::Room(room), Service::RenderingControl, action, args).await
}
