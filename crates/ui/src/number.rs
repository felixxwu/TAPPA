//! How the game writes numbers for the player: whole numbers with thousands separators ("12,500"), money in pounds cut to three digits ("£12.5K").

pub fn grouped(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if n < 0 {
        out.push('-');
    }
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(d);
    }
    out
}

pub fn signed(n: i64) -> String {
    if n < 0 { grouped(n) } else { format!("+{}", grouped(n)) }
}

pub fn money(n: i64) -> String {
    let sign = if n < 0 { "-" } else { "" };
    let n = n.unsigned_abs();
    let step = 10u64.pow(n.checked_ilog10().unwrap_or(0).saturating_sub(2));
    let n = n / step * step;
    let (unit, suffix) = [(1_000_000_000_000, "T"), (1_000_000_000, "B"), (1_000_000, "M"), (1_000, "K")].into_iter().find(|u| n >= u.0).unwrap_or((1, ""));
    let fraction = format!("{:0w$}", n % unit, w = unit.ilog10() as usize);
    let fraction = fraction.trim_end_matches('0');
    let point = if fraction.is_empty() { "" } else { "." };
    format!("{sign}\u{a3}{}{point}{fraction}{suffix}", n / unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_three_digits_get_a_comma() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1000), "1,000");
        assert_eq!(grouped(1_250_000), "1,250,000");
        assert_eq!(grouped(-3400), "-3,400");
        assert_eq!(grouped(i64::MIN), "-9,223,372,036,854,775,808");
        assert_eq!(signed(1200), "+1,200");
        assert_eq!(signed(-50), "-50");
    }

    #[test]
    fn money_shows_at_most_three_digits_and_never_more_than_there_is() {
        for (n, shown) in [
            (0, "0"),
            (950, "950"),
            (999, "999"),
            (1_000, "1K"),
            (1_009, "1K"),
            (1_010, "1.01K"),
            (1_100, "1.1K"),
            (1_129, "1.12K"),
            (9_999, "9.99K"),
            (10_500, "10.5K"),
            (99_999, "99.9K"),
            (100_000, "100K"),
            (240_000, "240K"),
            (999_999, "999K"),
            (1_000_000, "1M"),
            (3_200_000, "3.2M"),
            (999_999_999, "999M"),
            (1_000_000_000, "1B"),
            (2_500_000_000_000, "2.5T"),
            (1_234_000_000_000_000, "1230T"),
        ] {
            assert_eq!(money(n), format!("\u{a3}{shown}"), "{n}");
        }
        assert_eq!(money(-300), "-\u{a3}300");
        assert_eq!(money(-1_199_999), "-\u{a3}1.19M");
        assert_eq!(money(i64::MIN), "-\u{a3}9220000T");
    }
}
