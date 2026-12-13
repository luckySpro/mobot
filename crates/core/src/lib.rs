//! mobot 领域核心：只放规则与数据定义，不做 IO。

pub mod quota;
pub mod schedule;
pub mod settings;
pub mod user;

/// 简繁英日四语文本。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct I18n {
    pub zh_hans: &'static str,
    pub zh_hant: &'static str,
    pub en: &'static str,
    pub ja: &'static str,
}

impl I18n {
    /// 按语言标签取文本，未知语言回落到简体中文。
    pub fn get(&self, lang: &str) -> &'static str {
        let lang = lang.to_ascii_lowercase();
        if lang.starts_with("zh-hant") || lang == "zh-tw" || lang == "zh-hk" {
            self.zh_hant
        } else if lang.starts_with("en") {
            self.en
        } else if lang.starts_with("ja") {
            self.ja
        } else {
            self.zh_hans
        }
    }
}
