//! 1.1 起的新表用手写 SQL：表结构简单，读写路径一眼可见。

use sea_orm::{ConnectionTrait, DbBackend, ExecResult, FromQueryResult, Statement, Value};

/// UTC 时间文本 `YYYY-MM-DDTHH:MM:SSZ`，可按字符串比较大小。
pub fn ts(t: time::OffsetDateTime) -> String {
    let t = t.to_offset(time::UtcOffset::UTC);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    )
}

pub fn now() -> String {
    ts(mobot_storage::now())
}

pub fn stmt(sql: &str, values: Vec<Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Sqlite, sql, values)
}

pub async fn exec<C: ConnectionTrait>(
    c: &C,
    sql: &str,
    values: Vec<Value>,
) -> Result<ExecResult, sea_orm::DbErr> {
    c.execute_raw(stmt(sql, values)).await
}

pub async fn all<T: FromQueryResult, C: ConnectionTrait>(
    c: &C,
    sql: &str,
    values: Vec<Value>,
) -> Result<Vec<T>, sea_orm::DbErr> {
    T::find_by_statement(stmt(sql, values)).all(c).await
}

pub async fn one<T: FromQueryResult, C: ConnectionTrait>(
    c: &C,
    sql: &str,
    values: Vec<Value>,
) -> Result<Option<T>, sea_orm::DbErr> {
    T::find_by_statement(stmt(sql, values)).one(c).await
}

/// 单个整数结果，如 `SELECT COALESCE(SUM(x), 0) AS v`。列名必须是 `v`。
pub async fn scalar<C: ConnectionTrait>(
    c: &C,
    sql: &str,
    values: Vec<Value>,
) -> Result<i64, sea_orm::DbErr> {
    #[derive(FromQueryResult)]
    struct V {
        v: i64,
    }
    Ok(one::<V, _>(c, sql, values).await?.map(|r| r.v).unwrap_or(0))
}

/// 包含匹配用的 LIKE 参数，配合 `ESCAPE '\\'`。
pub fn like(q: &str) -> String {
    let e = q
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{e}%")
}

#[cfg(test)]
mod tests {
    #[test]
    fn ts_is_fixed_width_utc() {
        let t = time::macros::datetime!(2026-12-13 20:05:09 +08:00);
        assert_eq!(super::ts(t), "2026-12-13T12:05:09Z");
    }
}
