//! 设置中心：所有可调业务值在这里声明一次（D20）。
//!
//! 界面根据声明自动生成表单；存储只保存与默认值不同的项；
//! 每次修改由服务层写变更日志，可回滚。

use crate::I18n;
use serde::Serialize;
use serde_json::{Value, json};

/// 设置分类，顺序即界面顺序。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Quota,
    Models,
    Users,
    Runtime,
    Notify,
    Egress,
    Client,
}

impl Category {
    pub const ALL: [Category; 7] = [
        Category::Quota,
        Category::Models,
        Category::Users,
        Category::Runtime,
        Category::Notify,
        Category::Egress,
        Category::Client,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Category::Quota => "quota",
            Category::Models => "models",
            Category::Users => "users",
            Category::Runtime => "runtime",
            Category::Notify => "notify",
            Category::Egress => "egress",
            Category::Client => "client",
        }
    }

    pub fn label(self) -> I18n {
        match self {
            Category::Quota => I18n {
                zh_hans: "额度与计费",
                zh_hant: "額度與計費",
                en: "Quota & billing",
                ja: "クォータと課金",
            },
            Category::Models => I18n {
                zh_hans: "模型与价格",
                zh_hant: "模型與價格",
                en: "Models & pricing",
                ja: "モデルと価格",
            },
            Category::Users => I18n {
                zh_hans: "用户与权限",
                zh_hant: "使用者與權限",
                en: "Users & access",
                ja: "ユーザーと権限",
            },
            Category::Runtime => I18n {
                zh_hans: "调度与运行",
                zh_hant: "排程與執行",
                en: "Scheduling & runs",
                ja: "スケジュールと実行",
            },
            Category::Notify => I18n {
                zh_hans: "通知",
                zh_hant: "通知",
                en: "Notifications",
                ja: "通知",
            },
            Category::Egress => I18n {
                zh_hans: "出口与安全",
                zh_hant: "出口與安全",
                en: "Egress & security",
                ja: "外部通信とセキュリティ",
            },
            Category::Client => I18n {
                zh_hans: "客户端与升级",
                zh_hant: "用戶端與升級",
                en: "Clients & updates",
                ja: "クライアントと更新",
            },
        }
    }
}

/// 配置项的值类型与取值范围。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Kind {
    Integer {
        min: i64,
        max: i64,
        unit: Option<&'static str>,
    },
    Percent,
    Bool,
    Text {
        max_len: usize,
        format: TextFormat,
    },
    Secret {
        max_len: usize,
    },
    /// 从固定选项里选一个。
    Choice {
        options: &'static [&'static str],
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TextFormat {
    Plain,
    /// IANA 时区名，如 `Asia/Taipei`、`UTC`。
    TimeZone,
    /// `主.次.修订`。
    Semver,
    /// 空字符串或 `https://` 开头的地址。
    HttpsUrlOrEmpty,
    /// 网页推送的联系方式：`mailto:` 邮箱或 `https://` 网址（VAPID 的 sub）。
    PushContact,
}

#[derive(Debug, Clone)]
pub struct SettingDef {
    pub key: &'static str,
    pub category: Category,
    pub kind: Kind,
    /// 默认值的 JSON 文本，`default_value()` 解析。
    pub default: &'static str,
    pub label: I18n,
    pub help: I18n,
}

impl SettingDef {
    pub fn default_value(&self) -> Value {
        serde_json::from_str(self.default).unwrap_or(Value::Null)
    }

    pub fn sensitive(&self) -> bool {
        matches!(self.kind, Kind::Secret { .. })
    }

    /// 校验并规范化输入值；返回可直接存储的值。
    pub fn validate(&self, v: &Value) -> Result<Value, SettingError> {
        match &self.kind {
            Kind::Integer { min, max, .. } => {
                let n = v.as_i64().ok_or(SettingError::WrongType("integer"))?;
                if n < *min || n > *max {
                    return Err(SettingError::OutOfRange {
                        min: *min,
                        max: *max,
                    });
                }
                Ok(json!(n))
            }
            Kind::Percent => {
                let n = v.as_i64().ok_or(SettingError::WrongType("integer"))?;
                if !(0..=100).contains(&n) {
                    return Err(SettingError::OutOfRange { min: 0, max: 100 });
                }
                Ok(json!(n))
            }
            Kind::Bool => v
                .as_bool()
                .map(|b| json!(b))
                .ok_or(SettingError::WrongType("bool")),
            Kind::Text { max_len, format } => {
                let s = v.as_str().ok_or(SettingError::WrongType("string"))?.trim();
                if s.chars().count() > *max_len {
                    return Err(SettingError::TooLong(*max_len));
                }
                if !format_ok(*format, s) {
                    return Err(SettingError::BadFormat(*format));
                }
                Ok(json!(s))
            }
            Kind::Secret { max_len } => {
                let s = v.as_str().ok_or(SettingError::WrongType("string"))?;
                if s.chars().count() > *max_len {
                    return Err(SettingError::TooLong(*max_len));
                }
                Ok(json!(s))
            }
            Kind::Choice { options } => {
                let s = v.as_str().ok_or(SettingError::WrongType("string"))?;
                if !options.contains(&s) {
                    return Err(SettingError::NotAnOption);
                }
                Ok(json!(s))
            }
        }
    }
}

