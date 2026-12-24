//! 账户流水（总账）：所有余额变动都必须经由这里写入，保证
//! 「账户余额 = 最后一条流水的变动后余额」以及流水链的连续性。

use lib_date::Calendar;
use lib_log::log;
use lib_sql::{
    SqliteConnection,
    sources::Dao,
    traits::{CommInterface, Error},
    utils::{Operator, Search},
};

use crate::{
    model::{Account, AccountFlow, Bill},
    utils::{
        auth_db::UserDao,
        balance::{BalanceOperation, bill_changes},
    },
};

/// 流水类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowType {
    /// 开户期初余额
    Opening,
    /// 账单入账
    Bill,
    /// 冲销账单（账单修改前的旧版本 / 账单作废）
    Reversal,
    /// 手工调整余额
    Adjust,
    /// 迁移时的期初结转
    Migration,
}

impl FlowType {
    pub fn as_str(&self) -> &'static str {
        match self {
            FlowType::Opening => "opening",
            FlowType::Bill => "bill",
            FlowType::Reversal => "reversal",
            FlowType::Adjust => "adjust",
            FlowType::Migration => "migration",
        }
    }
}

/// 流水来源：正常业务写入
pub const SOURCE_NORMAL: &str = "normal";
/// 流水来源：迁移生成
pub const SOURCE_MIGRATION: &str = "migration";

/// 一次待记账的余额变动
#[derive(Debug, Clone)]
pub struct Posting<'a> {
    pub flow_type: FlowType,
    /// 变动金额（分）
    pub delta: i64,
    pub bill_id: Option<i32>,
    pub reversal_of: Option<i32>,
    pub biz_date: String,
    pub remark: &'a str,
}

impl<'a> Posting<'a> {
    /// 与账单无关的变动（开户、调整余额等），业务日期为当前时间
    pub fn manual(flow_type: FlowType, delta: i64, remark: &'a str) -> Self {
        Posting {
            flow_type,
            delta,
            bill_id: None,
            reversal_of: None,
            biz_date: Calendar::now().format_datetime(),
            remark,
        }
    }
}

/// 账户的最后一条流水
pub fn last_flow(dao: &UserDao, account_id: i32) -> Result<Option<AccountFlow>, Error> {
    let mut search = Search::new();
    search.matcher.and("account_id", Operator::Eq, account_id);
    latest(dao, search)
}

/// 按 seq 倒序取满足条件的最后一条流水
fn latest(dao: &UserDao, mut search: Search) -> Result<Option<AccountFlow>, Error> {
    search.sort.add("seq", true);
    search.start = 0;
    search.limit = 1;
    Ok(dao.search::<AccountFlow>(&mut search)?.into_iter().next())
}

/// 记一笔流水并更新账户余额（需在事务中调用）。
/// 变动前余额以账户当前余额为准；若与上一条流水的变动后余额不一致，记录告警交由对账处理
pub fn post(dao: &UserDao, account: &mut Account, posting: &Posting) -> Result<AccountFlow, Error> {
    let before = account.balance_cents;
    let after = before
        .checked_add(posting.delta)
        .ok_or_else(|| Error::ArgError("balance overflow".to_string()))?;

    let last = last_flow(dao, account.id)?;
    if let Some(last) = &last
        && last.balance_after_cents != before
    {
        log::log_warn(&format!(
            "ledger; account {} balance {} differs from last flow {} (after {})",
            account.id, before, last.id, last.balance_after_cents
        ));
    }

    let now = Calendar::now().timestamp();
    account.balance_cents = after;
    account.updated_at = now as i32;
    dao.set(account.clone())?;

    let mut flow = AccountFlow {
        id: 0,
        user_id: account.user_id,
        account_id: account.id,
        seq: last.map(|l| l.seq + 1).unwrap_or(1),
        flow_type: posting.flow_type.as_str().to_string(),
        amount_cents: posting.delta,
        balance_before_cents: before,
        balance_after_cents: after,
        bill_id: posting.bill_id,
        reversal_of: posting.reversal_of,
        biz_date: posting.biz_date.clone(),
        source: SOURCE_NORMAL.to_string(),
        remark: posting.remark.to_string(),
        created_at: now,
    };
    flow.id = dao.add(flow.clone())?;
    Ok(flow)
}

/// 账单在某账户上当前生效的入账流水（最近一条 bill 流水）
fn active_bill_flow(dao: &UserDao, bill_id: i32, account_id: i32) -> Result<Option<AccountFlow>, Error> {
    let mut search = Search::new();
    search.matcher.and("bill_id", Operator::Eq, bill_id);
    search.matcher.and("account_id", Operator::Eq, account_id);
    search.matcher.and("flow_type", Operator::Eq, FlowType::Bill.as_str());
    latest(dao, search)
}

/// 账单记账错误
#[derive(Debug)]
pub enum PostError {
    /// 业务规则不满足（账户不存在等）
    Invalid(String),
    Db(Error),
}

