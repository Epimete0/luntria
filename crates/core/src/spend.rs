//! Estimates of what a machine spends. Google does not publish these numbers and its
//! API does not tell the balance: they come from measurements by users (December 2026).
//! The interface must always show them as approximate.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Rate {
    /// Compute units per hour.
    pub low: f32,
    pub high: f32,
}

pub fn rate(accelerator: &str) -> Option<Rate> {
    let (low, high) = match accelerator {
        "T4" => (1.1, 1.2),
        "L4" => (1.5, 1.9),
        "A100" => (5.3, 7.0),
        "G4" => (8.7, 12.4),
        _ => return None,
    };
    Some(Rate { low, high })
}

/// The most it should spend, with the high end of the range.
pub fn at_most(accelerator: &str, minutes: u32) -> Option<f32> {
    rate(accelerator).map(|r| r.high * minutes as f32 / 60.0)
}
