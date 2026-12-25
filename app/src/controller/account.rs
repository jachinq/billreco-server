// 账户相关接口

use std::collections::{HashMap, HashSet};

use actix_web::{HttpResponse, Responder, web};
use lib_date::Calendar;
use serde::{Deserialize, Serialize};

use crate::{
    JsonResult,
    controller::{bad_request, bill::end_of_day, internal_error, not_found, parse_pagination},
    model::{Account, AccountFlow, Bill, Category, User},
    utils::{
        auth_db::UserDao,
        ledger::{FlowType, Posting, check_chain, post},
        money::{cents_to_yuan, yuan_to_cents},
    },
};
use lib_sql::{
    traits::Error,
    utils::{Matcher, Operator, Search},
};

// 创建账户请求结构体
#[derive(Debug, Deserialize)]
pub struct CreateAccountRequest {
    pub name: String,
    pub account_type: String, // bank, cash, credit, alipay, wechat, other
    pub balance: f64,
    pub color: String,
    pub description: Option<String>,
}

// 更新账户请求结构体
#[derive(Debug, Deserialize)]
pub struct UpdateAccountRequest {
    pub name: Option<String>,
    pub account_type: Option<String>,
    pub balance: Option<f64>,
    pub color: Option<String>,
    pub description: Option<String>,
}

// 账户响应结构体
#[derive(Debug, Serialize, Clone)]
pub struct AccountResponse {
    pub id: i32,
    pub name: String,
    pub account_type: String,
    pub balance: f64,
    pub color: String,
    pub description: String,
    pub created_at: String,
    pub updated_at: String,
}

// 账户余额响应结构体
#[derive(Debug, Serialize)]
pub struct BalanceResponse {
    pub balance: f64,
}

// 总资产响应结构体
#[derive(Debug, Serialize)]
pub struct AssetsResponse {
    pub total: f64,
    pub accounts: Vec<AccountResponse>,
}

// 流水审查页用的账户信息（含已归档状态）
#[derive(Debug, Serialize, Clone)]
pub struct FlowAccountInfo {
    pub id: i32,
    pub name: String,
    pub account_type: String,
    pub balance: f64,
    pub color: String,
    pub description: String,
    pub archived: bool,
}

impl From<&Account> for FlowAccountInfo {
    fn from(account: &Account) -> Self {
        FlowAccountInfo {
            id: account.id,
            name: account.name.clone(),
            account_type: account.account_type.clone(),
            balance: cents_to_yuan(account.balance_cents),
            color: account.color.clone(),
            description: account.description.clone(),
            archived: account.archived != 0,
        }
    }
}

// 流水关联的账单摘要（兼容已作废账单）
#[derive(Debug, Serialize, Clone)]
pub struct AccountFlowBillSummary {
    pub bill_type: String,
    pub category_name: Option<String>,
    pub description: String,
    /// 0 正常，1 已作废
    pub status: i32,
}

// 单条账户流水响应结构体
#[derive(Debug, Serialize, Clone)]
pub struct AccountFlowResponse {
    pub id: i32,
    pub account_id: i32,
    pub account_name: String,
    pub account_archived: bool,
    pub seq: i64,
    pub flow_type: String,
    pub amount: f64,
    pub balance_before: f64,
    pub balance_after: f64,
    pub bill_id: Option<i32>,
    pub bill_summary: Option<AccountFlowBillSummary>,
    pub reversal_of: Option<i32>,
    pub biz_date: String,
    pub source: String,
    pub remark: String,
    pub created_at: String,
}

// 账户流水审查响应结构体
#[derive(Debug, Serialize)]
pub struct AccountFlowsResponse {
    /// 指定账户筛选时返回该账户信息，全账户查询时为 None
    pub selected_account: Option<FlowAccountInfo>,
    /// 指定账户筛选时的流水链完整性校验问题（为空表示一致）
    pub chain_issues: Vec<String>,
    /// 当前用户的全部账户（含已归档），供筛选下拉框展示
    pub accounts: Vec<FlowAccountInfo>,
    pub flows: Vec<AccountFlowResponse>,
    pub total: i64,
}

impl From<Account> for AccountResponse {
    fn from(account: Account) -> Self {
        AccountResponse {
            id: account.id,
            name: account.name,
            account_type: account.account_type,
            balance: cents_to_yuan(account.balance_cents),
            color: account.color,
            description: account.description,
            created_at: Calendar::from_timestamp(account.created_at as i64).format_datetime(),
            updated_at: Calendar::from_timestamp(account.updated_at as i64).format_datetime(),
        }
    }
}

