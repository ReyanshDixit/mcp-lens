use crate::format::format_timestamp_ms;
use maud::{Html, html};

const MINUTE_MS: i64 = 60_000;

fn inferred_range<T>(data: &[(i64, T)]) -> (i64, i64) {
    let from = data.iter().map(|(time, _)| *time).min().unwrap_or(0);
    let to = data.iter().map(|(time, _)| *time).max().unwrap_or(from);
    (from, to.saturating_add(MINUTE_MS))
}

pub fn calls_per_minute_svg(data: &[(i64, i64)], width: u32, height: u32) -> String {
    let (from, to) = inferred_range(data);
    calls_svg(data, width, height, from, to, MINUTE_MS).into_string()
}

pub fn cost_per_minute_svg(data: &[(i64, i128)], width: u32, height: u32) -> String {
    let (from, to) = inferred_range(data);
    cost_svg(data, width, height, from, to, MINUTE_MS).into_string()
}

pub fn calls_svg(
    data: &[(i64, i64)],
    width: u32,
    height: u32,
    from_ms: i64,
    to_ms: i64,
    bucket_ms: i64,
) -> Html {
    let widened: Vec<_> = data
        .iter()
        .map(|(time, count)| (*time, i128::from(*count)))
        .collect();
    chart(&widened, width, height, from_ms, to_ms, bucket_ms, false)
}

pub fn cost_svg(
    data: &[(i64, i128)],
    width: u32,
    height: u32,
    from_ms: i64,
    to_ms: i64,
    bucket_ms: i64,
) -> Html {
    chart(data, width, height, from_ms, to_ms, bucket_ms, true)
}

fn bucket_label(ms: i64) -> String {
    match ms {
        60_000 => "minute".into(),
        3_600_000 => "hour".into(),
        86_400_000 => "day".into(),
        ms if ms > 0 && ms % 60_000 == 0 => format!("{} minutes", ms / 60_000),
        ms => format!("{} ms", ms.max(1)),
    }
}

