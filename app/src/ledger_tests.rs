//! 账务流程测试：在内存数据库上走完整的账户 / 账单写操作，校验流水链、余额和审计记录

use std::collections::HashMap;

use lib_sql::{
    SqliteConnection,
    sources::Dao,
    traits::CommInterface,
    utils::{Operator, Search},
};

use crate::{
    controller::{
        account::{
            AccountError, CreateAccountRequest, UpdateAccountRequest, archive_account, create_account,
            list_account_flows, update_account,
        },
        bill::{BillError, CreateBillRequest, UpdateBillRequest, create_bill, update_bill, void_bill, void_bills},
    },
    migration,
    model::{Account, AccountFlow, Bill, BillRevision, init_table},
    utils::{auth_db::UserDao, ledger::reconcile_all},
};

const USER: i32 = 2;

fn migrated_db() -> Dao<SqliteConnection> {
    let dao = Dao::with_datasource(":memory:").unwrap();
    init_table(&dao).unwrap();
    migration::run(&dao).unwrap();
    dao
}

fn user_dao() -> UserDao {
    UserDao::with_dao(USER, migrated_db())
}

fn open_account(dao: &UserDao, name: &str, balance: f64) -> Account {
    create_account(
        dao,
        &CreateAccountRequest {
            name: name.to_string(),
            account_type: "cash".to_string(),
            balance,
            color: "#000".to_string(),
            description: None,
        },
    )
    .unwrap()
}

fn new_bill(bill_type: &str, amount: f64, account_id: i32, target: Option<i32>) -> CreateBillRequest {
    CreateBillRequest {
        bill_type: bill_type.to_string(),
        amount,
        category_id: None,
        account_id,
        target_account_id: target,
        description: Some("午饭".to_string()),
        date: "2026-12-01 12:00:00".to_string(),
    }
}

fn empty_update() -> UpdateBillRequest {
    UpdateBillRequest {
        bill_type: None,
        amount: None,
        category_id: None,
        account_id: None,
        target_account_id: None,
        description: None,
        date: None,
    }
}

fn flows_of(dao: &UserDao, account_id: i32) -> Vec<AccountFlow> {
    let mut search = Search::new();
    search.matcher.and("account_id", Operator::Eq, account_id);
    search.sort.add("seq", false);
    dao.search(&mut search).unwrap()
}

fn balance_of(dao: &UserDao, account_id: i32) -> i64 {
    dao.get::<Account>(account_id).unwrap().unwrap().balance_cents
}

fn revisions_of(dao: &UserDao, bill_id: i32) -> Vec<BillRevision> {
    let mut search = Search::new();
    search.matcher.and("bill_id", Operator::Eq, bill_id);
    search.sort.add("id", false);
    dao.search(&mut search).unwrap()
}

fn assert_consistent(dao: &UserDao) {
    let issues = reconcile_all(dao.inner()).unwrap();
    assert!(issues.is_empty(), "{:?}", issues);
}

#[test]
fn opening_balance_is_written_as_first_flow() {
    let dao = user_dao();
    let account = open_account(&dao, "现金", 100.0);

    assert_eq!(account.balance_cents, 10000);
    let flows = flows_of(&dao, account.id);
    assert_eq!(flows.len(), 1);
    assert_eq!(flows[0].flow_type, "opening");
    assert_eq!((flows[0].balance_before_cents, flows[0].balance_after_cents), (0, 10000));
    assert_consistent(&dao);
}

