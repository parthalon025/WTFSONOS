//! What PC sound needs from Windows. `windows.rs` provides it; tests use a fake.

use wtfsonos_core::{
    Result,
    types::{AudioOutput, OutputId},
};

/// Every stream is 16-bit stereo at this rate.
pub(crate) const FRAMES_PER_SECOND: u32 = 48_000;
pub(crate) const BYTES_PER_FRAME: usize = 4;

/// An output that nothing plays on still reports a peak of about 1e-9.
const AUDIBLE: f32 = 0.0001;

/// How an output is used right now.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Usage {
    /// It is the Windows default output.
    pub selected: bool,
    /// Loudest sample, 0 to 1.
    pub peak: f32,
}

impl Usage {
    pub fn audible(self) -> bool {
        self.peak > AUDIBLE
    }
}

/// Calls block for a few milliseconds and work on any thread. For an output that was removed from
/// this PC they fail with `ItemNotFound`; one that is only unplugged can still be renamed.
pub(crate) trait Devices: Send + Sync {
    /// See [`crate::PcAudio::outputs`] for the order.
    fn outputs(&self) -> Result<Vec<AudioOutput>>;
    fn default_output(&self) -> Result<Option<OutputId>>;
    /// An output that is unplugged is not in use.
    fn usage(&self, output: &OutputId) -> Result<Usage>;
    /// The part of the name a user can change, without the name of the sound card.
    fn name(&self, output: &OutputId) -> Result<String>;
    fn set_name(&self, output: &OutputId, name: &str) -> Result<()>;
    fn set_default_output(&self, output: &OutputId) -> Result<()>;
    /// Listens to what plays on an output. Use the result on the same thread.
    fn capture(&self, output: &OutputId) -> Result<Box<dyn Capture>>;
}

pub(crate) trait Capture {
    /// Adds everything that played since the last call, without waiting for more. Adds nothing
    /// while no program uses the output.
    fn read(&mut self, sound: &mut Vec<u8>) -> Result<()>;
}

/// What tells whether an output can be given up for a room.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Traits {
    pub active: bool,
    pub is_default: bool,
    pub audible: bool,
    /// A digital or display output: these often have nothing connected that makes sound.
    pub digital: bool,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Traits {
    /// Sorts the best spare output first.
    pub fn rank(self) -> impl Ord {
        (!self.active, self.is_default, self.audible, !self.digital)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_spare_output_comes_first_and_the_default_last_among_active_ones() {
        let digital = Traits { active: true, is_default: false, audible: false, digital: true };
        let speakers = Traits { digital: false, ..digital };
        let playing = Traits { audible: true, ..digital };
        let default = Traits { is_default: true, ..digital };
        let unplugged = Traits { active: false, ..digital };
        let mut all = [unplugged, default, playing, speakers, digital];
        all.sort_by_key(|t| t.rank());
        assert_eq!(all, [digital, speakers, playing, default, unplugged]);
    }

    #[test]
    fn an_idle_output_is_not_audible() {
        assert!(!Usage { selected: true, peak: 1e-9 }.audible());
        assert!(Usage { selected: false, peak: 0.01 }.audible());
    }
}
