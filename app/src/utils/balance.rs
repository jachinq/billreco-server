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

/// 计算账单对账户余额的影响并直接修改 `accounts`（不访问数据库），返回余额发生变化的账户 id。
///
/// - Apply：账户必须存在；转账必须有目标账户且不能与源账户相同。
/// - Revert：已不存在的账户会被跳过，保证历史孤儿账单仍可修改/删除。
///
/// 出错时 `accounts` 保持不变。
pub fn apply_bill(
    bill: &Bill,
    accounts: &mut [Account],
    op: BalanceOperation,
) -> Result<Vec<i32>, String> {
    if !BILL_TYPES.contains(&bill.bill_type.as_str()) {
        return Err("Invalid bill type".to_string());
    }
    let applying = op == BalanceOperation::Apply;
    let factor = if applying { 1.0 } else { -1.0 };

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

    let main_idx = accounts.iter().position(|a| a.id == bill.account_id);
    let target_idx = target_id.and_then(|t| accounts.iter().position(|a| a.id == t));
    if applying {
        if main_idx.is_none() {
            return Err("Account not found".to_string());
        }
        if target_id.is_some() && target_idx.is_none() {
            return Err("Target account not found".to_string());
        }
    }

    let mut changed = vec![];
    if let Some(i) = main_idx {
        let delta = if bill.bill_type == "income" { bill.amount } else { -bill.amount };
        accounts[i].balance += delta * factor;
        changed.push(accounts[i].id);
    }
    if let Some(j) = target_idx {
        accounts[j].balance += bill.amount * factor;
        changed.push(accounts[j].id);
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: i32, balance: f64) -> Account {
        Account {
            id,
            balance,
            ..Account::default()
        }
    }

    fn bill(bill_type: &str, amount: f64, account_id: i32, target: Option<i32>) -> Bill {
        Bill {
            bill_type: bill_type.to_string(),
            amount,
            account_id,
            target_account_id: target,
            ..Bill::default()
        }
    }

    fn balances(accounts: &[Account]) -> Vec<f64> {
        accounts.iter().map(|a| a.balance).collect()
    }

    #[test]
    fn applying_an_expense_reduces_the_account() {
        let mut accounts = vec![account(1, 100.0), account(2, 50.0)];
        let changed = apply_bill(&bill("expense", 30.0, 1, None), &mut accounts, BalanceOperation::Apply).unwrap();
        assert_eq!(changed, vec![1]);
        assert_eq!(balances(&accounts), vec![70.0, 50.0]);
    }

    #[test]
    fn reverting_an_income_reduces_the_account() {
        let mut accounts = vec![account(1, 100.0)];
        apply_bill(&bill("income", 30.0, 1, None), &mut accounts, BalanceOperation::Revert).unwrap();
        assert_eq!(balances(&accounts), vec![70.0]);
    }

    #[test]
    fn applying_a_transfer_moves_money_between_accounts() {
        let mut accounts = vec![account(1, 100.0), account(2, 0.0)];
        let mut changed =
            apply_bill(&bill("transfer", 40.0, 1, Some(2)), &mut accounts, BalanceOperation::Apply).unwrap();
        changed.sort();
        assert_eq!(changed, vec![1, 2]);
        assert_eq!(balances(&accounts), vec![60.0, 40.0]);
    }

    #[test]
    fn apply_then_revert_restores_balances() {
        let mut accounts = vec![account(1, 100.0), account(2, 10.0)];
        let b = bill("transfer", 25.5, 2, Some(1));
        apply_bill(&b, &mut accounts, BalanceOperation::Apply).unwrap();
        apply_bill(&b, &mut accounts, BalanceOperation::Revert).unwrap();
        assert_eq!(balances(&accounts), vec![100.0, 10.0]);
    }

    #[test]
    fn transfer_to_the_same_account_is_rejected() {
        let mut accounts = vec![account(1, 100.0)];
        let result = apply_bill(&bill("transfer", 10.0, 1, Some(1)), &mut accounts, BalanceOperation::Apply);
        assert!(result.is_err());
        assert_eq!(balances(&accounts), vec![100.0]);
    }

    #[test]
    fn transfer_without_target_is_rejected() {
        let mut accounts = vec![account(1, 100.0)];
        let result = apply_bill(&bill("transfer", 10.0, 1, None), &mut accounts, BalanceOperation::Apply);
        assert!(result.is_err());
    }

    #[test]
    fn applying_to_an_unknown_account_is_rejected_without_changes() {
        let mut accounts = vec![account(1, 100.0)];
        let result = apply_bill(&bill("transfer", 10.0, 1, Some(9)), &mut accounts, BalanceOperation::Apply);
        assert!(result.is_err());
        assert_eq!(balances(&accounts), vec![100.0]);
    }

    #[test]
    fn reverting_a_bill_of_a_deleted_account_is_allowed() {
        let mut accounts = vec![account(2, 10.0)];
        let changed =
            apply_bill(&bill("transfer", 5.0, 1, Some(2)), &mut accounts, BalanceOperation::Revert).unwrap();
        assert_eq!(changed, vec![2]);
        assert_eq!(balances(&accounts), vec![5.0]);

        let changed = apply_bill(&bill("expense", 5.0, 1, None), &mut accounts, BalanceOperation::Revert).unwrap();
        assert!(changed.is_empty());
    }

    #[test]
    fn unknown_bill_type_is_rejected() {
        let mut accounts = vec![account(1, 100.0)];
        assert!(apply_bill(&bill("gift", 1.0, 1, None), &mut accounts, BalanceOperation::Apply).is_err());
    }
}