#[test]
fn bill_lifecycle_produces_bill_reversal_and_void_flows() {
    let dao = user_dao();
    let account = open_account(&dao, "现金", 100.0);

    let bill = create_bill(&dao, &new_bill("expense", 30.0, account.id, None)).unwrap();
    assert_eq!(bill.amount_cents, 3000);
    assert_eq!(balance_of(&dao, account.id), 7000);

    let mut req = empty_update();
    req.amount = Some(20.0);
    update_bill(&dao, bill.id, &req).unwrap();
    assert_eq!(balance_of(&dao, account.id), 8000);

    void_bill(&dao, bill.id).unwrap();
    assert_eq!(balance_of(&dao, account.id), 10000);

    let flows = flows_of(&dao, account.id);
    let summary: Vec<_> = flows
        .iter()
        .map(|f| (f.seq, f.flow_type.as_str(), f.amount_cents, f.balance_after_cents))
        .collect();
    assert_eq!(
        summary,
        vec![
            (1, "opening", 10000, 10000),
            (2, "bill", -3000, 7000),
            (3, "reversal", 3000, 10000),
            (4, "bill", -2000, 8000),
            (5, "reversal", 2000, 10000),
        ]
    );
    // 冲销流水指向被冲销的入账流水，业务日期沿用账单日期
    assert_eq!(flows[2].reversal_of, Some(flows[1].id));
    assert_eq!(flows[4].reversal_of, Some(flows[3].id));
    assert!(flows[1..].iter().all(|f| f.bill_id == Some(bill.id) && f.biz_date == "2026-12-01 12:00:00"));

    // 软删除：账单仍在库中但对用户不可见
    assert!(dao.get::<Bill>(bill.id).unwrap().is_none());
    let raw: Vec<Bill> = dao.inner().list_all().unwrap();
    assert_eq!(raw[0].status, 1);

    let actions: Vec<_> = revisions_of(&dao, bill.id).into_iter().map(|r| r.action).collect();
    assert_eq!(actions, vec!["create", "update", "void"]);
    assert_consistent(&dao);
}

#[test]
fn update_revision_keeps_the_previous_version() {
    let dao = user_dao();
    let account = open_account(&dao, "现金", 100.0);
    let bill = create_bill(&dao, &new_bill("expense", 30.0, account.id, None)).unwrap();

    let mut req = empty_update();
    req.description = Some("晚饭".to_string());
    update_bill(&dao, bill.id, &req).unwrap();

    // 只改备注不产生流水，但留有变更前快照
    assert_eq!(flows_of(&dao, account.id).len(), 2);
    let revisions = revisions_of(&dao, bill.id);
    let before: Bill = serde_json::from_str(&revisions[1].snapshot).unwrap();
    assert_eq!(revisions[1].action, "update");
    assert_eq!(before.description, "午饭");
}

#[test]
fn moving_a_transfer_to_another_account_reverses_and_reposts() {
    let dao = user_dao();
    let a = open_account(&dao, "A", 100.0);
    let b = open_account(&dao, "B", 0.0);
    let c = open_account(&dao, "C", 0.0);

    let bill = create_bill(&dao, &new_bill("transfer", 40.0, a.id, Some(b.id))).unwrap();
    assert_eq!((balance_of(&dao, a.id), balance_of(&dao, b.id)), (6000, 4000));

    let mut req = empty_update();
    req.target_account_id = Some(c.id);
    update_bill(&dao, bill.id, &req).unwrap();
    assert_eq!(
        (balance_of(&dao, a.id), balance_of(&dao, b.id), balance_of(&dao, c.id)),
        (6000, 0, 4000)
    );
    assert_eq!(flows_of(&dao, a.id).len(), 4);
    assert_eq!(flows_of(&dao, b.id).len(), 3);
    assert_eq!(flows_of(&dao, c.id).len(), 2);
    assert_consistent(&dao);
}

#[test]
fn editing_account_balance_writes_an_adjust_flow() {
    let dao = user_dao();
    let account = open_account(&dao, "现金", 100.0);

    let mut req = UpdateAccountRequest {
        name: Some("钱包".to_string()),
        account_type: None,
        balance: Some(100.0),
        color: None,
        description: None,
    };
    update_account(&dao, account.id, &req).unwrap();
    assert_eq!(flows_of(&dao, account.id).len(), 1, "unchanged balance must not create a flow");

    req.balance = Some(55.5);
    let updated = update_account(&dao, account.id, &req).unwrap();
    assert_eq!(updated.balance_cents, 5550);
    assert_eq!(updated.name, "钱包");
    let flows = flows_of(&dao, account.id);
    assert_eq!(flows[1].flow_type, "adjust");
    assert_eq!(flows[1].amount_cents, -4450);
    assert_consistent(&dao);
}

