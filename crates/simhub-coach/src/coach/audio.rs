use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::types::EarconCue;

/// A spoken or played coaching cue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioMessage {
    pub id: u64,
    pub priority: u8,
    /// Used to suppress duplicate messages for the same corner/rule.
    pub dedupe_key: String,
    pub cue: EarconCue,
    pub expires_at: Instant,
}

/// Backend abstraction so the engine can be tested without an audio device.
pub trait AudioBackend: Send {
    fn play_clip(&mut self, cue: EarconCue) -> Result<(), String>;
}

#[derive(Debug, Default)]
pub struct NoopAudioBackend;

impl AudioBackend for NoopAudioBackend {
    fn play_clip(&mut self, _cue: EarconCue) -> Result<(), String> {
        Ok(())
    }
}

/// A small, non-blocking audio queue with TTL and priority.
pub struct AudioOutput<B: AudioBackend> {
    backend: B,
    queue: VecDeque<AudioMessage>,
    next_id: u64,
    max_queue: usize,
    default_ttl: Duration,
}

impl<B: AudioBackend> AudioOutput<B> {
    pub fn new(backend: B) -> Self {
        Self {
            backend,
            queue: VecDeque::new(),
            next_id: 1,
            max_queue: 8,
            default_ttl: Duration::from_secs(4),
        }
    }

    pub fn with_limits(mut self, max_queue: usize, default_ttl: Duration) -> Self {
        self.max_queue = max_queue.max(1);
        self.default_ttl = default_ttl;
        self
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    pub fn enqueue(&mut self, priority: u8, dedupe_key: impl Into<String>, cue: EarconCue) {
        self.enqueue_with_ttl(priority, dedupe_key, cue, self.default_ttl);
    }

    pub fn enqueue_with_ttl(
        &mut self,
        priority: u8,
        dedupe_key: impl Into<String>,
        cue: EarconCue,
        ttl: Duration,
    ) {
        let now = Instant::now();
        self.prune(now);
        let dedupe_key = dedupe_key.into();
        if self
            .queue
            .iter()
            .any(|m| m.dedupe_key == dedupe_key && m.expires_at > now)
        {
            return;
        }
        let msg = AudioMessage {
            id: self.next_id,
            priority,
            dedupe_key,
            cue,
            expires_at: now + ttl,
        };
        self.next_id += 1;

        let insert_at = self
            .queue
            .iter()
            .position(|m| m.priority < msg.priority)
            .unwrap_or(self.queue.len());
        self.queue.insert(insert_at, msg);
        while self.queue.len() > self.max_queue {
            self.queue.pop_back();
        }
    }

    /// Plays at most one queued message. Intended to be called from a tick loop.
    pub fn pump(&mut self) -> Result<Option<AudioMessage>, String> {
        let now = Instant::now();
        self.prune(now);
        let Some(msg) = self.queue.pop_front() else {
            return Ok(None);
        };
        self.backend.play_clip(msg.cue)?;
        Ok(Some(msg))
    }

    fn prune(&mut self, now: Instant) {
        self.queue.retain(|m| m.expires_at > now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct RecordingBackend {
        played: Vec<EarconCue>,
    }

    impl AudioBackend for RecordingBackend {
        fn play_clip(&mut self, cue: EarconCue) -> Result<(), String> {
            self.played.push(cue);
            Ok(())
        }
    }

    #[test]
    fn higher_priority_messages_are_played_first() {
        let mut audio = AudioOutput::new(RecordingBackend::default());
        audio.enqueue(10, "a", EarconCue::LineError);
        audio.enqueue(90, "b", EarconCue::BrakeError);

        let played = audio.pump().unwrap().unwrap();
        assert_eq!(played.cue, EarconCue::BrakeError);
        assert_eq!(audio.backend_mut().played, vec![EarconCue::BrakeError]);
    }

    #[test]
    fn duplicate_messages_are_suppressed_while_active() {
        let mut audio = AudioOutput::new(RecordingBackend::default());
        audio.enqueue(50, "same", EarconCue::GoodTrailBraking);
        audio.enqueue(50, "same", EarconCue::GoodTrailBraking);

        assert_eq!(audio.len(), 1);
    }

    #[test]
    fn expired_messages_are_dropped_before_playback() {
        let mut audio = AudioOutput::new(RecordingBackend::default());
        audio.enqueue_with_ttl(50, "old", EarconCue::LineError, Duration::from_millis(0));

        let played = audio.pump().unwrap();
        assert!(played.is_none());
        assert!(audio.backend_mut().played.is_empty());
    }

    #[test]
    fn queue_capacity_drops_the_lowest_priority_cue() {
        let mut audio =
            AudioOutput::new(RecordingBackend::default()).with_limits(2, Duration::from_secs(4));
        audio.enqueue(10, "low", EarconCue::LineError);
        audio.enqueue(20, "middle", EarconCue::BrakeError);
        audio.enqueue(30, "high", EarconCue::GoodLine);

        assert_eq!(audio.len(), 2);
        assert_eq!(audio.pump().unwrap().unwrap().cue, EarconCue::GoodLine);
        assert_eq!(audio.pump().unwrap().unwrap().cue, EarconCue::BrakeError);
    }
}
