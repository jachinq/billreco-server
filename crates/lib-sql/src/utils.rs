use serde::Deserialize;

use crate::traits::Error;
use std::fs;

pub use sqlite::Value;

/// 配置文件
#[derive(Debug, Deserialize, Clone)]
pub struct Config {
    pub datasource: String,
    pub webdir: Option<String>,
    /// JWT 签名密钥（可选，环境变量 BILLRECO_JWT_SECRET 优先）
    pub jwt_secret: Option<String>,
}

/// 读取指定路径的配置文件，配置文件使用 toml 进行解析
pub fn read_config(path: &str) -> Result<Config, Error> {
    let file = fs::read(path).map_err(|e| Error::ConfigError(format!("path={}, e={:?}", path, e)))?;
    toml::from_slice(&file).map_err(|e| Error::ConfigError(format!("parse config {:?}", e)))
}

/// 可绑定为 sql 参数的值
pub trait IntoValue {
    fn into_value(self) -> Value;
}

macro_rules! into_value_int {
    ($($t:ty),*) => {
        $(impl IntoValue for $t {
            fn into_value(self) -> Value {
                Value::Integer(self as i64)
            }
        })*
    };
}
into_value_int!(i8, i16, i32, i64, u8, u16, u32, isize);

impl IntoValue for f64 {
    fn into_value(self) -> Value {
        Value::Float(self)
    }
}
impl IntoValue for f32 {
    fn into_value(self) -> Value {
        Value::Float(self as f64)
    }
}
impl IntoValue for bool {
    fn into_value(self) -> Value {
        Value::Integer(self as i64)
    }
}
impl IntoValue for &str {
    fn into_value(self) -> Value {
        Value::String(self.to_string())
    }
}
impl IntoValue for String {
    fn into_value(self) -> Value {
        Value::String(self)
    }
}
impl IntoValue for &String {
    fn into_value(self) -> Value {
        Value::String(self.clone())
    }
}
impl IntoValue for Value {
    fn into_value(self) -> Value {
        self
    }
}
impl<T: IntoValue> IntoValue for Option<T> {
    fn into_value(self) -> Value {
        match self {
            Some(v) => v.into_value(),
            None => Value::Null,
        }
    }
}

/// 校验标识符（字段名），只允许字母、数字和下划线，防止通过字段名注入
fn assert_ident(key: &str) {
    assert!(
        !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
        "invalid sql identifier: {key:?}"
    );
}

/// sql 条件操作符，包含 不等于、等于、大于、大于等于、小于、小于等于、包含、不包含、模糊包含、模糊不包含、位运算等于、位运算不等于
#[derive(Debug, Clone, Copy)]
pub enum Operator {
    Ne,
    Eq,
    Ge,
    Gt,
    Le,
    Lt,
    In,
    NotIn,
    Land,
    LandNe,
    Like,
    NotLike,
}

impl Operator {
    fn as_sql(&self) -> &'static str {
        match self {
            Operator::Ne => "<>",
            Operator::Eq => "=",
            Operator::Ge => ">=",
            Operator::Gt => ">",
            Operator::Le => "<=",
            Operator::Lt => "<",
            Operator::In => "in",
            Operator::NotIn => "not in",
            Operator::Land => "=",
            Operator::LandNe => "<>",
            Operator::Like => "like",
            Operator::NotLike => "not like",
        }
    }
}

/// 一个已解析的条件片段：带 `?` 占位符的 sql 以及按顺序对应的参数
#[derive(Debug, Clone)]
struct Fragment {
    sql: String,
    params: Vec<Value>,
}

