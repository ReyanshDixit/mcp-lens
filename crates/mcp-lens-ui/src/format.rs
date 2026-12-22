use mcp_lens_core::cost::CallStatus;

pub(crate) fn format_micro_cents_to_usd(micro_cents: i64) -> String {
    format_aggregate_micro_cents_to_usd(i128::from(micro_cents))
}

fn round_nonnegative(amount: i128, divisor: i128) -> i128 {
    amount / divisor + i128::from(amount % divisor >= divisor / 2)
}

pub(crate) fn format_aggregate_micro_cents_to_usd(micro_cents: i128) -> String {
    if micro_cents < 0 {
        tracing::warn!(%micro_cents, "negative cost encountered in dashboard");
        return "$0.0000".into();
    }
    let amount = micro_cents;
    let (places, divisor, scale) = if round_nonnegative(amount, 10_000) < 10_000 {
        (4, 10_000, 10_000)
    } else {
        (2, 1_000_000, 100)
    };
    let rounded = round_nonnegative(amount, divisor);
    let whole = (rounded / scale).to_string();
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("${grouped}.{:0places$}", rounded % scale)
}

pub(crate) fn format_latency_ms(ms: u64) -> String {
    if ms < 1000 {
        return format!("{ms} ms");
    }
    let hundredths = (u128::from(ms) + 5) / 10;
    format!("{}.{:02} s", hundredths / 100, hundredths % 100)
}

pub(crate) fn format_timestamp_ms(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .map(|timestamp| timestamp.strftime("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|_| "Invalid UTC timestamp".into())
}

pub(crate) fn format_status(status: &str) -> &'static str {
    match status {
        "ok" => "<span class=\"badge ok\">ok</span>",
        "error" => "<span class=\"badge error\">error</span>",
        "timeout" => "<span class=\"badge timeout\">timeout</span>",
        _ => "<span class=\"badge neutral\">unknown</span>",
    }
}

pub(crate) fn call_status(status: CallStatus) -> &'static str {
    match status {
        CallStatus::Ok => "ok",
        CallStatus::Error => "error",
        CallStatus::Timeout => "timeout",
    }
}

pub(crate) fn pretty_json(json: &str) -> String {
    serde_json::from_str::<serde_json::Value>(json)
        .ok()
        .and_then(|value| serde_json::to_string_pretty(&value).ok())
        .unwrap_or_else(|| json.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usd_precision_and_large_values() {
        assert_eq!(format_micro_cents_to_usd(0), "$0.0000");
        assert_eq!(format_micro_cents_to_usd(-1), "$0.0000");
        assert_eq!(format_micro_cents_to_usd(1_230_000), "$0.0123");
        assert_eq!(format_micro_cents_to_usd(1_234_000_000), "$12.34");
        assert_eq!(format_micro_cents_to_usd(123_456_000_000), "$1,234.56");
        assert_eq!(format_micro_cents_to_usd(5000), "$0.0001");
        assert_eq!(format_micro_cents_to_usd(i64::MAX), "$92,233,720,368.55");
    }

    #[test]
    fn aggregate_usd_rounding_does_not_overflow_i128() {
        assert_eq!(
            format_aggregate_micro_cents_to_usd(18_446_744_073_833_008_403),
            "$184,467,440,738.33"
        );
        assert_eq!(
            format_aggregate_micro_cents_to_usd(i128::MAX),
            "$1,701,411,834,604,692,317,316,873,037,158.84"
        );
    }

    #[test]
    fn usd_switches_precision_when_rounding_crosses_one_dollar() {
        assert_eq!(format_micro_cents_to_usd(99_994_999), "$0.9999");
        assert_eq!(format_micro_cents_to_usd(99_995_000), "$1.00");
        assert_eq!(format_micro_cents_to_usd(99_999_999), "$1.00");
        assert_eq!(format_micro_cents_to_usd(100_000_000), "$1.00");
    }

    #[test]
    fn latency_boundary_and_large_values() {
        assert_eq!(format_latency_ms(0), "0 ms");
        assert_eq!(format_latency_ms(342), "342 ms");
        assert_eq!(format_latency_ms(999), "999 ms");
        assert_eq!(format_latency_ms(1000), "1.00 s");
        assert_eq!(format_latency_ms(1245), "1.25 s");
        assert_eq!(format_latency_ms(u64::MAX), "18446744073709551.62 s");
    }

    #[test]
    fn utc_time_and_out_of_range_values() {
        assert_eq!(format_timestamp_ms(0), "1970-01-01 00:00:00");
        assert_eq!(format_timestamp_ms(-1000), "1969-12-31 23:59:59");
        assert_eq!(
            format_timestamp_ms(1_700_000_000_000),
            "2023-11-14 22:13:20"
        );
        assert_eq!(format_timestamp_ms(i64::MAX), "Invalid UTC timestamp");
    }

    #[test]
    fn status_badges_are_fixed_markup() {
        assert_eq!(format_status("ok"), "<span class=\"badge ok\">ok</span>");
        assert_eq!(
            format_status("error"),
            "<span class=\"badge error\">error</span>"
        );
        assert_eq!(
            format_status("timeout"),
            "<span class=\"badge timeout\">timeout</span>"
        );
        assert!(!format_status("<script>").contains("script"));
    }
}
