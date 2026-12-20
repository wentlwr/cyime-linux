use cyime_protocol::Stats;
use std::time::Instant;

#[derive(Debug, Default)]
pub(crate) struct Counters {
    pub keys_routed: u64,
    pub commits: u64,
    pub candidates_committed: u64,
    pub sentence_edits: u64,
    pub forgets: u64,
    pub stale_commands_rejected: u64,
}

impl Counters {
    pub fn snapshot(&self, start: Instant) -> Stats {
        Stats {
            uptime_ms: start.elapsed().as_millis() as u64,
            keys_routed: self.keys_routed,
            commits: self.commits,
            candidates_committed: self.candidates_committed,
            sentence_edits: self.sentence_edits,
            forgets: self.forgets,
            asr_sessions: 0,
            stale_commands_rejected: self.stale_commands_rejected,
        }
    }
}
