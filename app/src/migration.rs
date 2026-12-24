//! 版本化数据库迁移：启动时按版本号依次执行未执行过的迁移，每个迁移在独立事务中完成。
//! 首次执行任何迁移前会用 `VACUUM INTO` 备份整个数据库。

use lib_date::Calendar;
use lib_log::log;
use lib_sql::{
    SqliteConnection,
    sources::Dao,
    traits::{CommInterface, Error, Table},
    utils::Search,
};

use crate::{
    model::{Account, Bill, SchemaVersion},
    utils::{
        ledger::{FlowType, SOURCE_MIGRATION, reconcile_all},
        money::yuan_to_cents,
    },
};

struct Migration {
    version: i32,
    name: &'static str,
    up: fn(&Dao<SqliteConnection>) -> Result<(), Error>,
}

const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "account ledger, soft delete, amounts in cents",
    up: v1_ledger,
}];

const SCHEMA_VERSION_DDL: &str = r#"CREATE TABLE IF NOT EXISTS schema_version (
        version    INTEGER PRIMARY KEY,   -- 迁移版本号
        applied_at INTEGER NOT NULL       -- 执行时间（秒级时间戳）
    )"#;

/// 执行所有未执行的迁移
pub fn run(dao: &Dao<SqliteConnection>) -> Result<(), Error> {
    dao.execute(SCHEMA_VERSION_DDL)?;
    let applied: Vec<i32> = dao
        .list_all::<SchemaVersion>()?
        .into_iter()
        .map(|v| v.version)
        .collect();
    let pending: Vec<&Migration> = MIGRATIONS
        .iter()
        .filter(|m| !applied.contains(&m.version))
        .collect();
    let Some(first) = pending.first() else {
        return Ok(());
    };
    backup(dao, first.version)?;

    for migration in pending {
        log::log_info(&format!(
            "migration v{} ({}) start",
            migration.version, migration.name
        ));
        dao.transaction(|| -> Result<(), Error> {
            (migration.up)(dao)?;
            dao.add(SchemaVersion {
                version: migration.version,
                applied_at: Calendar::now().timestamp(),
            })?;
            Ok(())
        })?;
        log::log_info(&format!("migration v{} done", migration.version));
    }
    Ok(())
}

/// 迁移前备份数据库文件（内存数据库跳过）
fn backup(dao: &Dao<SqliteConnection>, version: i32) -> Result<(), Error> {
    if dao.datasource == ":memory:" || dao.datasource.is_empty() {
        return Ok(());
    }
    let path = format!(
        "{}.before-v{}-{}.bak",
        dao.datasource,
        version,
        Calendar::now().timestamp()
    );
    dao.execute(&format!("VACUUM INTO '{}'", path.replace('\'', "''")))?;
    log::log_info(&format!("database backup written to {}", path));
    Ok(())
}

