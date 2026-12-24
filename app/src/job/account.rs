use std::{panic, thread, time::Duration};

use lib_date::Calendar;
use lib_log::log;
use lib_sql::{
    SqliteConnection,
    sources::Dao,
    traits::CommInterface,
    utils::{Operator, Search},
};

use crate::{
    model::{Account, AccountRecord},
    utils::{ledger::reconcile_all, money::cents_to_yuan},
};

/// 每月 1 号 0 点之后延迟多少秒执行
const RUN_DELAY_SECS: i64 = 5 * 60;
/// 最长休眠时间，定期醒来重新校准，避免系统时间调整导致错过执行
const MAX_SLEEP_SECS: i64 = 60 * 60;

/// 下一次执行时间：下个月 1 号 00:05
fn next_run_after(now: &Calendar) -> i64 {
    now.months_beg(1).timestamp() + RUN_DELAY_SECS
}

/// 启动后台线程，每月 1 号记录一次所有账户的余额快照，并做一次全库对账
pub fn start() {
    thread::spawn(move || {
        if panic::catch_unwind(reconcile_task).is_err() {
            log::log_err("reconcile; task panicked");
        }
        let now = Calendar::now();
        // 若恰好在 1 号启动，立即补跑一次（任务本身是幂等的）
        let mut next_run = if now.day() == 1 {
            now.timestamp()
        } else {
            next_run_after(&now)
        };

        loop {
            let now = Calendar::now();
            if now.timestamp() >= next_run {
                if panic::catch_unwind(start_task).is_err() {
                    log::log_err("account job; task panicked");
                }
                if panic::catch_unwind(reconcile_task).is_err() {
                    log::log_err("reconcile; task panicked");
                }
                next_run = next_run_after(&now);
            }
            let wait = (next_run - Calendar::now().timestamp()).clamp(1, MAX_SLEEP_SECS);
            thread::sleep(Duration::from_secs(wait as u64));
        }
    });
}

fn start_task() {
    log::log_info("start account job...");

    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            log::log_err(&format!("account job; init dao error: {:?}", e));
            return;
        }
    };

    let accounts: Vec<Account> = match dao.list_all() {
        Ok(list) => list,
        Err(e) => {
            log::log_err(&format!("account job; list all error: {:?}", e));
            return;
        }
    };

    for account in accounts.into_iter().filter(|a| a.archived == 0) {
        let entity = AccountRecord::from(&account);
        match record_exists(&dao, &entity) {
            Ok(true) => continue,
            Ok(false) => {}
            Err(e) => {
                log::log_err(&format!("account job; check record error: {:?}, {:?}", e, entity));
                continue;
            }
        }
        if let Err(e) = dao.add(entity.clone()) {
            log::log_err(&format!("account job; add record error: {:?}, {:?}", e, entity));
        }
    }

    log::log_info("account job end.");
}

/// 全库对账：只记录问题，不自动修正
fn reconcile_task() {
    let dao = match Dao::new() {
        Ok(dao) => dao,
        Err(e) => {
            log::log_err(&format!("reconcile; init dao error: {:?}", e));
            return;
        }
    };
    match reconcile_all(&dao) {
        Ok(issues) if issues.is_empty() => log::log_info("reconcile; ledger is consistent"),
        Ok(issues) => {
            for issue in issues {
                log::log_err(&format!("reconcile; {}", issue));
            }
        }
        Err(e) => log::log_err(&format!("reconcile; error: {:?}", e)),
    }
}

/// 同一账户同一日期的快照已存在（保证任务可重复执行）
fn record_exists(
    dao: &Dao<SqliteConnection>,
    record: &AccountRecord,
) -> Result<bool, lib_sql::traits::Error> {
    let mut search = Search::new();
    search.matcher.and("account_id", Operator::Eq, record.account_id);
    search.matcher.and("date", Operator::Eq, record.date.as_str());
    Ok(!dao.list::<AccountRecord>(&mut search)?.is_empty())
}

impl From<&Account> for AccountRecord {
    fn from(value: &Account) -> Self {
        Self {
            id: 0,
            user_id: value.user_id,
            account_id: value.id,
            name: value.name.to_string(),
            description: value.description.to_string(),
            balance: cents_to_yuan(value.balance_cents),
            date: Calendar::now().days_beg(-1).format_date(),
            created_at: Calendar::now().timestamp() as i32,
        }
    }
}
