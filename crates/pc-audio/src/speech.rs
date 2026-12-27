use windows::{
    Media::SpeechSynthesis::SpeechSynthesizer, Storage::Streams::DataReader, core::HSTRING,
};
use wtfsonos_core::{Error, Result};

/// Speaks a text with the user's Windows voice into a WAV file. Nothing is heard on this PC.
/// Blocks: not for async threads.
pub(crate) fn speak(text: &str) -> Result<Vec<u8>> {
    let speak = || -> windows::core::Result<Vec<u8>> {
        let voice = SpeechSynthesizer::new()?;
        let stream = voice.SynthesizeTextToStreamAsync(&HSTRING::from(text))?.join()?;
        let size = u32::try_from(stream.Size()?).unwrap_or(u32::MAX);
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        let read = reader.LoadAsync(size)?.join()?;
        let mut file = vec![0; read as usize];
        reader.ReadBytes(&mut file)?;
        Ok(file)
    };
    speak().map_err(|e| Error::System(format!("the Windows voice failed, {}", e.code())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::wav;

    /// Run by hand: a build machine may have no voices. It makes a file and no sound.
    #[test]
    #[ignore = "uses the Windows voices of this PC"]
    fn a_voice_speaks_into_a_wav_file() {
        let file = speak("Dinner is ready").unwrap();
        let duration = wav::duration(&file).unwrap();
        assert!((0.5..5.0).contains(&duration.as_secs_f32()), "{duration:?}");
        assert!(file.iter().skip(1_000).any(|b| *b > 16), "it is not silent");
    }
}