/// 账户写操作中的错误
#[derive(Debug)]
pub(crate) enum AccountError {
    Invalid(String),
    NotFound,
    Db(Error),
}

impl From<Error> for AccountError {
    fn from(e: Error) -> Self {
        AccountError::Db(e)
    }
}

impl AccountError {
    fn into_response(self, context: &str) -> HttpResponse {
        match self {
            AccountError::Invalid(msg) => bad_request(&msg),
            AccountError::NotFound => not_found("Account not found"),
            AccountError::Db(e) => internal_error(context, e),
        }
    }
}

fn parse_balance(balance: f64) -> Result<i64, AccountError> {
    yuan_to_cents(balance).map_err(|_| AccountError::Invalid("Invalid balance".to_string()))
}

/// 创建账户：先以 0 余额建户，再通过一条期初流水写入初始余额
pub(crate) fn create_account(dao: &UserDao, req: &CreateAccountRequest) -> Result<Account, AccountError> {
    if req.name.trim().is_empty() {
        return Err(AccountError::Invalid("Account name is required".to_string()));
    }
    let opening = parse_balance(req.balance)?;
    dao.transaction(|| {
        let now = Calendar::now();
        let mut account = Account {
            id: 0,
            user_id: dao.user_id(),
            name: req.name.trim().to_string(),
            account_type: req.account_type.clone(),
            balance_cents: 0,
            color: req.color.clone(),
            description: req.description.clone().unwrap_or_default(),
            archived: 0,
            created_at: now.timestamp() as i32,
            updated_at: now.timestamp() as i32,
        };
        account.id = dao.add(account.clone())?;
        post(dao, &mut account, &Posting::manual(FlowType::Opening, opening, "开户期初余额"))?;
        Ok(account)
    })
}

/// 修改账户：余额变化时不直接覆盖，而是按差额记一条「余额调整」流水
pub(crate) fn update_account(
    dao: &UserDao,
    account_id: i32,
    req: &UpdateAccountRequest,
) -> Result<Account, AccountError> {
    if req.name.as_ref().is_some_and(|n| n.trim().is_empty()) {
        return Err(AccountError::Invalid("Account name cannot be empty".to_string()));
    }
    let target_balance = req.balance.map(parse_balance).transpose()?;
    dao.transaction(|| {
        let mut account = dao.get::<Account>(account_id)?.ok_or(AccountError::NotFound)?;
        if let Some(name) = &req.name {
            account.name = name.trim().to_string();
        }
        if let Some(account_type) = &req.account_type {
            account.account_type = account_type.clone();
        }
        if let Some(color) = &req.color {
            account.color = color.clone();
        }
        if let Some(description) = &req.description {
            account.description = description.clone();
        }
        account.updated_at = Calendar::now().timestamp() as i32;

        let delta = target_balance.map_or(0, |b| b - account.balance_cents);
        if delta == 0 {
            dao.set(account.clone())?;
        } else {
            // post 会连同上面的字段修改一起保存账户
            post(dao, &mut account, &Posting::manual(FlowType::Adjust, delta, "编辑账户调整余额"))?;
        }
        Ok(account)
    })
}

/// 删除（归档）账户：仍有有效账单时拒绝；账户及其流水保留，只是不再展示和使用。
/// 检查与归档放在同一事务中，防止并发创建账单
pub(crate) fn archive_account(dao: &UserDao, account_id: i32) -> Result<(), AccountError> {
    dao.transaction(|| {
        let mut account = dao.get::<Account>(account_id)?.ok_or(AccountError::NotFound)?;
        let mut search = Search::new();
        let mut related = Matcher::new();
        related.or("account_id", Operator::Eq, account.id);
        related.or("target_account_id", Operator::Eq, account.id);
        search.matcher.and_matcher(related);
        search.start = 0;
        search.limit = 1;
        dao.search::<Bill>(&mut search)?;
        if search.total > 0 {
            return Err(AccountError::Invalid(format!(
                "该账户仍有 {} 条关联账单，请先删除或转移这些账单",
                search.total
            )));
        }
        account.archived = 1;
        account.updated_at = Calendar::now().timestamp() as i32;
        // 归档后账户不再计入总资产，剩余余额记一条清零流水，避免资产无痕消失
        if account.balance_cents != 0 {
            let delta = -account.balance_cents;
            post(dao, &mut account, &Posting::manual(FlowType::Adjust, delta, "账户归档清零"))?;
        } else {
            dao.set(account)?;
        }
        Ok(())
    })
}