/// 转义 like 中的通配符，配合 `escape '\'` 使用
fn escape_like(value: &Value) -> String {
    let raw = match value {
        Value::String(s) => s.clone(),
        Value::Integer(i) => i.to_string(),
        Value::Float(f) => f.to_string(),
        _ => String::new(),
    };
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        if matches!(c, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn build_cond(key: &str, op: Operator, value: Value) -> Fragment {
    assert_ident(key);
    match op {
        Operator::In | Operator::NotIn => build_in(key, op, vec![value]),
        Operator::Land | Operator::LandNe => Fragment {
            sql: format!("({} & ? {} ?)", key, op.as_sql()),
            params: vec![value.clone(), value],
        },
        Operator::Like | Operator::NotLike => Fragment {
            sql: format!("({} {} ? escape '\\')", key, op.as_sql()),
            params: vec![Value::String(format!("%{}%", escape_like(&value)))],
        },
        _ => Fragment {
            sql: format!("({} {} ?)", key, op.as_sql()),
            params: vec![value],
        },
    }
}

fn build_in(key: &str, op: Operator, values: Vec<Value>) -> Fragment {
    assert_ident(key);
    if values.is_empty() {
        // 空集合：in () 永假，not in () 永真
        let sql = if matches!(op, Operator::NotIn) { "(1 = 1)" } else { "(1 = 0)" };
        return Fragment {
            sql: sql.to_string(),
            params: vec![],
        };
    }
    let holders = vec!["?"; values.len()].join(",");
    Fragment {
        sql: format!("({} {} ({}))", key, op.as_sql(), holders),
        params: values,
    }
}

/// 条件解析器，支持复杂条件的拼接，通过 and/or 方法来组合条件。所有值均通过参数绑定传递
#[derive(Debug, Default, Clone)]
pub struct Matcher {
    conds_and: Vec<Fragment>,
    conds_or: Vec<Fragment>,
}

impl Matcher {
    /// 实例化
    pub fn new() -> Self {
        Matcher::default()
    }

    /// 判断条件是否为空
    pub fn is_empty(&self) -> bool {
        self.conds_and.is_empty() && self.conds_or.is_empty()
    }

    /// 清空所有已设置的条件
    pub fn clear(&mut self) {
        self.conds_and.clear();
        self.conds_or.clear();
    }

    /// 拼接 and 条件
    /// # Examples
    /// ```
    /// use lib_sql::utils::Operator;
    /// use lib_sql::utils::Matcher;
    /// let mut matcher = Matcher::new();
    /// matcher.and("id", Operator::Eq, 1);
    /// matcher.and("name", Operator::Eq, "cat");
    /// ```
    pub fn and<V: IntoValue>(&mut self, key: &str, op: Operator, value: V) -> &mut Self {
        self.conds_and.push(build_cond(key, op, value.into_value()));
        self
    }

    /// 拼接 and in 条件
    /// # Examples
    /// ```
    /// use lib_sql::utils::Matcher;
    /// let mut matcher = Matcher::new();
    /// matcher.and_in("id", [1, 2, 3]);
    /// ```
    pub fn and_in<V: IntoValue>(&mut self, key: &str, values: impl IntoIterator<Item = V>) -> &mut Self {
        let values = values.into_iter().map(IntoValue::into_value).collect();
        self.conds_and.push(build_in(key, Operator::In, values));
        self
    }

    /// 拼接另一个 and 条件组
    /// # Examples
    /// ```
    /// use lib_sql::utils::{Matcher, Operator, Search};
    ///
    /// let mut matcher = Matcher::new();
    /// matcher.or("account_id", Operator::Eq, 1);
    /// matcher.or("target_account_id", Operator::Eq, 1);
    ///
    /// let mut search = Search::default();
    /// search.matcher.and("user_id", Operator::Eq, 1);
    /// search.matcher.and_matcher(matcher);
    /// ```
    /// 最终的 where 条件如下：
    /// where (user_id = ?) and ((account_id = ?) or (target_account_id = ?))
    pub fn and_matcher(&mut self, matcher: Self) -> &mut Self {
        if let Some(fragment) = matcher.parse() {
            self.conds_and.push(fragment);
        }
        self
    }

    /// 拼接 or 条件
    pub fn or<V: IntoValue>(&mut self, key: &str, op: Operator, value: V) -> &mut Self {
        self.conds_or.push(build_cond(key, op, value.into_value()));
        self
    }

    /// 拼接 or in 条件
    pub fn or_in<V: IntoValue>(&mut self, key: &str, values: impl IntoIterator<Item = V>) -> &mut Self {
        let values = values.into_iter().map(IntoValue::into_value).collect();
        self.conds_or.push(build_in(key, Operator::In, values));
        self
    }

    /// 拼接另一个 or 条件组
    pub fn or_matcher(&mut self, matcher: Self) -> &mut Self {
        if let Some(fragment) = matcher.parse() {
            self.conds_or.push(fragment);
        }
        self
    }

    fn join(list: &[Fragment], sep: &str) -> Fragment {
        Fragment {
            sql: list.iter().map(|f| f.sql.as_str()).collect::<Vec<_>>().join(sep),
            params: list.iter().flat_map(|f| f.params.iter().cloned()).collect(),
        }
    }

    /// 将条件最终解析为 sql 可用的条件（带占位符）及参数
    fn parse(&self) -> Option<Fragment> {
        if self.is_empty() {
            return None;
        }
        let and = Self::join(&self.conds_and, " and ");
        let or = Self::join(&self.conds_or, " or ");
        let fragment = match (self.conds_and.is_empty(), self.conds_or.is_empty()) {
            (false, false) => Fragment {
                sql: format!("(({}) and ({}))", and.sql, or.sql),
                params: and.params.into_iter().chain(or.params).collect(),
            },
            (false, true) => Fragment {
                sql: format!("({})", and.sql),
                params: and.params,
            },
            _ => Fragment {
                sql: format!("({})", or.sql),
                params: or.params,
            },
        };
        Some(fragment)
    }

    /// 解析出 where 条件（不含 where 关键字）及其参数
    pub(crate) fn to_sql(&self) -> Option<(String, Vec<Value>)> {
        self.parse().map(|f| (f.sql, f.params))
    }
}

/// 排序器，用于组合最终提供给 sql 使用的排序语句
#[derive(Debug, Default, Clone)]
pub struct Comparator {
    list: Vec<String>,
}

impl Comparator {
    pub fn new() -> Self {
        Default::default()
    }

    /// 判断排序是否为空
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// 添加排序
    /// # Examples
    /// ```
    /// use lib_sql::utils::Comparator;
    /// // sql: order by id desc,name asc;
    /// let mut comp = Comparator::new();
    /// comp.add("id", true);
    /// comp.add("name", false);
    /// ```
    pub fn add(&mut self, key: &str, desc: bool) {
        assert_ident(key);
        self.list
            .push(format!("{} {}", key, if desc { "desc" } else { "asc" }));
    }

    /// 在指定位置插入排序
    pub fn insert(&mut self, index: usize, key: &str, desc: bool) {
        assert_ident(key);
        self.list
            .insert(index, format!("{} {}", key, if desc { "desc" } else { "asc" }));
    }

    /// 清空排序字段
    pub fn clear(&mut self) {
        self.list.clear();
    }

    /// 解析出最终 sql 可用的排序语句，如：order by id desc,name asc;
    pub(crate) fn parse(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        format!(" order by {}", self.list.join(","))
    }
}

/// 查询条件
///
/// # Examples
/// 一个完整的查询条件如下
/// ```
/// use lib_sql::utils::Operator;
/// use lib_sql::utils::Search;
/// let mut search = Search::default();
/// search.matcher.and("id", Operator::Eq, 1); // 可选，条件，不提供查询条件则默认会查全表
/// search.sort.add("id", true); // 可选，排序
/// search.start = 0;  // 可选，分页
/// search.limit = 10; // 可选，一页拿 10 条数据
/// // 调用查询接口
/// // let list = dao.list(&mut search).unwrap();
/// // 获取查询的总数，只有指定了分页条件 start & limit 时，total 才会有值返回
/// let total = search.total;
/// ```
///
#[derive(Debug, Clone)]
pub struct Search {
    pub matcher: Matcher,
    pub fileds: String,
    pub group: String,
    pub start: isize,
    pub limit: isize,
    pub sort: Comparator,
    pub total: i64,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            matcher: Default::default(),
            fileds: "*".to_string(),
            group: Default::default(),
            start: -1,
            limit: -1,
            sort: Default::default(),
            total: Default::default(),
        }
    }
}

impl Search {
    pub fn new() -> Self {
        Default::default()
    }

    /// 判断是否提供了分页条件
    pub fn is_seach_total(&self) -> bool {
        self.start > -1 && self.limit > -1
    }

    /// 解析出最终 sql 可用的查询语句（带 `?` 占位符）及参数。如：
    /// select * from animals where (id > ?) group by name order by id desc limit 0,10
    pub fn build(&self, table: &str) -> (String, Vec<Value>) {
        let mut sql = format!("select {} from {}", self.fileds, table);
        let mut params = vec![];

        if let Some((cond, cond_params)) = self.matcher.to_sql() {
            sql.push_str(" where ");
            sql.push_str(&cond);
            params = cond_params;
        }

        if !self.group.is_empty() {
            sql.push_str(" group by ");
            sql.push_str(&self.group);
        }
        sql.push_str(&self.sort.parse());
        if self.is_seach_total() {
            sql.push_str(&format!(" limit {},{}", self.start, self.limit));
        }
        (sql, params)
    }
}