fn format_ok(f: TextFormat, s: &str) -> bool {
    match f {
        TextFormat::Plain => true,
        TextFormat::TimeZone => {
            jiff::tz::TimeZone::get(s).is_ok() && (s == "UTC" || s.contains('/'))
        }
        TextFormat::Semver => parse_semver(s).is_some(),
        TextFormat::HttpsUrlOrEmpty => {
            s.is_empty()
                || (s.starts_with("https://") && s.len() > 8 && !s.contains(char::is_whitespace))
        }
        TextFormat::PushContact => push_contact_ok(s),
    }
}

/// VAPID 联系方式：推送服务会拒绝其他格式。
pub fn push_contact_ok(s: &str) -> bool {
    if s.contains(char::is_whitespace) {
        return false;
    }
    if let Some(m) = s.strip_prefix("mailto:") {
        return matches!(m.split_once('@'), Some((a, b)) if !a.is_empty() && b.contains('.'));
    }
    s.starts_with("https://") && s.len() > 8
}

/// 解析 `主.次.修订`，用于版本比较（0.10.0 > 0.9.0）。
pub fn parse_semver(s: &str) -> Option<(u64, u64, u64)> {
    let mut it = s.split('.');
    let p = |x: Option<&str>| {
        x.filter(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit()))
            .and_then(|x| x.parse().ok())
    };
    let v = (p(it.next())?, p(it.next())?, p(it.next())?);
    if it.next().is_some() { None } else { Some(v) }
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum SettingError {
    #[error("未知配置项")]
    UnknownKey,
    #[error("类型错误，应为 {0}")]
    WrongType(&'static str),
    #[error("超出范围 {min}–{max}")]
    OutOfRange { min: i64, max: i64 },
    #[error("长度不能超过 {0}")]
    TooLong(usize),
    #[error("格式不正确")]
    BadFormat(TextFormat),
    #[error("不是可选的值")]
    NotAnOption,
}

macro_rules! t {
    ($a:expr, $b:expr, $c:expr, $d:expr) => {
        I18n {
            zh_hans: $a,
            zh_hant: $b,
            en: $c,
            ja: $d,
        }
    };
}

/// 全部配置项。新切片在这里追加自己的项。
pub static REGISTRY: &[SettingDef] = &[
    // 额度与计费（D15）
    SettingDef {
        key: "quota.signup_grant",
        category: Category::Quota,
        kind: Kind::Integer {
            min: 0,
            max: 1_000_000_000_000,
            unit: Some("token"),
        },
        default: "1000000",
        label: t!(
            "新用户赠送额度",
            "新使用者贈送額度",
            "Sign-up grant",
            "新規ユーザー付与量"
        ),
        help: t!(
            "管理员创建账号时自动发放，只影响之后创建的账号。",
            "管理員建立帳號時自動發放，只影響之後建立的帳號。",
            "Granted when an admin creates an account; affects new accounts only.",
            "管理者がアカウントを作成した時に付与されます。新規アカウントのみ対象です。"
        ),
    },
    SettingDef {
        key: "quota.warn_ratio",
        category: Category::Quota,
        kind: Kind::Percent,
        default: "20",
        label: t!(
            "余额预警比例",
            "餘額預警比例",
            "Low-balance warning",
            "残高警告の割合"
        ),
        help: t!(
            "余额低于该比例时推送提醒。",
            "餘額低於該比例時推送提醒。",
            "Notify when the balance falls below this share.",
            "残高がこの割合を下回ると通知します。"
        ),
    },
    SettingDef {
        key: "quota.overdraft_tokens",
        category: Category::Quota,
        kind: Kind::Integer {
            min: 0,
            max: 1_000_000_000,
            unit: Some("token"),
        },
        default: "0",
        label: t!("允许透支", "允許透支", "Overdraft allowance", "超過許容量"),
        help: t!(
            "余额为 0 后最多还能用多少 token 结束当前一轮，0 表示立即熔断。",
            "餘額為 0 後最多還能用多少 token 結束目前一輪，0 表示立即熔斷。",
            "Tokens allowed past zero to finish the current turn; 0 stops at once.",
            "残高 0 の後、現在のターンを終えるために使える量。0 は即停止。"
        ),
    },
    SettingDef {
        key: "quota.byok_deduct",
        category: Category::Quota,
        kind: Kind::Bool,
        default: "false",
        label: t!(
            "自有 Key 扣减额度",
            "自有 Key 扣減額度",
            "Charge own-key usage",
            "自分のキーも消費"
        ),
        help: t!(
            "用户使用自己的模型 Key 时是否扣平台额度，关闭时只记账。",
            "使用者使用自己的模型 Key 時是否扣平台額度，關閉時只記帳。",
            "Whether runs on a user's own key consume platform quota; off records usage only.",
            "ユーザー自身のキー利用時にクォータを消費するか。オフは記録のみ。"
        ),
    },
    SettingDef {
        key: "quota.redeem_default",
        category: Category::Quota,
        kind: Kind::Integer {
            min: 1,
            max: 1_000_000_000_000,
            unit: Some("token"),
        },
        default: "200000",
        label: t!(
            "兑换码默认面值",
            "兌換碼預設面值",
            "Default code value",
            "引換コードの既定額"
        ),
        help: t!(
            "生成兑换码时预填的面值。",
            "產生兌換碼時預填的面值。",
            "Prefilled value for new redeem codes.",
            "引換コード作成時の初期値。"
        ),
    },
    // 模型与调用（1.1）
    SettingDef {
        key: "models.request_timeout_secs",
        category: Category::Models,
        kind: Kind::Integer {
            min: 10,
            max: 900,
            unit: Some("秒"),
        },
        default: "120",
        label: t!(
            "单次调用超时",
            "單次呼叫逾時",
            "Request timeout",
            "1 回の呼び出しタイムアウト"
        ),
        help: t!(
            "一次模型调用最长等待时间，超时按失败处理，不扣额度。",
            "一次模型呼叫最長等待時間，逾時視為失敗，不扣額度。",
            "Longest wait for one model call; timeouts fail without charging.",
            "1 回のモデル呼び出しの最大待ち時間。タイムアウトは失敗扱いで課金しません。"
        ),
    },
    SettingDef {
        key: "models.max_output_tokens",
        category: Category::Models,
        kind: Kind::Integer {
            min: 256,
            max: 200_000,
            unit: Some("token"),
        },
        default: "4096",
        label: t!(
            "单次最大输出",
            "單次最大輸出",
            "Max output per reply",
            "1 回の最大出力"
        ),
        help: t!(
            "每次回复最多生成多少 token，用来控制单次花费。",
            "每次回覆最多產生多少 token，用來控制單次花費。",
            "Upper bound of tokens generated per reply, to cap the cost of one call.",
            "1 回の返信で生成する最大トークン数。1 回あたりの費用を抑えます。"
        ),
    },
    SettingDef {
        key: "models.history_messages",
        category: Category::Models,
        kind: Kind::Integer {
            min: 2,
            max: 200,
            unit: Some("条"),
        },
        default: "30",
        label: t!(
            "带入的历史消息",
            "帶入的歷史訊息",
            "History messages sent",
            "送信する履歴メッセージ"
        ),
        help: t!(
            "每次提问带上最近多少条消息作为上下文，越多越贵。",
            "每次提問帶上最近多少則訊息作為上下文，越多越貴。",
            "How many recent messages go with each question; more costs more.",
            "質問ごとに文脈として送る直近メッセージ数。多いほど費用が増えます。"
        ),
    },
    SettingDef {
        key: "runtime.catchup_hours",
        category: Category::Runtime,
        kind: Kind::Integer {
            min: 0,
            max: 72,
            unit: Some("小时"),
        },
        default: "6",
        label: t!(
            "错过补跑时限",
            "錯過補跑時限",
            "Catch-up window",
            "取りこぼし補完の期限"
        ),
        help: t!(
            "服务停机后，错过的定时任务在多少小时内会补跑一次；超过就跳过，等下一次。",
            "服務停機後，錯過的定時任務在多少小時內會補跑一次；超過就略過。",
            "Missed runs within this many hours are run once after restart; older ones are skipped.",
            "停止中に取りこぼした実行を、この時間以内なら再開後に 1 回実行します。"
        ),
    },
    SettingDef {
        key: "runtime.max_retries",
        category: Category::Runtime,
        kind: Kind::Integer {
            min: 0,
            max: 5,
            unit: Some("次"),
        },
        default: "2",
        label: t!(
            "失败重试次数",
            "失敗重試次數",
            "Retries on failure",
            "失敗時の再試行回数"
        ),
        help: t!(
            "定时任务失败后自动重试几次，间隔依次为 1、5、15 分钟。",
            "定時任務失敗後自動重試幾次，間隔依序為 1、5、15 分鐘。",
            "Automatic retries after a failed run, waiting 1, 5, then 15 minutes.",
            "失敗後に自動で再試行する回数。間隔は 1・5・15 分です。"
        ),
    },
    SettingDef {
        key: "runtime.min_interval_minutes",
        category: Category::Runtime,
        kind: Kind::Integer {
            min: 1,
            max: 1440,
            unit: Some("分钟"),
        },
        default: "15",
        label: t!(
            "最短运行间隔",
            "最短執行間隔",
            "Minimum interval",
            "最短実行間隔"
        ),
        help: t!(
            "按间隔运行的任务，最短多久跑一次，防止误设太频繁。",
            "按間隔執行的任務，最短多久跑一次。",
            "Shortest allowed interval for repeating tasks.",
            "間隔実行タスクの最短間隔。"
        ),
    },
    SettingDef {
        key: "runtime.share_pay_mode",
        category: Category::Runtime,
        kind: Kind::Choice {
            options: &["split", "owner", "platform"],
        },
        default: "\"split\"",
        label: t!(
            "共享能力默认出钱方式",
            "共享能力預設出錢方式",
            "Default payer for shared runs",
            "共有実行の既定の負担方式"
        ),
        help: t!(
            "新分享的能力按哪种方式扣额度：订阅者平摊、分享者承担或平台承担。管理员可以在单个能力上修改。",
            "新分享的能力按哪種方式扣額度。",
            "Who pays for a shared run by default: split among subscribers, the sharer, or the platform.",
            "共有実行の費用を誰が負担するかの既定値。"
        ),
    },
    SettingDef {
        key: "runtime.share_platform_cap",
        category: Category::Runtime,
        kind: Kind::Integer {
            min: 0,
            max: 1_000_000_000_000,
            unit: Some("token"),
        },
        default: "5000000",
        label: t!(
            "平台承担每月上限",
            "平台承擔每月上限",
            "Platform-paid monthly cap",
            "プラットフォーム負担の月間上限"
        ),
        help: t!(
            "平台承担的共享运行每月最多花多少 token；超过后改为订阅者平摊。0 表示不限。",
            "平台承擔的共享執行每月最多花多少 token；超過後改為訂閱者平攤。0 表示不限。",
            "Monthly token budget for platform-paid shared runs; beyond it runs are split. 0 means unlimited.",
            "プラットフォーム負担の月間予算。超えると購読者で分担します。0 は無制限。"
        ),
    },
    SettingDef {
        key: "runtime.share_paid_enabled",
        category: Category::Runtime,
        kind: Kind::Bool,
        default: "false",
        label: t!(
            "token 付费订阅",
            "token 付費訂閱",
            "Token-priced subscriptions",
            "token での有料購読"
        ),
        help: t!(
            "打开后，分享者可以给订阅定价，订阅者每次更新付 token，收入归分享者。关闭时已定的价格保留但不收费，按默认出钱方式处理。",
            "開啟後，分享者可以替訂閱定價，訂閱者每次更新付 token，收入歸分享者。關閉時已定的價格保留但不收費，按預設出錢方式處理。",
            "Lets sharers price a subscription in tokens per update; the income goes to the sharer. When off, prices are kept but not charged and the default payer applies.",
            "共有者が更新ごとの token 価格を設定でき、収入は共有者に入ります。オフの間は価格を保持したまま課金せず、既定の負担方式で処理します。"
        ),
    },
    SettingDef {
        key: "runtime.share_price_max",
        category: Category::Runtime,
        kind: Kind::Integer {
            min: 1,
            max: 1_000_000_000,
            unit: Some("token"),
        },
        default: "100000",
        label: t!(
            "付费订阅单次最高价",
            "付費訂閱單次最高價",
            "Highest price per update",
            "1 回あたりの上限価格"
        ),
        help: t!(
            "分享者给每次更新定价的上限。",
            "分享者替每次更新定價的上限。",
            "The most a sharer can charge per update.",
            "共有者が更新 1 回に設定できる上限です。"
        ),
    },
    SettingDef {
        key: "runtime.share_fee_percent",
        category: Category::Runtime,
        kind: Kind::Integer {
            min: 0,
            max: 100,
            unit: Some("%"),
        },
        default: "0",
        label: t!(
            "付费订阅平台抽成",
            "付費訂閱平台抽成",
            "Platform fee on paid subscriptions",
            "有料購読の手数料"
        ),
        help: t!(
            "从分享者的订阅收入里扣掉的比例，0 表示全部归分享者。",
            "從分享者的訂閱收入裡扣掉的比例，0 表示全部歸分享者。",
            "Share of subscription income kept by the platform. 0 gives everything to the sharer.",
            "購読収入から差し引く割合。0 なら全額が共有者に入ります。"
        ),
    },
    SettingDef {
        key: "runtime.share_categories",
        category: Category::Runtime,
        kind: Kind::Text {
            max_len: 300,
            format: TextFormat::Plain,
        },
        default: "\"资讯,金融,学习,开发,工作,生活\"",
        label: t!(
            "发现页分类",
            "發現頁分類",
            "Discover categories",
            "発見ページの分類"
        ),
        help: t!(
            "用逗号分隔，按顺序显示在发现页顶部。",
            "用逗號分隔，依序顯示在發現頁頂部。",
            "Comma separated, shown in order on the Discover page.",
            "カンマ区切りで、発見ページ上部に順に表示します。"
        ),
    },
    SettingDef {
        key: "egress.allowed_domains",
        category: Category::Egress,
        kind: Kind::Text {
            max_len: 2000,
            format: TextFormat::Plain,
        },
        default: "\"\"",
        label: t!(
            "联网白名单",
            "連網白名單",
            "Allowed domains",
            "許可ドメイン"
        ),
        help: t!(
            "任务联网时只能访问这些域名（逗号分隔，含子域名）。留空表示允许所有公网地址；内网地址始终禁止。",
            "任務連網時只能存取這些網域。留空表示允許所有公網位址；內網位址一律禁止。",
            "Domains tasks may fetch (comma separated, subdomains included). Empty allows any public host; private addresses are always blocked.",
            "タスクがアクセスできるドメイン（カンマ区切り）。空なら公開アドレスすべて可。内部アドレスは常に禁止。"
        ),
    },
    SettingDef {
        key: "runtime.approval_timeout_hours",
        category: Category::Runtime,
        kind: Kind::Integer {
            min: 1,
            max: 720,
            unit: Some("小时"),
        },
        default: "24",
        label: t!(
            "审批等待时长",
            "審批等待時長",
            "Approval timeout",
            "承認の待ち時間"
        ),
        help: t!(
            "任务停下来等你确认（联网、用凭证、审核结果）最多等多久；超时后这次运行作废，不会送达。",
            "任務停下來等你確認（連網、用憑證、審核結果）最多等多久；逾時後這次執行作廢，不會送達。",
            "How long a paused task waits for your decision (web access, credentials, result review). After that the run is dropped and nothing is delivered.",
            "タスクが確認待ち（ネット接続・認証情報・結果確認）で待つ最大時間。過ぎると今回の実行は破棄され、配信されません。"
        ),
    },
    SettingDef {
        key: "runtime.first_reviews",
        category: Category::Runtime,
        kind: Kind::Integer {
            min: 1,
            max: 20,
            unit: Some("次"),
        },
        default: "3",
        label: t!(
            "新任务先审核几次",
            "新任務先審核幾次",
            "Reviews for new tasks",
            "新しいタスクの確認回数"
        ),
        help: t!(
            "结果审核选“前几次”时，前这么多次结果要你看过才送达。",
            "結果審核選「前幾次」時，前這麼多次結果要你看過才送達。",
            "With review set to “first runs”, this many results wait for your OK before delivery.",
            "結果確認を「最初の数回」にしたとき、この回数までは確認後に配信します。"
        ),
    },
    SettingDef {
        key: "runtime.run_timeout_secs",
        category: Category::Runtime,
        kind: Kind::Integer {
            min: 30,
            max: 3600,
            unit: Some("秒"),
        },
        default: "300",
        label: t!(
            "单次运行时长上限",
            "單次執行時長上限",
            "Run time limit",
            "1 回の実行時間の上限"
        ),
        help: t!(
            "一次定时运行（含联网和脚本）最多跑多久，超时记为失败并按重试规则处理。",
            "一次定時執行最多跑多久，逾時記為失敗。",
            "Longest a single run may take, including fetches and scripts; overruns fail and retry.",
            "1 回の実行の最長時間。超えると失敗として再試行します。"
        ),
    },
    SettingDef {
        key: "notify.overdue_minutes",
        category: Category::Notify,
        kind: Kind::Integer {
            min: 1,
            max: 1440,
            unit: Some("分钟"),
        },
        default: "5",
        label: t!(
            "调度停滞告警",
            "排程停滯告警",
            "Scheduler stall alert",
            "スケジューラ停止の警告"
        ),
        help: t!(
            "有任务过了运行时间这么久还没开始，或调度器超过 2 分钟没有心跳，就推送给管理员 IM 机器人（30 分钟内不重复）。",
            "有任務超過執行時間這麼久還沒開始，或排程器沒有心跳，就推送給管理員。",
            "Alert the admin bot when a task is this late or the scheduler heartbeat stops (at most every 30 minutes).",
            "タスクがこの時間遅れた場合やハートビートが止まった場合に管理者へ通知します。"
        ),
    },
    SettingDef {
        key: "egress.default_level",
        category: Category::Egress,
        kind: Kind::Choice {
            options: &["public", "auth"],
        },
        default: "\"auth\"",
        label: t!(
            "站点默认级别",
            "站點預設級別",
            "Default site level",
            "サイトの既定レベル"
        ),
        help: t!(
            "站点策略表里没有列出的网站按哪一级处理：public 只读公开内容、不带凭证；auth 允许带用户凭证。",
            "未列出的網站按哪一級處理：public 只讀公開內容；auth 允許帶憑證。",
            "Level for sites not in the policy table: public = no credentials; auth = credentials allowed.",
            "ポリシー表にないサイトの扱い：public は認証情報なし、auth は認証情報可。"
        ),
    },
    SettingDef {
        key: "egress.sandbox_enabled",
        category: Category::Egress,
        kind: Kind::Bool,
        default: "false",
        label: t!(
            "启用脚本沙箱",
            "啟用腳本沙箱",
            "Enable script sandbox",
            "スクリプトサンドボックスを有効化"
        ),
        help: t!(
            "开启后，B 类技能里的脚本可以在 Docker + gVisor 沙箱里运行（断网、只读、限资源）。服务器需要先装好 Docker 和 runsc。",
            "開啟後，B 類技能的腳本在 Docker + gVisor 沙箱裡執行。需要先安裝 Docker 與 runsc。",
            "Lets B-class skill scripts run in a Docker + gVisor sandbox (no network, read-only, limited). Requires Docker and runsc.",
            "B 類スキルのスクリプトを Docker + gVisor で実行します。Docker と runsc が必要です。"
        ),
    },
    SettingDef {
        key: "egress.sandbox_runtime",
        category: Category::Egress,
        kind: Kind::Text {
            max_len: 32,
            format: TextFormat::Plain,
        },
        default: "\"runsc\"",
        label: t!(
            "沙箱运行时",
            "沙箱執行環境",
            "Sandbox runtime",
            "サンドボックスのランタイム"
        ),
        help: t!(
            "Docker 的 --runtime 参数，gVisor 为 runsc；留空用 Docker 默认（隔离较弱）。",
            "Docker 的 --runtime 參數，gVisor 為 runsc。",
            "Docker --runtime value; runsc for gVisor, empty for Docker default (weaker).",
            "Docker の --runtime。gVisor は runsc。"
        ),
    },
    SettingDef {
        key: "egress.sandbox_image",
        category: Category::Egress,
        kind: Kind::Text {
            max_len: 200,
            format: TextFormat::Plain,
        },
        default: "\"python:3.12-slim\"",
        label: t!(
            "沙箱镜像",
            "沙箱映像",
            "Sandbox image",
            "サンドボックスのイメージ"
        ),
        help: t!(
            "运行脚本用的镜像，需要包含 python3 和 sh。",
            "執行腳本用的映像，需要包含 python3 與 sh。",
            "Image used to run scripts; must provide python3 and sh.",
            "スクリプト実行用イメージ。python3 と sh が必要です。"
        ),
    },
    SettingDef {
        key: "egress.sandbox_memory_mb",
        category: Category::Egress,
        kind: Kind::Integer {
            min: 64,
            max: 4096,
            unit: Some("MB"),
        },
        default: "256",
        label: t!(
            "沙箱内存上限",
            "沙箱記憶體上限",
            "Sandbox memory",
            "サンドボックスのメモリ"
        ),
        help: t!(
            "单个脚本最多可用的内存。",
            "單個腳本最多可用的記憶體。",
            "Memory limit per script.",
            "スクリプトごとのメモリ上限。"
        ),
    },
    SettingDef {
        key: "egress.sandbox_cpus",
        category: Category::Egress,
        kind: Kind::Integer {
            min: 1,
            max: 8,
            unit: Some("核"),
        },
        default: "1",
        label: t!(
            "沙箱 CPU 上限",
            "沙箱 CPU 上限",
            "Sandbox CPUs",
            "サンドボックスの CPU"
        ),
        help: t!(
            "单个脚本最多可用的 CPU 核数。",
            "單個腳本最多可用的 CPU 核數。",
            "CPU cores per script.",
            "スクリプトごとの CPU コア数。"
        ),
    },
    SettingDef {
        key: "egress.sandbox_timeout_secs",
        category: Category::Egress,
        kind: Kind::Integer {
            min: 5,
            max: 600,
            unit: Some("秒"),
        },
        default: "60",
        label: t!(
            "脚本时长上限",
            "腳本時長上限",
            "Script time limit",
            "スクリプトの時間上限"
        ),
        help: t!(
            "单个脚本最多跑多久，超时强制结束。",
            "單個腳本最多跑多久，逾時強制結束。",
            "Longest a script may run before it is killed.",
            "スクリプトの最長実行時間。"
        ),
    },
    SettingDef {
        key: "egress.max_fetches",
        category: Category::Egress,
        kind: Kind::Integer {
            min: 0,
            max: 50,
            unit: Some("次"),
        },
        default: "8",
        label: t!(
            "单次运行最多联网次数",
            "單次執行最多連網次數",
            "Max fetches per run",
            "1 回の実行での最大取得回数"
        ),
        help: t!(
            "一次任务或对话里模型最多能抓取几个网页。0 表示关闭联网。",
            "一次任務或對話裡模型最多能抓取幾個網頁。0 表示關閉連網。",
            "How many pages the model may fetch in one run. 0 disables web access.",
            "1 回の実行でモデルが取得できるページ数。0 で無効。"
        ),
    },
    // 用户与权限（D14）
    SettingDef {
        key: "users.device_token_days",
        category: Category::Users,
        kind: Kind::Integer {
            min: 1,
            max: 365,
            unit: Some("天"),
        },
        default: "30",
        label: t!(
            "设备登录有效期",
            "裝置登入有效期",
            "Device sign-in lifetime",
            "端末ログイン有効期間"
        ),
        help: t!(
            "勾选“保持登录”后设备令牌的有效天数；不勾选时为 1 天。",
            "勾選「保持登入」後裝置權杖的有效天數；不勾選時為 1 天。",
            "Days a device token lasts with “stay signed in”; otherwise 1 day.",
            "「ログイン維持」時の端末トークン有効日数。未選択時は 1 日。"
        ),
    },
    SettingDef {
        key: "users.min_password_len",
        category: Category::Users,
        kind: Kind::Integer {
            min: 8,
            max: 64,
            unit: None,
        },
        default: "8",
        label: t!(
            "密码最短长度",
            "密碼最短長度",
            "Minimum password length",
            "パスワード最小文字数"
        ),
        help: t!(
            "创建账号和修改密码时校验。",
            "建立帳號和修改密碼時校驗。",
            "Checked on account creation and password change.",
            "作成時と変更時に確認します。"
        ),
    },
    // 调度与运行
    SettingDef {
        key: "runtime.default_timezone",
        category: Category::Runtime,
        kind: Kind::Text {
            max_len: 64,
            format: TextFormat::TimeZone,
        },
        default: "\"Asia/Taipei\"",
        label: t!(
            "默认时区",
            "預設時區",
            "Default time zone",
            "既定のタイムゾーン"
        ),
        help: t!(
            "新建定时任务时预填的时区，使用 IANA 名称。",
            "新建排程任務時預填的時區，使用 IANA 名稱。",
            "Prefilled for new schedules; IANA name.",
            "新しいスケジュールの初期値。IANA 名。"
        ),
    },
    // 通知
    SettingDef {
        key: "notify.web_push",
        category: Category::Notify,
        kind: Kind::Bool,
        default: "true",
        label: t!("网页推送", "網頁推播", "Web push", "Web プッシュ"),
        help: t!(
            "开启后，用户可以在浏览器或桌面端接收审批和结果通知（手机上需把网页添加到主屏幕）。不需要任何开发者账号。",
            "開啟後，使用者可以在瀏覽器或桌面端接收審批和結果通知（手機上需把網頁加到主畫面）。不需要任何開發者帳號。",
            "Lets users get approval and result notifications in the browser or desktop app (on phones, add the site to the home screen first). No developer accounts needed.",
            "ブラウザやデスクトップで承認・結果の通知を受け取れます（スマホではホーム画面に追加が必要）。開発者アカウントは不要です。"
        ),
    },
    SettingDef {
        key: "notify.push_subject",
        category: Category::Notify,
        kind: Kind::Text {
            max_len: 200,
            format: TextFormat::PushContact,
        },
        default: "\"mailto:473276@qq.com\"",
        label: t!(
            "推送联系方式",
            "推播聯絡方式",
            "Push contact",
            "プッシュ連絡先"
        ),
        help: t!(
            "推送服务出问题时联系谁，写 mailto: 邮箱或 https: 网址。",
            "推播服務出問題時聯絡誰，寫 mailto: 信箱或 https: 網址。",
            "Who push services contact about problems: a mailto: address or https: URL.",
            "プッシュサービスからの連絡先。mailto: か https: で指定します。"
        ),
    },
    SettingDef {
        key: "notify.im_webhook_url",
        category: Category::Notify,
        kind: Kind::Text {
            max_len: 512,
            format: TextFormat::HttpsUrlOrEmpty,
        },
        default: "\"\"",
        label: t!(
            "IM 机器人地址",
            "IM 機器人位址",
            "IM bot webhook",
            "IM ボットの URL"
        ),
        help: t!(
            "留空表示不推送到 IM。",
            "留空表示不推送到 IM。",
            "Leave empty to disable.",
            "空欄で無効。"
        ),
    },
    SettingDef {
        key: "notify.im_secret",
        category: Category::Notify,
        kind: Kind::Secret { max_len: 256 },
        default: "\"\"",
        label: t!(
            "IM 机器人签名密钥",
            "IM 機器人簽章金鑰",
            "IM bot signing secret",
            "IM ボット署名キー"
        ),
        help: t!(
            "加密存储，界面只显示掩码。",
            "加密儲存，介面只顯示遮罩。",
            "Stored encrypted; shown masked.",
            "暗号化して保存し、マスク表示します。"
        ),
    },
    // 客户端与升级（D12）
    SettingDef {
        key: "client.min_version",
        category: Category::Client,
        kind: Kind::Text {
            max_len: 32,
            format: TextFormat::Semver,
        },
        default: "\"0.1.0\"",
        label: t!(
            "最低客户端版本",
            "最低用戶端版本",
            "Minimum client version",
            "最小クライアントバージョン"
        ),
        help: t!(
            "低于此版本的客户端进入强制升级。",
            "低於此版本的用戶端進入強制升級。",
            "Clients below this version must update.",
            "これ未満のクライアントは強制更新になります。"
        ),
    },
];

pub fn find(key: &str) -> Option<&'static SettingDef> {
    REGISTRY.iter().find(|d| d.key == key)
}