fn open_dao(user: &User) -> Result<UserDao, HttpResponse> {
    UserDao::new(user.id).map_err(|e| internal_error("Database error", e))
}

/// 获取当前用户的指定账户
fn load_account(dao: &UserDao, account_id: i32) -> Result<Account, HttpResponse> {
    match dao.get::<Account>(account_id) {
        Ok(Some(account)) => Ok(account),
        Ok(None) => Err(not_found("Account not found")),
        Err(e) => Err(internal_error("Database error", e)),
    }
}

// 2.1 获取账户列表
pub async fn handle_list_accounts(user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match dao.all::<Account>() {
        Ok(accounts) => HttpResponse::Ok().json(JsonResult::success(
            accounts
                .into_iter()
                .map(AccountResponse::from)
                .collect::<Vec<_>>(),
        )),
        Err(e) => internal_error("Database error", e),
    }
}

// 2.2 获取账户详情
pub async fn handle_get_account(path: web::Path<i32>, user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match load_account(&dao, path.into_inner()) {
        Ok(account) => HttpResponse::Ok().json(JsonResult::success(AccountResponse::from(account))),
        Err(resp) => resp,
    }
}

// 2.3 创建账户
pub async fn handle_create_account(
    req: web::Json<CreateAccountRequest>,
    user: User,
) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match create_account(&dao, &req) {
        Ok(account) => HttpResponse::Ok().json(JsonResult::success(AccountResponse::from(account))),
        Err(e) => e.into_response("Failed to create account"),
    }
}

// 2.4 更新账户
pub async fn handle_update_account(
    path: web::Path<i32>,
    req: web::Json<UpdateAccountRequest>,
    user: User,
) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match update_account(&dao, path.into_inner(), &req) {
        Ok(account) => HttpResponse::Ok().json(JsonResult::success(AccountResponse::from(account))),
        Err(e) => e.into_response("Failed to update account"),
    }
}

// 2.5 删除账户（归档）
pub async fn handle_delete_account(path: web::Path<i32>, user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match archive_account(&dao, path.into_inner()) {
        Ok(()) => HttpResponse::Ok().json(JsonResult::<()>::default()),
        Err(e) => e.into_response("Failed to delete account"),
    }
}

// 2.6 获取账户余额
pub async fn handle_get_account_balance(path: web::Path<i32>, user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match load_account(&dao, path.into_inner()) {
        Ok(account) => HttpResponse::Ok().json(JsonResult::success(BalanceResponse {
            balance: cents_to_yuan(account.balance_cents),
        })),
        Err(resp) => resp,
    }
}

// 2.7 获取所有账户总资产
pub async fn handle_get_total_assets(user: User) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match dao.all::<Account>() {
        Ok(accounts) => {
            let total = cents_to_yuan(accounts.iter().map(|a| a.balance_cents).sum());
            let accounts = accounts.into_iter().map(AccountResponse::from).collect();
            HttpResponse::Ok().json(JsonResult::success(AssetsResponse { total, accounts }))
        }
        Err(e) => internal_error("Database error", e),
    }
}

