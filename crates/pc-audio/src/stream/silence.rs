use std::time::{Duration, Instant};

use crate::devices::{BYTES_PER_FRAME, FRAMES_PER_SECOND};

/// A shorter gap is only late data.
const GRACE: Duration = Duration::from_millis(100);
/// A longer gap means the PC slept: there is no point in making up for it.
const MOST: Duration = Duration::from_secs(1);

/// Windows delivers nothing while no program plays, and a speaker stops when its stream runs dry.
/// This works out how much silence keeps the stream in step with the clock.
pub(super) struct Silence {
    /// The stream holds sound or silence up to this moment.
    filled_until: Instant,
    last_sound: Instant,
    filling: bool,
}

impl Silence {
    pub fn new(now: Instant) -> Self {
        Self { filled_until: now, last_sound: now, filling: false }
    }

    /// Notes `bytes` of real sound.
    pub fn sound(&mut self, now: Instant, bytes: usize) {
        self.last_sound = now;
        self.filling = false;
        // Never ahead of the clock, or a fast sound card would shorten the next silence.
        self.filled_until = (self.filled_until + length(bytes)).min(now);
    }

    /// Bytes of silence to send now. Call it when no sound has arrived.
    pub fn missing(&mut self, now: Instant) -> usize {
        // A slow sound card falls behind the clock while music plays. Only a real gap may be
        // filled, or the music would be interrupted.
        if !self.filling && now - self.last_sound <= GRACE {
            return 0;
        }
        self.filling = true;
        if now - self.filled_until > MOST {
            self.filled_until = now - MOST;
        }
        let gap = (now - self.filled_until).as_nanos();
        let frames = usize::try_from(gap * u128::from(FRAMES_PER_SECOND) / 1_000_000_000);
        let bytes = frames.unwrap_or_default() * BYTES_PER_FRAME;
        self.filled_until += length(bytes);
        bytes
    }
}

fn length(bytes: usize) -> Duration {
    let frames = (bytes / BYTES_PER_FRAME) as u64;
    Duration::from_nanos(frames * 1_000_000_000 / u64::from(FRAMES_PER_SECOND))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: Duration = Duration::from_millis(10);
    const STEP_BYTES: usize = 480 * BYTES_PER_FRAME;

    #[test]
    fn silence_keeps_pace_with_the_clock() {
        let start = Instant::now();
        let mut silence = Silence::new(start);
        let sent: usize = (1..=1_000).map(|n| silence.missing(start + STEP * n)).sum();
        let expected = 1_000 * STEP_BYTES;
        assert!(expected - sent <= BYTES_PER_FRAME, "{sent} of {expected}");
        assert_eq!(sent % BYTES_PER_FRAME, 0);
    }

    #[test]
    fn music_from_a_slow_sound_card_is_never_interrupted() {
        let start = Instant::now();
        let mut silence = Silence::new(start);
        let mut now = start;
        // Each packet is 1% short, so the stream falls a second behind.
        for _ in 0..10_000 {
            now += STEP;
            silence.sound(now, STEP_BYTES / 100 * 99 / BYTES_PER_FRAME * BYTES_PER_FRAME);
            assert_eq!(silence.missing(now + STEP / 2), 0);
        }
        assert!(silence.missing(now + GRACE * 2) > 0, "a real gap is filled");
    }

    #[test]
    fn hours_of_sleep_do_not_become_hours_of_silence() {
        let start = Instant::now();
        let mut silence = Silence::new(start);
        let bytes = silence.missing(start + Duration::from_secs(8 * 3600));
        assert_eq!(bytes, FRAMES_PER_SECOND as usize * BYTES_PER_FRAME);
    }
}