/// 校验 `key` 是否存在并规范化值。
pub fn validate(key: &str, v: &Value) -> Result<Value, SettingError> {
    find(key).ok_or(SettingError::UnknownKey)?.validate(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn registry_is_consistent() {
        let mut keys = HashSet::new();
        for d in REGISTRY {
            assert!(keys.insert(d.key), "重复的键 {}", d.key);
            assert!(
                d.key.starts_with(d.category.key()),
                "{} 的前缀应与分类一致",
                d.key
            );
            let dv = d.default_value();
            assert_eq!(
                d.validate(&dv).as_ref(),
                Ok(&dv),
                "{} 的默认值必须能通过校验",
                d.key
            );
        }
    }

    #[test]
    fn integer_and_percent() {
        assert_eq!(validate("quota.warn_ratio", &json!(10)), Ok(json!(10)));
        assert_eq!(
            validate("quota.warn_ratio", &json!(150)),
            Err(SettingError::OutOfRange { min: 0, max: 100 })
        );
        assert_eq!(
            validate("quota.signup_grant", &json!("100")),
            Err(SettingError::WrongType("integer"))
        );
        assert_eq!(
            validate("quota.signup_grant", &json!(-1)),
            Err(SettingError::OutOfRange {
                min: 0,
                max: 1_000_000_000_000
            })
        );
        assert_eq!(validate("nope", &json!(1)), Err(SettingError::UnknownKey));
    }

    #[test]
    fn text_formats() {
        assert!(validate("runtime.default_timezone", &json!("America/New_York")).is_ok());
        assert!(validate("runtime.default_timezone", &json!("UTC")).is_ok());
        assert!(validate("runtime.default_timezone", &json!("Taipei")).is_err());
        assert!(validate("client.min_version", &json!("0.10.0")).is_ok());
        assert!(validate("client.min_version", &json!("1.0")).is_err());
        assert!(validate("notify.im_webhook_url", &json!("")).is_ok());
        assert!(validate("notify.im_webhook_url", &json!("http://x")).is_err());
        assert!(validate("notify.push_subject", &json!("mailto:ops@example.com")).is_ok());
        assert!(validate("notify.push_subject", &json!("https://example.com")).is_ok());
        assert!(validate("notify.push_subject", &json!("ops@example.com")).is_err());
        assert!(validate("notify.push_subject", &json!("mailto:nobody")).is_err());
        assert_eq!(
            validate("runtime.default_timezone", &json!("  UTC ")),
            Ok(json!("UTC"))
        );
    }

    #[test]
    fn semver_order() {
        assert!(parse_semver("0.10.0") > parse_semver("0.9.0"));
        assert_eq!(parse_semver("1.2.3.4"), None);
        assert_eq!(parse_semver("1.x.3"), None);
    }
}