/// v1：账户流水、账单变更审计、软删除、金额改为分，并按「期初结转」为现有账户生成迁移流水
fn v1_ledger(dao: &Dao<SqliteConnection>) -> Result<(), Error> {
    for warning in v1_precheck(dao)? {
        log::log_warn(&format!("migration v1 precheck; {}", warning));
    }
    let ddl = [
        r#"CREATE TABLE IF NOT EXISTS account_flow (
            id                    INTEGER PRIMARY KEY AUTOINCREMENT, -- 流水 ID
            user_id               INTEGER NOT NULL,                  -- 所属用户
            account_id            INTEGER NOT NULL,                  -- 变动账户
            seq                   INTEGER NOT NULL,                  -- 账户内操作序号，从 1 递增，形成流水链
            flow_type             TEXT    NOT NULL,                  -- opening 期初 / bill 账单 / reversal 冲销 / adjust 余额调整 / migration 迁移结转
            amount_cents          INTEGER NOT NULL,                  -- 变动金额（分），带符号：正为增加，负为减少
            balance_before_cents  INTEGER NOT NULL,                  -- 变动前余额（分）
            balance_after_cents   INTEGER NOT NULL,                  -- 变动后余额（分），= before + amount
            bill_id               INTEGER,                           -- 关联账单（账单类流水）
            reversal_of           INTEGER,                           -- 冲销的原流水 ID（冲销类流水）
            biz_date              TEXT    NOT NULL,                  -- 业务日期，YYYY-MM-DD HH:MM:SS
            source                TEXT    NOT NULL DEFAULT 'normal', -- normal 正常 / migration 迁移
            remark                TEXT    NOT NULL DEFAULT '',       -- 备注（调整原因等）
            created_at            INTEGER NOT NULL,                  -- 记录时间（秒级时间戳）
            UNIQUE (account_id, seq)
        )"#,
        "CREATE INDEX IF NOT EXISTS idx_flow_user_account ON account_flow(user_id, account_id, seq)",
        "CREATE INDEX IF NOT EXISTS idx_flow_bill ON account_flow(bill_id)",
        r#"CREATE TABLE IF NOT EXISTS bill_revision (
            id         INTEGER PRIMARY KEY AUTOINCREMENT, -- 记录 ID
            user_id    INTEGER NOT NULL,                  -- 所属用户
            bill_id    INTEGER NOT NULL,                  -- 账单 ID
            action     TEXT    NOT NULL,                  -- create / update / void
            snapshot   TEXT    NOT NULL,                  -- 变更前的账单快照（JSON），create 时为创建后快照
            created_at INTEGER NOT NULL                   -- 操作时间
        )"#,
        "CREATE INDEX IF NOT EXISTS idx_bill_revision_bill ON bill_revision(bill_id)",
        // 金额（分），替代 REAL 类型的 amount
        "ALTER TABLE bills ADD COLUMN amount_cents INTEGER",
        // 0 正常，1 已作废
        "ALTER TABLE bills ADD COLUMN status INTEGER NOT NULL DEFAULT 0",
        // 余额（分），只能经由流水更新
        "ALTER TABLE accounts ADD COLUMN balance_cents INTEGER",
        // 0 正常，1 已归档
        "ALTER TABLE accounts ADD COLUMN archived INTEGER NOT NULL DEFAULT 0",
        "UPDATE bills SET amount_cents = CAST(ROUND(amount * 100) AS INTEGER) WHERE amount_cents IS NULL",
        "UPDATE accounts SET balance_cents = CAST(ROUND(balance * 100) AS INTEGER) WHERE balance_cents IS NULL",
    ];
    for sql in ddl {
        dao.execute(sql)?;
    }

    // 期初结转：每个账户一条迁移流水，变动前 0，变动后为迁移时的余额
    let now = Calendar::now();
    dao.execute(&format!(
        r#"INSERT INTO account_flow
            (user_id, account_id, seq, flow_type, amount_cents, balance_before_cents, balance_after_cents,
             biz_date, source, remark, created_at)
           SELECT user_id, id, 1, '{}', balance_cents, 0, balance_cents, '{}', '{}', '期初结转：迁移前余额', {}
           FROM accounts"#,
        FlowType::Migration.as_str(),
        now.format_datetime(),
        SOURCE_MIGRATION,
        now.timestamp()
    ))?;

    let issues = reconcile_all(dao)?;
    if !issues.is_empty() {
        return Err(Error::SqlError(format!(
            "ledger reconcile failed after migration: {:?}",
            issues
        )));
    }
    Ok(())
}

/// v1 迁移前的数据检查（只读）：孤儿账单、超过两位小数的金额。
/// 只返回告警供人工处理，不阻断迁移、不修改数据
fn v1_precheck(dao: &Dao<SqliteConnection>) -> Result<Vec<String>, Error> {
    let accounts: Vec<Account> = dao.list_all()?;
    let bills: Vec<Bill> = dao.list_all()?;
    let exists = |id: i32| accounts.iter().any(|a| a.id == id);
    let mut warnings = vec![];
    for bill in &bills {
        let target_missing = bill.bill_type == "transfer" && !bill.target_account_id.is_some_and(exists);
        if !exists(bill.account_id) || target_missing {
            warnings.push(format!(
                "orphan bill {} (account {}, target {:?})",
                bill.id, bill.account_id, bill.target_account_id
            ));
        }
    }
    // 旧数据还没有 *_cents 列，读取时已按 REAL 四舍五入；这里对照原始值找出真正的多位小数
    let mut search = Search::new();
    search.fileds = "id, amount".to_string();
    for row in dao.list::<LegacyAmount>(&mut search)? {
        if yuan_to_cents(row.amount).is_err() {
            warnings.push(format!("bill {} amount {} has more than 2 decimals", row.id, row.amount));
        }
    }
    Ok(warnings)
}

/// 读取旧 REAL 金额的只读视图
#[derive(Debug, Default)]
struct LegacyAmount {
    id: i32,
    amount: f64,
}