impl From<Error> for PostError {
    fn from(e: Error) -> Self {
        PostError::Db(e)
    }
}

/// 按账单入账（Apply）或冲销（Revert），为每个受影响账户写一条流水（需在事务中调用）。
/// `accounts` 中的余额会同步更新，便于同一事务内先冲销再入账
pub fn post_bill(
    dao: &UserDao,
    bill: &Bill,
    accounts: &mut [Account],
    op: BalanceOperation,
    remark: &str,
) -> Result<Vec<AccountFlow>, PostError> {
    let changes = bill_changes(bill, accounts, op).map_err(PostError::Invalid)?;
    let mut flows = Vec::with_capacity(changes.len());
    for change in changes {
        let account = accounts
            .iter_mut()
            .find(|a| a.id == change.account_id)
            .ok_or_else(|| PostError::Invalid("Account not found".to_string()))?;
        let (flow_type, reversal_of) = match op {
            BalanceOperation::Apply => (FlowType::Bill, None),
            // 迁移前的账单没有入账流水，reversal_of 为空
            BalanceOperation::Revert => (
                FlowType::Reversal,
                active_bill_flow(dao, bill.id, account.id)?.map(|f| f.id),
            ),
        };
        flows.push(post(
            dao,
            account,
            &Posting {
                flow_type,
                delta: change.delta,
                bill_id: Some(bill.id),
                reversal_of,
                biz_date: bill.date.clone(),
                remark,
            },
        )?);
    }
    Ok(flows)
}

/// 校验单个账户的流水链，返回发现的问题（为空表示一致）。
/// `flows` 需按 seq 升序
pub fn check_chain(account: &Account, flows: &[AccountFlow]) -> Vec<String> {
    let mut issues = vec![];
    let Some(last) = flows.last() else {
        issues.push(format!("account {}: no flows", account.id));
        return issues;
    };
    let mut prev_after = 0;
    for (i, flow) in flows.iter().enumerate() {
        let expected_seq = i as i64 + 1;
        if flow.seq != expected_seq {
            issues.push(format!(
                "account {}: flow {} seq {} expected {}",
                account.id, flow.id, flow.seq, expected_seq
            ));
        }
        if flow.balance_before_cents != prev_after {
            issues.push(format!(
                "account {}: flow {} before {} != previous after {}",
                account.id, flow.id, flow.balance_before_cents, prev_after
            ));
        }
        if flow.balance_before_cents + flow.amount_cents != flow.balance_after_cents {
            issues.push(format!(
                "account {}: flow {} before {} + amount {} != after {}",
                account.id, flow.id, flow.balance_before_cents, flow.amount_cents, flow.balance_after_cents
            ));
        }
        prev_after = flow.balance_after_cents;
    }
    if last.balance_after_cents != account.balance_cents {
        issues.push(format!(
            "account {}: balance {} != last flow after {}",
            account.id, account.balance_cents, last.balance_after_cents
        ));
    }
    issues
}

/// 全库对账：校验所有账户（含已归档）的流水链和余额，返回发现的问题
pub fn reconcile_all(dao: &Dao<SqliteConnection>) -> Result<Vec<String>, Error> {
    let accounts: Vec<Account> = dao.list_all()?;
    let mut search = Search::new();
    search.sort.add("account_id", false);
    search.sort.add("seq", false);
    let flows: Vec<AccountFlow> = dao.list(&mut search)?;

    let mut issues = vec![];
    for account in &accounts {
        let own: Vec<AccountFlow> = flows
            .iter()
            .filter(|f| f.account_id == account.id)
            .cloned()
            .collect();
        issues.extend(check_chain(account, &own));
    }
    Ok(issues)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(seq: i64, amount: i64, before: i64) -> AccountFlow {
        AccountFlow {
            id: seq as i32,
            account_id: 1,
            seq,
            amount_cents: amount,
            balance_before_cents: before,
            balance_after_cents: before + amount,
            ..AccountFlow::default()
        }
    }

    fn account(balance_cents: i64) -> Account {
        Account {
            id: 1,
            balance_cents,
            ..Account::default()
        }
    }

    #[test]
    fn consistent_chain_has_no_issues() {
        let flows = vec![flow(1, 1000, 0), flow(2, -300, 1000), flow(3, 50, 700)];
        assert!(check_chain(&account(750), &flows).is_empty());
    }

    #[test]
    fn balance_mismatch_is_reported() {
        let flows = vec![flow(1, 1000, 0)];
        assert_eq!(check_chain(&account(999), &flows).len(), 1);
    }

    #[test]
    fn broken_link_and_gap_are_reported() {
        let flows = vec![flow(1, 1000, 0), flow(3, -300, 900)];
        let issues = check_chain(&account(600), &flows);
        assert_eq!(issues.len(), 2, "{:?}", issues);
    }

    #[test]
    fn account_without_flows_is_reported() {
        assert_eq!(check_chain(&account(0), &[]).len(), 1);
    }
}
