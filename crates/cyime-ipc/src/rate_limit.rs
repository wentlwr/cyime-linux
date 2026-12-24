use std::time::{Duration, Instant};

/// Shared token bucket settings. Requests are units of one token.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RateLimitConfig {
    pub rate_per_sec: f64,
    pub burst: f64,
}

impl RateLimitConfig {
    pub const DEFAULT_RATE_PER_SEC: f64 = 200.0;
    pub const DEFAULT_BURST: f64 = 400.0;

    pub fn new(rate_per_sec: f64, burst: f64) -> Self {
        RateLimitConfig {
            rate_per_sec,
            burst,
        }
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        const MIN_RATE: f64 = 1e-3;
        const MAX_RATE: f64 = 1e9;
        const MAX_BURST: f64 = 1e9;
        if !self.rate_per_sec.is_finite()
            || !(MIN_RATE..=MAX_RATE).contains(&self.rate_per_sec)
        {
            return Err(format!(
                "rate_per_sec must be a finite number within {MIN_RATE}..={MAX_RATE}"
            ));
        }
        if !self.burst.is_finite() || !(1.0..=MAX_BURST).contains(&self.burst) {
            return Err(format!(
                "burst must be a finite number within 1..={MAX_BURST}"
            ));
        }
        Ok(())
    }
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        RateLimitConfig {
            rate_per_sec: Self::DEFAULT_RATE_PER_SEC,
            burst: Self::DEFAULT_BURST,
        }
    }
}

pub(crate) struct TokenBucket {
    capacity: f64,
    tokens: f64,
    rate_per_sec: f64,
    last: Instant,
}

impl TokenBucket {
    pub(crate) fn new(config: RateLimitConfig) -> Self {
        let capacity = config.burst.max(1.0);
        TokenBucket {
            capacity,
            tokens: capacity,
            rate_per_sec: config.rate_per_sec.max(f64::MIN_POSITIVE),
            last: Instant::now(),
        }
    }

    pub(crate) fn allow_at(&mut self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.last = now;
        self.tokens = (self.tokens + elapsed * self.rate_per_sec).min(self.capacity);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }

    pub(crate) fn allow(&mut self) -> bool {
        self.allow_at(Instant::now())
    }

    pub(crate) fn retry_after(&self) -> Duration {
        let missing = (1.0 - self.tokens).max(0.0);
        Duration::try_from_secs_f64(missing / self.rate_per_sec)
            .unwrap_or(Duration::from_secs(3600))
    }
}