#[test]
fn account_with_active_bills_cannot_be_archived() {
    let dao = user_dao();
    let account = open_account(&dao, "现金", 100.0);
    let bill = create_bill(&dao, &new_bill("expense", 30.0, account.id, None)).unwrap();

    assert!(archive_account(&dao, account.id).is_err());
    void_bill(&dao, bill.id).unwrap();
    archive_account(&dao, account.id).unwrap();

    // 归档后不可见、不可用，但账户和流水都还在
    assert!(dao.all::<Account>().unwrap().is_empty());
    assert!(matches!(
        create_bill(&dao, &new_bill("expense", 1.0, account.id, None)),
        Err(BillError::Invalid(_))
    ));
    let raw: Vec<Account> = dao.inner().list_all().unwrap();
    assert_eq!(raw[0].archived, 1);
    // 归档时剩余余额记一条清零流水
    assert_eq!(raw[0].balance_cents, 0);
    let flows = flows_of(&dao, account.id);
    assert_eq!(flows.len(), 4);
    assert_eq!((flows[3].flow_type.as_str(), flows[3].amount_cents), ("adjust", -10000));
    assert_consistent(&dao);
}

#[test]
fn batch_void_skips_missing_bills() {
    let dao = user_dao();
    let account = open_account(&dao, "现金", 100.0);
    let b1 = create_bill(&dao, &new_bill("expense", 10.0, account.id, None)).unwrap();
    let b2 = create_bill(&dao, &new_bill("income", 5.0, account.id, None)).unwrap();

    assert_eq!(void_bills(&dao, &[b1.id, 999, b2.id]).unwrap(), 2);
    assert_eq!(balance_of(&dao, account.id), 10000);
    assert_consistent(&dao);
}

#[test]
fn amounts_with_more_than_two_decimals_are_rejected() {
    let dao = user_dao();
    let account = open_account(&dao, "现金", 100.0);
    assert!(matches!(
        create_bill(&dao, &new_bill("expense", 1.005, account.id, None)),
        Err(BillError::Invalid(_))
    ));
    assert_eq!(flows_of(&dao, account.id).len(), 1);
}

#[test]
fn failed_bill_leaves_no_partial_writes() {
    let dao = user_dao();
    let account = open_account(&dao, "现金", 100.0);
    assert!(create_bill(&dao, &new_bill("transfer", 10.0, account.id, Some(999))).is_err());

    let raw: Vec<Bill> = dao.inner().list_all().unwrap();
    assert!(raw.is_empty());
    assert_eq!(balance_of(&dao, account.id), 10000);
    assert_eq!(flows_of(&dao, account.id).len(), 1);
}

#[test]
fn bills_from_before_migration_can_still_be_edited() {
    let dao = Dao::with_datasource(":memory:").unwrap();
    init_table(&dao).unwrap();
    dao.execute(
        "INSERT INTO accounts (user_id, name, account_type, balance, created_at, updated_at)
         VALUES (2, '现金', 'cash', 70.0, 1, 1)",
    )
    .unwrap();
    dao.execute(
        "INSERT INTO bills (user_id, bill_type, amount, account_id, target_account_id, date, created_at, updated_at)
         VALUES (2, 'expense', 30.0, 1, 0, '2026-01-01 10:00:00', 1, 1)",
    )
    .unwrap();
    migration::run(&dao).unwrap();
    let dao = UserDao::with_dao(USER, dao);

    // 旧数据的 target_account_id=0 视为未选择，只改备注不应产生流水
    let mut req = empty_update();
    req.description = Some("补充备注".to_string());
    update_bill(&dao, 1, &req).unwrap();
    assert_eq!(flows_of(&dao, 1).len(), 1);

    void_bill(&dao, 1).unwrap();
    let flows = flows_of(&dao, 1);
    let summary: Vec<_> = flows
        .iter()
        .map(|f| (f.flow_type.as_str(), f.amount_cents, f.balance_after_cents, f.reversal_of))
        .collect();
    assert_eq!(
        summary,
        vec![("migration", 7000, 7000, None), ("reversal", 3000, 10000, None)]
    );
    assert_consistent(&dao);
}

