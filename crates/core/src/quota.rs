//! 额度规则：额度以 token 计，扣减量 = 实际 token × 模型倍率（D15）。

/// 倍率以千分之一为单位存储：1000 表示 1 倍。
pub const MILLI: i64 = 1000;

/// 一次调用应扣的额度。向上取整，避免小额调用免费。
pub fn charge(input_tokens: i64, output_tokens: i64, multiplier_milli: i64) -> i64 {
    let tokens = input_tokens.max(0) + output_tokens.max(0);
    let m = multiplier_milli.max(0);
    (tokens * m + MILLI - 1) / MILLI
}

/// 厂商没有返回 usage 时的粗略估算：汉字按 1 token，其他按 4 字符 1 token。
pub fn estimate_tokens(text: &str) -> i64 {
    let mut cjk = 0i64;
    let mut other = 0i64;
    for c in text.chars() {
        if ('\u{2E80}'..='\u{9FFF}').contains(&c)
            || ('\u{F900}'..='\u{FAFF}').contains(&c)
            || ('\u{FF00}'..='\u{FFEF}').contains(&c)
        {
            cjk += 1;
        } else {
            other += 1;
        }
    }
    cjk + (other + 3) / 4
}

/// 平台额度能否发起新调用：余额必须大于负的透支额度。
pub fn can_spend(balance: i64, overdraft: i64) -> bool {
    balance > -overdraft.max(0)
}

/// 倍率的显示文本，如 1500 → "1.5"。
pub fn multiplier_text(milli: i64) -> String {
    let whole = milli / MILLI;
    let frac = milli % MILLI;
    if frac == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{}", format!("{frac:03}").trim_end_matches('0'))
    }
}

/// 解析 "1.5" 这类倍率文本，最多三位小数。
pub fn parse_multiplier(s: &str) -> Option<i64> {
    let s = s.trim();
    let (w, f) = s.split_once('.').unwrap_or((s, ""));
    if w.is_empty()
        || f.len() > 3
        || !w.bytes().all(|b| b.is_ascii_digit())
        || !f.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let whole: i64 = w.parse().ok()?;
    let frac: i64 = if f.is_empty() {
        0
    } else {
        format!("{f:0<3}").parse().ok()?
    };
    whole.checked_mul(MILLI)?.checked_add(frac)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charge_rounds_up_and_applies_multiplier() {
        assert_eq!(charge(100, 50, 1000), 150);
        assert_eq!(charge(100, 50, 1500), 225);
        assert_eq!(charge(1, 0, 500), 1);
        assert_eq!(charge(0, 0, 2000), 0);
        assert_eq!(charge(3, 0, 333), 1);
        assert_eq!(charge(-5, 10, 1000), 10);
        assert_eq!(charge(10, 10, 0), 0);
    }

    #[test]
    fn spend_check_respects_overdraft() {
        assert!(can_spend(1, 0));
        assert!(!can_spend(0, 0));
        assert!(can_spend(-10, 100));
        assert!(!can_spend(-100, 100));
        assert!(!can_spend(0, -5));
    }

    #[test]
    fn estimate_counts_cjk_and_ascii() {
        assert_eq!(estimate_tokens("你好"), 2);
        assert_eq!(estimate_tokens("hello world!"), 3);
        assert_eq!(estimate_tokens(""), 0);
    }

    #[test]
    fn multiplier_round_trip() {
        assert_eq!(parse_multiplier("1"), Some(1000));
        assert_eq!(parse_multiplier("1.5"), Some(1500));
        assert_eq!(parse_multiplier("0.125"), Some(125));
        assert_eq!(parse_multiplier("0.1234"), None);
        assert_eq!(parse_multiplier("-1"), None);
        assert_eq!(parse_multiplier("abc"), None);
        assert_eq!(multiplier_text(1500), "1.5");
        assert_eq!(multiplier_text(2000), "2");
        assert_eq!(multiplier_text(125), "0.125");
    }
}
