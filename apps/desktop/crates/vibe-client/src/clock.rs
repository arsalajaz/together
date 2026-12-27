//! How far the server's clock is from ours, and how long a message takes there and back, as
//! `ClockSync` in `packages/shared` estimates it.

use std::collections::VecDeque;

/// Samples that count.
const WINDOW: usize = 12;
/// Longer than any answer is waited for.
const LONGEST_MS: f64 = 30_000.0;

#[derive(Debug, Clone, Copy)]
struct Sample {
    trip: f64,
    offset: f64,
}

/// All times are in milliseconds.
#[derive(Debug, Default)]
pub(crate) struct Clock {
    samples: VecDeque<Sample>,
    offset: f64,
    trip: Option<f64>,
}

impl Clock {
    /// Before anything is measured: what the server said when it let us in.
    pub fn begin(&mut self, server: f64, now: f64) {
        if self.samples.is_empty() {
            self.offset = server - now;
        }
    }

    /// Asked at `sent`, answered with the server's time, received at `now`.
    pub fn sample(&mut self, sent: f64, server: f64, now: f64) {
        let trip = now - sent;
        if !(0.0..=LONGEST_MS).contains(&trip) || !server.is_finite() {
            return;
        }
        let offset = server - (sent + trip / 2.0);
        self.samples.push_back(Sample { trip, offset });
        if self.samples.len() > WINDOW {
            self.samples.pop_front();
        }
        // The quickest answers tell the time best: what is slow is seldom slow both ways.
        let mut quickest: Vec<_> = self.samples.iter().copied().collect();
        quickest.sort_by(|a, b| a.trip.total_cmp(&b.trip));
        self.trip = Some(median(quickest.iter().map(|sample| sample.trip)));
        quickest.truncate(quickest.len().div_ceil(2));
        self.offset = median(quickest.iter().map(|sample| sample.offset));
    }

    /// The server's clock minus ours.
    pub fn offset(&self) -> f64 {
        self.offset
    }

    pub fn round_trip(&self) -> Option<f64> {
        self.trip
    }
}

fn median(values: impl Iterator<Item = f64>) -> f64 {
    let mut values: Vec<_> = values.collect();
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    match values.len() {
        0 => 0.0,
        even if even % 2 == 0 => (values[middle - 1] + values[middle]) / 2.0,
        _ => values[middle],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_of_the_way_is_the_way_there() {
        let mut clock = Clock::default();
        assert_eq!(clock.round_trip(), None);
        clock.begin(10_300.0, 10_000.0);
        assert_eq!(clock.offset(), 300.0);
        clock.sample(1_000.0, 1_550.0, 1_100.0);
        assert_eq!((clock.offset(), clock.round_trip()), (500.0, Some(100.0)));
        // A reconnect does not throw better knowledge away.
        clock.begin(99_999.0, 10_000.0);
        assert_eq!(clock.offset(), 500.0);
    }

    #[test]
    fn quick_answers_count_more() {
        let mut clock = Clock::default();
        for i in 0..5 {
            let sent = f64::from(i) * 1_000.0;
            clock.sample(sent, sent + 10.0 + 2_000.0, sent + 20.0);
        }
        for i in 5..10 {
            let sent = f64::from(i) * 1_000.0;
            clock.sample(sent, sent + 400.0 + 2_000.0, sent + 500.0);
        }
        assert!((clock.offset() - 2_000.0).abs() <= 1.0, "{clock:?}");
    }

    #[test]
    fn nonsense_and_old_samples_do_not_count() {
        let mut clock = Clock::default();
        clock.sample(100.0, 200.0, 50.0);
        clock.sample(100.0, f64::NAN, 150.0);
        clock.sample(100.0, 200.0, 50_000.0);
        assert_eq!(clock.round_trip(), None);
        clock.sample(0.0, 0.0, 9_000.0);
        for i in 0..12 {
            clock.sample(f64::from(i), f64::from(i) + 100.0, f64::from(i) + 2.0);
        }
        assert_eq!((clock.samples.len(), clock.round_trip()), (12, Some(2.0)));
        assert_eq!(median([4.0, 1.0, 3.0, 2.0].into_iter()), 2.5);
    }
}
