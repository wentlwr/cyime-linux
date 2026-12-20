use std::time::{Duration, Instant};

/// Token bucket settings per connection. Requests are units of one token.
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
        if !self.rate_per_sec.is_finite() || self.rate_per_sec <= 0.0 {
            return Err("rate_per_sec must be a positive finite number".into());
        }
        if !self.burst.is_finite() || self.burst < 1.0 {
            return Err("burst must be a finite number >= 1".into());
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
        Duration::from_secs_f64(missing / self.rate_per_sec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_allows_burst_then_denies_and_refills() {
        let mut b = TokenBucket::new(RateLimitConfig::new(10.0, 3.0));
        let t0 = b.last;
        assert!(b.allow_at(t0));
        assert!(b.allow_at(t0));
        assert!(b.allow_at(t0));
        assert!(!b.allow_at(t0));
        assert!(!b.allow_at(t0 + Duration::from_millis(50)));
        assert!(b.allow_at(t0 + Duration::from_millis(100)));
        assert!(!b.allow_at(t0 + Duration::from_millis(100)));
    }

    #[test]
    fn bucket_caps_at_burst() {
        let mut b = TokenBucket::new(RateLimitConfig::new(100.0, 2.0));
        let t0 = b.last;
        assert!(b.allow_at(t0 + Duration::from_secs(10)));
        assert!(b.allow_at(t0 + Duration::from_secs(10)));
        assert!(!b.allow_at(t0 + Duration::from_secs(10)));
    }

    #[test]
    fn config_validation() {
        assert!(RateLimitConfig::default().validate().is_ok());
        assert!(RateLimitConfig::new(0.0, 1.0).validate().is_err());
        assert!(RateLimitConfig::new(1.0, 0.5).validate().is_err());
        assert!(RateLimitConfig::new(f64::NAN, 1.0).validate().is_err());
    }
}