/// 查询账户流水（支持单账户或全账户、含已归档账户；单账户时按 seq 倒序并附带流水链校验）
pub(crate) fn list_account_flows(
    dao: &UserDao,
    query: &HashMap<String, String>,
) -> Result<AccountFlowsResponse, AccountError> {
    // 加载当前用户全部账户（含已归档），用于名称映射和筛选器
    let mut acc_search = Search::new();
    acc_search.sort.add("archived", false);
    acc_search.sort.add("id", false);
    let all_accounts: Vec<Account> = dao.search_including_deleted(&mut acc_search)?;
    let account_map: HashMap<i32, &Account> = all_accounts.iter().map(|a| (a.id, a)).collect();

    let requested_account_id = query
        .get("accountId")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && *s != "all")
        .map(|s| {
            s.parse::<i32>()
                .map_err(|_| AccountError::Invalid("Invalid accountId".to_string()))
        })
        .transpose()?;

    let selected_account_model = match requested_account_id {
        Some(aid) => Some(
            *account_map
                .get(&aid)
                .ok_or(AccountError::NotFound)?,
        ),
        None => None,
    };

    let mut search = Search::new();
    if let Some(account) = selected_account_model {
        search.matcher.and("account_id", Operator::Eq, account.id);
    }
    if let Some(flow_type) = query
        .get("flowType")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && *s != "all")
    {
        search.matcher.and("flow_type", Operator::Eq, flow_type);
    }
    if let Some(source) = query
        .get("source")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && *s != "all")
    {
        search.matcher.and("source", Operator::Eq, source);
    }
    if let Some(bill_id_str) = query
        .get("billId")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        let bill_id = bill_id_str
            .parse::<i32>()
            .map_err(|_| AccountError::Invalid("Invalid billId".to_string()))?;
        search.matcher.and("bill_id", Operator::Eq, bill_id);
    }
    if let Some(start_date) = query
        .get("startDate")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        search.matcher.and("biz_date", Operator::Ge, start_date);
    }
    if let Some(end_date) = query
        .get("endDate")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        search
            .matcher
            .and("biz_date", Operator::Le, end_of_day(end_date));
    }
    if let Some(keyword) = query
        .get("keyword")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        search.matcher.and("remark", Operator::Like, keyword);
    }

    let (page, page_size) = parse_pagination(query, 20, 200);
    search.start = ((page - 1) * page_size) as isize;
    search.limit = page_size as isize;
    // 单账户按 seq 倒序保证余额链严格首尾相连；全账户按记账写入顺序 id 倒序
    if selected_account_model.is_some() {
        search.sort.add("seq", true);
    } else {
        search.sort.add("id", true);
    }

    let flows = dao.search::<AccountFlow>(&mut search)?;
    let total = if search.is_seach_total() {
        search.total
    } else {
        flows.len() as i64
    };

    // 单账户模式下校验该账户整条流水链的连续性与余额一致性
    let chain_issues = if let Some(account) = selected_account_model {
        let mut chain_search = Search::new();
        chain_search.matcher.and("account_id", Operator::Eq, account.id);
        chain_search.sort.add("seq", false);
        let all_own_flows: Vec<AccountFlow> = dao.search(&mut chain_search)?;
        check_chain(account, &all_own_flows)
    } else {
        vec![]
    };

    // 批量加载关联账单（含已作废账单）及分类名称，避免 N+1 查询
    let bill_ids: Vec<i32> = flows
        .iter()
        .filter_map(|f| f.bill_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    let mut bill_map: HashMap<i32, Bill> = HashMap::new();
    let mut category_map: HashMap<i32, String> = HashMap::new();
    if !bill_ids.is_empty() {
        let mut bill_search = Search::new();
        bill_search.matcher.and_in("id", bill_ids);
        for bill in dao.search_including_deleted::<Bill>(&mut bill_search)? {
            bill_map.insert(bill.id, bill);
        }
        for category in dao.all::<Category>()? {
            category_map.insert(category.id, category.name);
        }
    }

    let flow_responses = flows
        .into_iter()
        .map(|flow| {
            let acc = account_map.get(&flow.account_id).copied();
            let bill_summary = flow.bill_id.and_then(|bid| {
                bill_map.get(&bid).map(|b| AccountFlowBillSummary {
                    bill_type: b.bill_type.clone(),
                    category_name: b
                        .category_id
                        .and_then(|cid| category_map.get(&cid).cloned()),
                    description: b.description.clone(),
                    status: b.status,
                })
            });
            AccountFlowResponse {
                id: flow.id,
                account_id: flow.account_id,
                account_name: acc
                    .map(|a| a.name.clone())
                    .unwrap_or_else(|| format!("账户#{}", flow.account_id)),
                account_archived: acc.is_some_and(|a| a.archived != 0),
                seq: flow.seq,
                flow_type: flow.flow_type,
                amount: cents_to_yuan(flow.amount_cents),
                balance_before: cents_to_yuan(flow.balance_before_cents),
                balance_after: cents_to_yuan(flow.balance_after_cents),
                bill_id: flow.bill_id,
                bill_summary,
                reversal_of: flow.reversal_of,
                biz_date: flow.biz_date,
                source: flow.source,
                remark: flow.remark,
                created_at: Calendar::from_timestamp(flow.created_at).format_datetime(),
            }
        })
        .collect();

    Ok(AccountFlowsResponse {
        selected_account: selected_account_model.map(FlowAccountInfo::from),
        chain_issues,
        accounts: all_accounts.iter().map(FlowAccountInfo::from).collect(),
        flows: flow_responses,
        total,
    })
}

// 2.8 获取账户流水列表（支持单账户或全账户）
pub async fn handle_list_account_flows(
    query: web::Query<HashMap<String, String>>,
    user: User,
) -> impl Responder {
    let dao = match open_dao(&user) {
        Ok(dao) => dao,
        Err(resp) => return resp,
    };
    match list_account_flows(&dao, &query) {
        Ok(res) => HttpResponse::Ok().json(JsonResult::success(res)),
        Err(e) => e.into_response("Failed to list account flows"),
    }
}