fn proportional_pixels(value: i128, maximum: i128, pixels: u32) -> u32 {
    if value <= 0 || maximum <= 0 || pixels == 0 {
        return 0;
    }
    if value >= maximum {
        return pixels;
    }
    let denominator = i128::from(pixels);
    let quotient = maximum / denominator;
    let remainder = maximum % denominator;
    let mut low = 0_u32;
    let mut high = pixels;
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        let k = i128::from(mid);
        let rest = remainder * k;
        let threshold = quotient * k + rest / denominator + i128::from(rest % denominator != 0);
        if value >= threshold {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    low
}

fn tick_label(time: i64) -> String {
    jiff::Timestamp::from_millisecond(time)
        .map(|timestamp| timestamp.strftime("%m-%d %H:%M").to_string())
        .unwrap_or_else(|_| time.to_string())
}

fn truncate_label(label: &str, max_chars: usize) -> String {
    if label.chars().count() <= max_chars {
        label.to_owned()
    } else {
        format!(
            "{}...",
            label
                .chars()
                .take(max_chars.saturating_sub(3))
                .collect::<String>()
        )
    }
}

fn exact_cost(value: i128) -> String {
    let value = value.max(0);
    format!("${}.{:08}", value / 100_000_000, value % 100_000_000)
}

fn chart(
    data: &[(i64, i128)],
    width: u32,
    height: u32,
    from_ms: i64,
    to_ms: i64,
    bucket_ms: i64,
    is_cost: bool,
) -> Html {
    let view_width = width.max(360);
    let view_height = height.max(160);
    let left = 12_u32;
    let right = view_width - 12;
    let top = 55_u32;
    let bottom = view_height - 35;
    let plot_width = right - left;
    let plot_height = bottom - top;
    let bucket = i128::from(bucket_ms.max(1));
    let from = i128::from(from_ms);
    let to = i128::from(to_ms);
    let extent = (to - from).max(1);
    let maximum = data
        .iter()
        .map(|(_, amount)| *amount)
        .max()
        .unwrap_or(0)
        .max(0);
    let label = bucket_label(bucket_ms);
    let title = if is_cost {
        format!("Cost per {label} (USD)")
    } else {
        format!("Calls per {label}")
    };
    let full_title = format!(
        "{title}: {} to {} UTC",
        format_timestamp_ms(from_ms),
        format_timestamp_ms(to_ms)
    );
    let exact_maximum = if is_cost {
        exact_cost(maximum)
    } else {
        maximum.to_string()
    };
    let maximum_label = truncate_label(&exact_maximum, 36);
    let unit = if is_cost { "USD" } else { "calls" };
    let exact_units = if is_cost {
        format!(" ({maximum} micro-cents)")
    } else {
        String::new()
    };
    let description = format!(
        "X-axis: UTC time; Y-axis: {unit} per {label}; maximum {exact_maximum}{exact_units}; {} occupied buckets. Missing buckets represent zero. Partial boundary buckets include only events in the selected range.",
        data.len(),
    );
    let midpoint = i64::try_from(from + (to - from) / 2).unwrap_or(from_ms);
    html! {
        svg xmlns="http://www.w3.org/2000/svg" width=(width) height=(height)
            viewBox=(format!("0 0 {view_width} {view_height}"))
            role="img" aria-label=(full_title) class="chart" {
            title { (full_title) }
            desc { (description) }
            text x=(left) y="16" font-size="13" fill="#0a0a0a" { (title) }
            text x=(left) y="40" font-size="11" fill="#0a0a0a" { "Max: " (maximum_label) }
            @if data.is_empty() {
                text x=(view_width / 2) y=(view_height / 2)
                    text-anchor="middle" font-size="13" fill="#0a0a0a" { "No data in this range" }
            } @else {
                line x1=(left) y1=(top) x2=(left) y2=(bottom) stroke="#0a0a0a" {}
                line x1=(left) y1=(bottom) x2=(right) y2=(bottom) stroke="#0a0a0a" {}
                @for (timestamp, value) in data {
                    @let offset = i128::from(*timestamp) - from;
                    @let start = offset.clamp(0, extent);
                    @let end = (offset + bucket).clamp(start, extent);
                    @let x = left + proportional_pixels(start, extent, plot_width);
                    @let next = left + proportional_pixels(end, extent, plot_width);
                    @let bar_width = next.saturating_sub(x).saturating_sub(1).max(1);
                    @let bar_height = proportional_pixels(*value, maximum, plot_height);
                    @let exact_value = if is_cost { exact_cost(*value) } else { value.to_string() };
                    rect x=(x.min(right - 1)) y=(bottom - bar_height)
                        width=(bar_width.min(right - x.min(right - 1))) height=(bar_height)
                        stroke="#0a0a0a" fill="#e5e5e5" {
                        title { (format_timestamp_ms(*timestamp)) " UTC: " (exact_value) }
                    }
                }
                text x=(left) y=(view_height - 12) font-size="10" text-anchor="start" fill="#0a0a0a" {
                    (truncate_label(&tick_label(from_ms), 14))
                }
                text x=(view_width / 2) y=(view_height - 12) font-size="10" text-anchor="middle" fill="#0a0a0a" {
                    (truncate_label(&tick_label(midpoint), 14))
                }
                text x=(right) y=(view_height - 12) font-size="10" text-anchor="end" fill="#0a0a0a" {
                    (truncate_label(&tick_label(to_ms), 14)) " UTC"
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_chart_is_accessible_and_has_no_rectangles() {
        let svg = calls_per_minute_svg(&[], 640, 180);
        assert!(svg.contains("role=\"img\""));
        assert!(svg.contains("aria-label=\"Calls per minute:"));
        assert!(svg.contains(
            "<title>Calls per minute: 1970-01-01 00:00:00 to 1970-01-01 00:01:00 UTC</title>"
        ));
        assert!(svg.contains("<desc>"));
        assert!(svg.contains("No data in this range"));
        assert!(!svg.contains("<rect"));
        assert!(cost_per_minute_svg(&[], 640, 180).contains("No data in this range"));
    }

    #[test]
    fn one_and_ten_data_points_render_one_rect_each() {
        let data = [(0, 1)];
        let svg = calls_per_minute_svg(&data, 800, 240);
        assert_eq!(svg.matches("<rect ").count(), 1);
        assert_eq!(svg.matches("</line>").count(), 2);
        assert!(svg.contains("width=\"800\" height=\"240\""));
        assert!(svg.contains("viewBox=\"0 0 800 240\""));
        assert!(svg.contains("fill=\"#e5e5e5\""));
        let data: Vec<_> = (0..10).map(|i| (i * MINUTE_MS, i)).collect();
        let svg = calls_per_minute_svg(&data, 800, 240);
        assert_eq!(svg.matches("<rect ").count(), 10);
        assert!(svg.contains("Max: 9"));
    }

    #[test]
    fn selected_range_and_bucket_duration_are_reflected_in_chart() {
        let data = [(3_600_000, 1), (7_200_000, 2)];
        let svg = calls_svg(&data, 600, 180, 0, 10_800_000, 3_600_000).into_string();
        assert!(svg.contains(
            "<title>Calls per hour: 1970-01-01 00:00:00 to 1970-01-01 03:00:00 UTC</title>"
        ));
        assert!(svg.contains("1970-01-01 00:00:00 to 1970-01-01 03:00:00 UTC"));
        assert_eq!(svg.matches("<rect ").count(), 2);
        assert!(svg.contains("x=\"204\""));
        assert!(svg.contains("x=\"396\""));
    }

    #[test]
    fn cost_aggregates_are_exact_even_at_i128_max() {
        let values = [(0, i128::MAX), (MINUTE_MS, i128::from(i64::MAX) * 2)];
        let svg = cost_per_minute_svg(&values, 800, 240);
        assert_eq!(svg.matches("<rect ").count(), 2);
        assert!(svg.contains(&exact_cost(i128::MAX)));
        assert!(svg.contains(&exact_cost(i128::from(i64::MAX) * 2)));
        assert!(svg.contains(&format!("{} micro-cents", i128::MAX)));
        assert!(svg.contains(&truncate_label(&exact_cost(i128::MAX), 36)));
        assert!(svg.contains("..."));
        assert_eq!(
            proportional_pixels(i128::MAX - 1, i128::MAX, u32::MAX),
            u32::MAX - 1
        );
        assert_eq!(proportional_pixels(0, i128::MAX, 100), 0);
        assert_eq!(proportional_pixels(i128::MAX, i128::MAX, 100), 100);
    }

    #[test]
    fn zero_values_and_tiny_dimensions_do_not_panic() {
        let svg = cost_per_minute_svg(&[(0, 0)], 1, 1);
        assert!(svg.contains("width=\"1\" height=\"1\""));
        assert!(svg.contains("viewBox=\"0 0 360 160\""));
        assert!(svg.contains("Max: $0.00000000"));
        assert_eq!(svg.matches("<rect ").count(), 1);
        assert!(svg.contains("height=\"0\""));
        let svg = calls_svg(
            &[(i64::MAX, 1)],
            u32::MAX,
            u32::MAX,
            i64::MIN,
            i64::MAX,
            i64::MAX,
        )
        .into_string();
        assert_eq!(svg.matches("<rect ").count(), 1);
    }
}