impl Table for LegacyAmount {
    fn id() -> &'static str {
        "id"
    }

    fn id_auto_increase() -> bool {
        true
    }

    fn columns() -> Vec<&'static str> {
        vec!["id", "amount"]
    }

    fn id_value(&self) -> String {
        self.id.to_string()
    }

    fn table_name() -> &'static str {
        "bills"
    }

    fn from_json_object(v: &lib_json::object::JsonObject) -> Result<Self, Error> {
        Ok(Self {
            id: v.get_i32("id").unwrap_or(0),
            amount: v.get_f64("amount").unwrap_or(0.0),
        })
    }

    fn to_json_object(&self) -> Result<lib_json::object::JsonObject, Error> {
        Err(Error::ArgError("read only".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Account, AccountFlow, Bill, init_table};

    /// 模拟旧版本数据库：只有初始表结构和 REAL 金额
    fn legacy_db() -> Dao<SqliteConnection> {
        let dao = Dao::with_datasource(":memory:").unwrap();
        init_table(&dao).unwrap();
        dao.execute(
            "INSERT INTO accounts (user_id, name, account_type, balance, created_at, updated_at)
             VALUES (2, '工商S', 'credit', 2804.469999999999, 1, 1),
                    (2, '现金', 'cash', -12.5, 1, 1)",
        )
        .unwrap();
        dao.execute(
            "INSERT INTO bills (user_id, bill_type, amount, category_id, account_id, target_account_id, date, created_at, updated_at)
             VALUES (2, 'expense', 12.34, 1, 1, 0, '2026-01-01 10:00:00', 1, 1),
                    (2, 'transfer', 100.1, 0, 1, 2, '2026-01-02 10:00:00', 1, 1)",
        )
        .unwrap();
        dao
    }

    #[test]
    fn v1_converts_amounts_and_carries_forward_balances() {
        let dao = legacy_db();
        run(&dao).unwrap();

        let accounts: Vec<Account> = dao.list_all().unwrap();
        assert_eq!(
            accounts.iter().map(|a| a.balance_cents).collect::<Vec<_>>(),
            vec![280447, -1250]
        );
        assert!(accounts.iter().all(|a| a.archived == 0));

        let bills: Vec<Bill> = dao.list_all().unwrap();
        assert_eq!(
            bills.iter().map(|b| b.amount_cents).collect::<Vec<_>>(),
            vec![1234, 10010]
        );
        assert!(bills.iter().all(|b| b.status == 0));

        let flows: Vec<AccountFlow> = dao.list_all().unwrap();
        assert_eq!(flows.len(), 2);
        assert!(flows.iter().all(|f| f.seq == 1
            && f.flow_type == "migration"
            && f.source == "migration"
            && f.balance_before_cents == 0));
        assert_eq!(flows[0].balance_after_cents, 280447);
        assert!(reconcile_all(&dao).unwrap().is_empty());
    }

    #[test]
    fn precheck_reports_orphans_and_extra_decimals() {
        let dao = legacy_db();
        dao.execute(
            "INSERT INTO bills (user_id, bill_type, amount, account_id, target_account_id, date, created_at, updated_at)
             VALUES (2, 'expense', 1.005, 9, 0, '2026-01-03 10:00:00', 1, 1)",
        )
        .unwrap();
        let warnings = v1_precheck(&dao).unwrap();
        assert_eq!(warnings.len(), 2, "{:?}", warnings);
        assert!(warnings[0].contains("orphan bill 3"));
        assert!(warnings[1].contains("bill 3 amount"));
    }

    #[test]
    fn run_is_idempotent() {
        let dao = legacy_db();
        run(&dao).unwrap();
        run(&dao).unwrap();
        let flows: Vec<AccountFlow> = dao.list_all().unwrap();
        assert_eq!(flows.len(), 2);
        let versions: Vec<SchemaVersion> = dao.list_all().unwrap();
        assert_eq!(versions.len(), 1);
    }

    #[test]
    fn fresh_database_migrates_cleanly() {
        let dao = Dao::with_datasource(":memory:").unwrap();
        init_table(&dao).unwrap();
        run(&dao).unwrap();
        let flows: Vec<AccountFlow> = dao.list_all().unwrap();
        assert!(flows.is_empty());
    }

    /// 在真实数据库的副本上演练迁移（会修改该文件）：
    /// `BILLRECO_REHEARSE_DB=path/to/copy.db cargo test -p app --bin app rehearse -- --ignored`
    #[test]
    #[ignore]
    fn rehearse_on_database_copy() {
        let path = std::env::var("BILLRECO_REHEARSE_DB").expect("BILLRECO_REHEARSE_DB not set");
        let dao = Dao::with_datasource(&path).unwrap();
        init_table(&dao).unwrap();
        run(&dao).unwrap();
        let issues = reconcile_all(&dao).unwrap();
        assert!(issues.is_empty(), "{:?}", issues);
    }
}
