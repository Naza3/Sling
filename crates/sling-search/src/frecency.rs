/// Computes a time-decayed Frecency boost from launch frequency and recency.
///
/// Mirrors classic Mozilla/Raycast Frecency buckets:
/// - `< 1 hour`   -> 4.0x
/// - `< 24 hours` -> 2.5x
/// - `< 7 days`   -> 1.6x
/// - `< 30 days`  -> 1.0x
/// - `older`      -> 0.5x
pub fn frecency_boost(launch_count: u32, last_launched_at: Option<i64>, now_unix: i64) -> i32 {
    if launch_count == 0 {
        return 0;
    }
    let multiplier = match last_launched_at {
        Some(ts) => {
            let age = (now_unix - ts).max(0);
            if age < 3_600 {
                4.0
            } else if age < 86_400 {
                2.5
            } else if age < 7 * 86_400 {
                1.6
            } else if age < 30 * 86_400 {
                1.0
            } else {
                0.5
            }
        }
        None => 0.75,
    };

    let weighted = (launch_count.min(200) as f64) * multiplier * 3.0;
    (weighted.round() as i32).min(600)
}

/// Strong boost when a user repeatedly selected this `app_id` for the exact normalized query.
pub fn query_memory_boost(hit_count: u32) -> i32 {
    if hit_count == 0 {
        return 0;
    }
    420 + ((hit_count as i32).saturating_sub(1) * 60).min(360)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_launches_outrank_stale_launches() {
        let now = 1_700_000_000;
        let recent = frecency_boost(5, Some(now - 300), now);
        let stale = frecency_boost(5, Some(now - 60 * 86_400), now);
        assert!(recent > stale * 4);
    }

    #[test]
    fn query_memory_provides_decisive_boost() {
        assert_eq!(query_memory_boost(0), 0);
        assert!(query_memory_boost(1) >= 420);
        assert!(query_memory_boost(5) > query_memory_boost(1));
    }
}
