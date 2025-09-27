use std::{thread, time::Duration};

use lib_date::Calendar;
use lib_log::log;
use lib_sql::{SqliteConnection, sources::Dao, traits::CommInterface};

use crate::model::{Account, AccountRecord};

static DEBUG: bool = false;
static DATE: &str = "2025-10-01 00:12:30";
pub fn start() {
    // 启动后台线程，每天凌晨0点执行一次
    thread::spawn(move || {
        loop {
            // 获取当前时间
            let now = if DEBUG {
                Calendar::from_datetime_str(DATE)
            } else {
                Calendar::now()
            };

            // 判断是否为1号0点
            if now.day() == 1 && now.hour() == 0 {
                start_task();
            }
            // 休眠一小时
            thread::sleep(Duration::from_secs(60 * 60));
            log::log_info("account job; sleep one hour.");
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

    // 获取所有资产信息
    let accounts = get_all_account(&dao);

    if accounts.is_empty() {
        log::log_info("account job; no account.");
        return;
    }
    // 记录当前数据
    for account in accounts {
        let mut entity = AccountRecord::from(&account);
        if DEBUG {
            entity.date = Calendar::from_datetime_str(DATE)
                .days_beg(-1)
                .format_date()
                .to_string();
            log::log_debug(&format!("DEBUG account job; add record: {:?}", entity));
            continue;
        }
        match dao.add(entity.clone()) {
            Ok(size) => log::log_info(&format!(
                "account job; add record size: {}, {:?}",
                size, entity
            )),
            Err(e) => log::log_err(&format!(
                "account job; add record error: {:?}, {:?}",
                e, entity
            )),
        }
    }

    log::log_info("account job end.");
}

fn get_all_account(dao: &Dao<SqliteConnection>) -> Vec<Account> {
    let list: Vec<Account> = match dao.list_all() {
        Ok(list) => list,
        Err(e) => {
            log::log_err(&format!("account job; list all error: {:?}", e));
            return vec![];
        }
    };
    list
}

impl From<&Account> for AccountRecord {
    fn from(value: &Account) -> Self {
        Self {
            id: value.id,
            user_id: value.user_id,
            account_id: value.id,
            name: value.name.to_string(),
            description: value.description.to_string(),
            balance: value.balance,
            date: Calendar::now().days_beg(-1).format_date(),
            created_at: Calendar::now().timestamp() as i32,
        }
    }
}
