use crate::model::{Account, Bill};

/// 账单对账户余额的操作
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BalanceOperation {
    /// 应用账单对账户余额的影响
    Apply,
    /// 回滚账单对账户余额的影响
    Revert,
}

/// 合法的账单类型
pub const BILL_TYPES: [&str; 3] = ["expense", "income", "transfer"];

/// 账单对单个账户余额的影响
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BalanceChange {
    pub account_id: i32,
    /// 变动金额（分），正为增加，负为减少
    pub delta: i64,
}

/// 计算账单对账户余额的影响（纯计算，不修改账户、不访问数据库）。
///
/// - Apply：账户必须存在；转账必须有目标账户且不能与源账户相同。
/// - Revert：已不存在的账户会被跳过，保证历史孤儿账单仍可修改/删除。
pub fn bill_changes(
    bill: &Bill,
    accounts: &[Account],
    op: BalanceOperation,
) -> Result<Vec<BalanceChange>, String> {
    if !BILL_TYPES.contains(&bill.bill_type.as_str()) {
        return Err("Invalid bill type".to_string());
    }
    let applying = op == BalanceOperation::Apply;
    let factor = if applying { 1 } else { -1 };

    // 转账的目标账户；与源账户相同的历史数据回滚时只处理源账户
    let target_id = if bill.bill_type == "transfer" {
        match bill.target_account_id {
            None if applying => return Err("Transfer requires target account".to_string()),
            Some(t) if t == bill.account_id => {
                if applying {
                    return Err("Transfer target must differ from source account".to_string());
                }
                None
            }
            other => other,
        }
    } else {
        None
    };

    let exists = |id: i32| accounts.iter().any(|a| a.id == id);
    let main_exists = exists(bill.account_id);
    let target_exists = target_id.is_some_and(exists);
    if applying {
        if !main_exists {
            return Err("Account not found".to_string());
        }
        if target_id.is_some() && !target_exists {
            return Err("Target account not found".to_string());
        }
    }

    let mut changes = vec![];
    if main_exists {
        let delta = if bill.bill_type == "income" { bill.amount_cents } else { -bill.amount_cents };
        changes.push(BalanceChange {
            account_id: bill.account_id,
            delta: delta * factor,
        });
    }
    if let (true, Some(target)) = (target_exists, target_id) {
        changes.push(BalanceChange {
            account_id: target,
            delta: bill.amount_cents * factor,
        });
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: i32) -> Account {
        Account {
            id,
            ..Account::default()
        }
    }

    fn bill(bill_type: &str, amount_cents: i64, account_id: i32, target: Option<i32>) -> Bill {
        Bill {
            bill_type: bill_type.to_string(),
            amount_cents,
            account_id,
            target_account_id: target,
            ..Bill::default()
        }
    }

    fn change(account_id: i32, delta: i64) -> BalanceChange {
        BalanceChange { account_id, delta }
    }

    #[test]
    fn applying_an_expense_reduces_the_account() {
        let accounts = vec![account(1), account(2)];
        let changes = bill_changes(&bill("expense", 3000, 1, None), &accounts, BalanceOperation::Apply).unwrap();
        assert_eq!(changes, vec![change(1, -3000)]);
    }

    #[test]
    fn reverting_an_income_reduces_the_account() {
        let accounts = vec![account(1)];
        let changes = bill_changes(&bill("income", 3000, 1, None), &accounts, BalanceOperation::Revert).unwrap();
        assert_eq!(changes, vec![change(1, -3000)]);
    }

    #[test]
    fn applying_a_transfer_moves_money_between_accounts() {
        let accounts = vec![account(1), account(2)];
        let changes =
            bill_changes(&bill("transfer", 4000, 1, Some(2)), &accounts, BalanceOperation::Apply).unwrap();
        assert_eq!(changes, vec![change(1, -4000), change(2, 4000)]);
    }

    #[test]
    fn revert_is_the_exact_opposite_of_apply() {
        let accounts = vec![account(1), account(2)];
        let b = bill("transfer", 2550, 2, Some(1));
        let applied = bill_changes(&b, &accounts, BalanceOperation::Apply).unwrap();
        let reverted = bill_changes(&b, &accounts, BalanceOperation::Revert).unwrap();
        let negated: Vec<_> = applied.iter().map(|c| change(c.account_id, -c.delta)).collect();
        assert_eq!(reverted, negated);
    }

    #[test]
    fn transfer_to_the_same_account_is_rejected() {
        let accounts = vec![account(1)];
        assert!(bill_changes(&bill("transfer", 1000, 1, Some(1)), &accounts, BalanceOperation::Apply).is_err());
    }

    #[test]
    fn transfer_without_target_is_rejected() {
        let accounts = vec![account(1)];
        assert!(bill_changes(&bill("transfer", 1000, 1, None), &accounts, BalanceOperation::Apply).is_err());
    }

    #[test]
    fn applying_to_an_unknown_account_is_rejected() {
        let accounts = vec![account(1)];
        assert!(bill_changes(&bill("transfer", 1000, 1, Some(9)), &accounts, BalanceOperation::Apply).is_err());
    }

    #[test]
    fn reverting_a_bill_of_a_deleted_account_is_allowed() {
        let accounts = vec![account(2)];
        let changes =
            bill_changes(&bill("transfer", 500, 1, Some(2)), &accounts, BalanceOperation::Revert).unwrap();
        assert_eq!(changes, vec![change(2, -500)]);

        let changes = bill_changes(&bill("expense", 500, 1, None), &accounts, BalanceOperation::Revert).unwrap();
        assert!(changes.is_empty());
    }

    #[test]
    fn unknown_bill_type_is_rejected() {
        let accounts = vec![account(1)];
        assert!(bill_changes(&bill("gift", 100, 1, None), &accounts, BalanceOperation::Apply).is_err());
    }
}
