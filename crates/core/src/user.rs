//! 用户与角色规则。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Admin,
    Member,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Admin => "admin",
            Role::Member => "member",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "admin" => Some(Role::Admin),
            "member" => Some(Role::Member),
            _ => None,
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum UserRuleError {
    #[error("用户名需为 3–32 位小写字母、数字、下划线或连字符，且以字母开头")]
    InvalidUsername,
    #[error("密码至少 {0} 位")]
    PasswordTooShort(usize),
    #[error("密码不能超过 256 位")]
    PasswordTooLong,
}

/// 用户名：3–32 位，小写字母开头，只含小写字母、数字、`_`、`-`。
pub fn validate_username(name: &str) -> Result<(), UserRuleError> {
    let ok_len = (3..=32).contains(&name.len());
    let mut chars = name.chars();
    let first_ok = chars.next().is_some_and(|c| c.is_ascii_lowercase());
    let rest_ok =
        chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    if ok_len && first_ok && rest_ok {
        Ok(())
    } else {
        Err(UserRuleError::InvalidUsername)
    }
}

pub fn validate_password(pw: &str, min_len: usize) -> Result<(), UserRuleError> {
    let n = pw.chars().count();
    if n < min_len {
        return Err(UserRuleError::PasswordTooShort(min_len));
    }
    if n > 256 {
        return Err(UserRuleError::PasswordTooLong);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames() {
        assert!(validate_username("dicky").is_ok());
        assert!(validate_username("a_b-9").is_ok());
        assert!(validate_username("ab").is_err());
        assert!(validate_username("9abc").is_err());
        assert!(validate_username("Dicky").is_err());
        assert!(validate_username("di cky").is_err());
    }

    #[test]
    fn passwords() {
        assert!(validate_password("12345678", 8).is_ok());
        assert_eq!(
            validate_password("1234567", 8),
            Err(UserRuleError::PasswordTooShort(8))
        );
        assert_eq!(validate_password("中文密码中文密码", 8), Ok(()));
    }

    #[test]
    fn roles_roundtrip() {
        for r in [Role::Admin, Role::Member] {
            assert_eq!(Role::parse(r.as_str()), Some(r));
        }
        assert_eq!(Role::parse("root"), None);
    }
}