#[test]
fn list_account_flows_supports_global_archived_bill_trace_and_chain_check() {
    let dao = user_dao();
    let cash = open_account(&dao, "现金", 100.0);
    let bank = open_account(&dao, "银行卡", 50.0);
    // 归档银行卡（会产生归档清零流水，但仍应可审查）
    archive_account(&dao, bank.id).unwrap();

    // 记一笔支出并作废，再手工调余额
    let bill = create_bill(&dao, &new_bill("expense", 30.0, cash.id, None)).unwrap();
    void_bill(&dao, bill.id).unwrap();
    update_account(
        &dao,
        cash.id,
        &UpdateAccountRequest {
            name: None,
            account_type: None,
            balance: Some(125.0),
            color: None,
            description: None,
        },
    )
    .unwrap();

    // 1. 全账户查询（含已归档账户）：共 6 条流水（cash 4 条 + bank 2 条），按 id DESC
    let all = list_account_flows(&dao, &HashMap::new()).unwrap();
    assert!(all.selected_account.is_none());
    assert_eq!(all.accounts.len(), 2);
    assert!(all.accounts.iter().any(|a| a.id == bank.id && a.archived));
    assert_eq!(all.total, 6);
    assert_eq!(all.flows.len(), 6);

    // 2. 单账户查询（cash）：按 seq DESC，并附带流水链校验（应无异常）
    let mut cash_query = HashMap::new();
    cash_query.insert("accountId".to_string(), cash.id.to_string());
    let cash_res = list_account_flows(&dao, &cash_query).unwrap();
    let selected = cash_res.selected_account.as_ref().unwrap();
    assert_eq!(selected.id, cash.id);
    assert_eq!(selected.balance, 125.0);
    assert!(cash_res.chain_issues.is_empty());
    assert_eq!(cash_res.total, 4);
    let seqs: Vec<i64> = cash_res.flows.iter().map(|f| f.seq).collect();
    assert_eq!(seqs, vec![4, 3, 2, 1]);

    // 冲销流水应携带已作废账单摘要（status == 1）与 reversal_of
    let reversal = &cash_res.flows[1];
    assert_eq!(reversal.flow_type, "reversal");
    assert_eq!(reversal.amount, 30.0);
    assert!(reversal.reversal_of.is_some());
    let summary = reversal.bill_summary.as_ref().expect("should include voided bill summary");
    assert_eq!(summary.bill_type, "expense");
    assert_eq!(summary.description, "午饭");
    assert_eq!(summary.status, 1);

    // 3. 查询已归档账户的流水（bank）：2 条（opening + adjust 清零），流水链仍完整
    let mut bank_query = HashMap::new();
    bank_query.insert("accountId".to_string(), bank.id.to_string());
    let bank_res = list_account_flows(&dao, &bank_query).unwrap();
    assert!(bank_res.selected_account.as_ref().unwrap().archived);
    assert!(bank_res.chain_issues.is_empty());
    assert_eq!(bank_res.total, 2);

    // 4. 按 billId 追踪该账单引发的全部流水（入账 + 作废冲销）
    let mut bill_query = HashMap::new();
    bill_query.insert("billId".to_string(), bill.id.to_string());
    let traced = list_account_flows(&dao, &bill_query).unwrap();
    assert_eq!(traced.total, 2);

    // 5. 按类型筛选与分页
    let mut filter_query = HashMap::new();
    filter_query.insert("accountId".to_string(), cash.id.to_string());
    filter_query.insert("flowType".to_string(), "adjust".to_string());
    let filtered = list_account_flows(&dao, &filter_query).unwrap();
    assert_eq!(filtered.total, 1);
    assert_eq!(filtered.flows[0].amount, 25.0);

    let mut page_query = HashMap::new();
    page_query.insert("accountId".to_string(), cash.id.to_string());
    page_query.insert("page".to_string(), "2".to_string());
    page_query.insert("pageSize".to_string(), "2".to_string());
    let paged = list_account_flows(&dao, &page_query).unwrap();
    assert_eq!(paged.total, 4);
    assert_eq!(paged.flows.len(), 2);
    assert_eq!((paged.flows[0].seq, paged.flows[1].seq), (2, 1));

    // 6. 不存在的账户返回 NotFound
    let mut bad_query = HashMap::new();
    bad_query.insert("accountId".to_string(), "9999".to_string());
    assert!(matches!(
        list_account_flows(&dao, &bad_query),
        Err(AccountError::NotFound)
    ));
}
