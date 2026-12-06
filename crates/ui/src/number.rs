//! How the game writes numbers for the player: whole numbers with thousands separators ("12,500"), money in pounds.

/// `n` with a comma every three digits: "1,250,000", "-3,400", "999".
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

/// `grouped` with a sign always shown: "+1,200", "-50", "+0".
pub fn signed(n: i64) -> String {
    if n < 0 { grouped(n) } else { format!("+{}", grouped(n)) }
}

/// Pounds: "£12,500", "-£300".
pub fn money(n: i64) -> String {
    if n < 0 { format!("-\u{a3}{}", grouped(-n)) } else { format!("\u{a3}{}", grouped(n)) }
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
        assert_eq!(money(12_500), "\u{a3}12,500");
        assert_eq!(money(-300), "-\u{a3}300");
    }
}
