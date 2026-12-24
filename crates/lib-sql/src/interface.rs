use crate::sources::Dao;

use crate::traits::{CommInterface, Error, Table};
use crate::utils::{Matcher, Search, Value};
use lib_json::object::JsonObject;
use lib_json::types::Type;
use sqlite::{Connection, State, Statement};

/// 将 json 类型转换为 sqlite 绑定参数
fn type_to_value(v: &Type) -> Value {
    match v {
        Type::String(s) => Value::String(s.clone()),
        Type::I8(i) => Value::Integer(*i as i64),
        Type::I16(i) => Value::Integer(*i as i64),
        Type::I32(i) => Value::Integer(*i as i64),
        Type::I64(i) => Value::Integer(*i),
        Type::I128(i) => Value::Integer(*i as i64),
        Type::ISIZE(i) => Value::Integer(*i as i64),
        Type::U8(i) => Value::Integer(*i as i64),
        Type::U16(i) => Value::Integer(*i as i64),
        Type::U32(i) => Value::Integer(*i as i64),
        Type::U64(i) => Value::Integer(*i as i64),
        Type::U128(i) => Value::Integer(*i as i64),
        Type::USIZE(i) => Value::Integer(*i as i64),
        Type::F32(f) => Value::Float(*f as f64),
        Type::F64(f) => Value::Float(*f),
        Type::Boolean(b) => Value::Integer(*b as i64),
        Type::JsonObject(o) => Value::String(o.to_json()),
        Type::JsonList(l) => Value::String(l.to_json()),
        Type::Null => Value::Null,
    }
}

/// 主键值：能解析为整数时按整数绑定
fn id_to_value(id: String) -> Value {
    match id.parse::<i64>() {
        Ok(i) => Value::Integer(i),
        Err(_) => Value::String(id),
    }
}

fn sql_err(sql: &str, e: impl std::fmt::Display) -> Error {
    Error::SqlError(format!("{};{}", sql, e))
}

impl Dao<Connection> {
    /// 预编译并绑定参数
    fn prepare_bound(&self, sql: &str, params: &[Value]) -> Result<Statement<'_>, Error> {
        let mut statement = self.connect.prepare(sql).map_err(|e| sql_err(sql, e))?;
        for (i, v) in params.iter().enumerate() {
            statement.bind((i + 1, v)).map_err(|e| sql_err(sql, e))?;
        }
        Ok(statement)
    }

    /// 执行一条不返回行的语句，返回受影响的行数
    fn execute_bound(&self, sql: &str, params: &[Value]) -> Result<usize, Error> {
        let mut statement = self.prepare_bound(sql, params)?;
        while let State::Row = statement.next().map_err(|e| sql_err(sql, e))? {}
        Ok(self.connect.change_count())
    }

    fn update_sql<T: Table>(entity: &T, extra: Option<&Matcher>) -> Result<(String, Vec<Value>), Error> {
        let object = entity.to_json_object()?;
        let mut sets = vec![];
        let mut params = vec![];
        for column in T::columns() {
            if column == T::id() {
                continue;
            }
            sets.push(format!("`{}`=?", column));
            // 结构体中为 None 的可选字段不会写入 JsonObject，更新时需要置为 NULL
            params.push(object.get_data(column).map(type_to_value).unwrap_or(Value::Null));
        }
        let mut sql = format!(
            "update {} set {} where {}=?",
            T::table_name(),
            sets.join(","),
            T::id()
        );
        params.push(id_to_value(entity.id_value()));
        if let Some((cond, cond_params)) = extra.and_then(|m| m.to_sql()) {
            sql.push_str(" and ");
            sql.push_str(&cond);
            params.extend(cond_params);
        }
        Ok((sql, params))
    }

    fn delete_sql<T: Table>(entity: &T, extra: Option<&Matcher>) -> (String, Vec<Value>) {
        let mut sql = format!("delete from {} where {}=?", T::table_name(), T::id());
        let mut params = vec![id_to_value(entity.id_value())];
        if let Some((cond, cond_params)) = extra.and_then(|m| m.to_sql()) {
            sql.push_str(" and ");
            sql.push_str(&cond);
            params.extend(cond_params);
        }
        (sql, params)
    }

    /// 修改数据，额外要求满足 matcher 条件（如 user_id），返回受影响行数
    pub fn set_where<T: Table>(&self, entity: T, matcher: &Matcher) -> Result<usize, Error> {
        let (sql, params) = Self::update_sql(&entity, Some(matcher))?;
        self.execute_bound(&sql, &params)
    }

    /// 删除数据，额外要求满足 matcher 条件（如 user_id），返回受影响行数
    pub fn delete_where<T: Table>(&self, entity: T, matcher: &Matcher) -> Result<usize, Error> {
        let (sql, params) = Self::delete_sql(&entity, Some(matcher));
        self.execute_bound(&sql, &params)
    }

    /// 获取当前连接最后一次插入的自增 id
    pub fn last_insert_id(&self) -> Result<i64, Error> {
        let sql = "select last_insert_rowid() as id";
        let mut statement = self.prepare_bound(sql, &[])?;
        match statement.next().map_err(|e| sql_err(sql, e))? {
            State::Row => statement.read::<i64, _>("id").map_err(|e| sql_err(sql, e)),
            State::Done => Err(Error::SqlError("last_insert_rowid returned no row".to_string())),
        }
    }

    /// 在事务中执行闭包：闭包返回 Ok 则提交，返回 Err 则回滚
    pub fn transaction<T, E, F>(&self, f: F) -> Result<T, E>
    where
        F: FnOnce() -> Result<T, E>,
        E: From<Error>,
    {
        self.connect
            .execute("BEGIN IMMEDIATE")
            .map_err(|e| Error::SqlError(format!("begin transaction: {}", e)))?;
        match f() {
            Ok(v) => {
                if let Err(e) = self.connect.execute("COMMIT") {
                    let _ = self.connect.execute("ROLLBACK");
                    return Err(Error::SqlError(format!("commit transaction: {}", e)).into());
                }
                Ok(v)
            }
            Err(e) => {
                let _ = self.connect.execute("ROLLBACK");
                Err(e)
            }
        }
    }

    /// 执行建表等 DDL 语句（仅限内部固定 sql，不可拼接外部输入）
    pub fn create_table(&self, sql: &str) -> Result<(), Error> {
        self.execute(sql)
    }

    /// 执行不带参数的任意 sql（DDL / 数据迁移等，仅限内部固定 sql，不可拼接外部输入）
    pub fn execute(&self, sql: &str) -> Result<(), Error> {
        self.connect
            .execute(sql)
            .map_err(|e| Error::SqlError(e.to_string()))
    }
}

// 为 sqlite 实现通用接口
impl CommInterface for Dao<Connection> {
    fn list<T: Table>(&self, search: &mut Search) -> Result<Vec<T>, Error> {
        let table_name = T::table_name();

        // 查询总数
        if search.is_seach_total() {
            let mut count = search.clone();
            count.start = -1;
            count.limit = -1;
            count.sort.clear();
            count.fileds = "count(*) as cnt".to_string();
            let (sql, params) = count.build(table_name);
            let mut statement = self.prepare_bound(&sql, &params)?;
            if let State::Row = statement.next().map_err(|e| sql_err(&sql, e))? {
                search.total = statement.read::<i64, _>("cnt").map_err(|e| sql_err(&sql, e))?;
            }
        }

        // 查列表数据
        let (sql, params) = search.build(table_name);
        let mut statement = self.prepare_bound(&sql, &params)?;
        read_sqlite_row(&mut statement)
    }

    fn list_all<T: Table>(&self) -> Result<Vec<T>, Error> {
        let sql = format!("SELECT * FROM {}", T::table_name());
        let mut statement = self.prepare_bound(&sql, &[])?;
        read_sqlite_row(&mut statement)
    }

    fn set<T: Table>(&self, entity: T) -> Result<usize, Error> {
        let (sql, params) = Self::update_sql(&entity, None)?;
        self.execute_bound(&sql, &params)
    }

    fn delete<T: Table>(&self, entity: T) -> Result<usize, Error> {
        let (sql, params) = Self::delete_sql(&entity, None);
        self.execute_bound(&sql, &params)
    }

    fn add<T: Table>(&self, entity: T) -> Result<usize, Error> {
        let object = entity.to_json_object()?;
        let mut columns = vec![];
        let mut params = vec![];
        for column in T::columns() {
            if column == T::id() && T::id_auto_increase() {
                // 需要自增的id字段不处理
                continue;
            }
            if let Some(v) = object.get_data(column) {
                columns.push(format!("`{}`", column));
                params.push(type_to_value(v));
            }
        }

        if columns.is_empty() {
            return Ok(0);
        }
        let sql = format!(
            "insert into {} ({}) values ({})",
            T::table_name(),
            columns.join(","),
            vec!["?"; params.len()].join(",")
        );
        self.execute_bound(&sql, &params)
    }
}

// 读取行数据，转换为目标类型的数组返回
fn read_sqlite_row<T: Table>(statement: &mut Statement<'_>) -> Result<Vec<T>, Error> {
    let mut list = vec![];
    let read_err = |e: sqlite::Error| Error::SqlError(format!("read row: {}", e));
    while let State::Row = statement.next().map_err(read_err)? {
        let mut param = JsonObject::new();
        for index in 0..statement.column_count() {
            let key = statement.column_name(index).map_err(read_err)?.to_string();
            match statement.column_type(index).map_err(read_err)? {
                sqlite::Type::Float => param.set_f64(&key, statement.read::<f64, _>(index).map_err(read_err)?),
                sqlite::Type::Integer => param.set_i64(&key, statement.read::<i64, _>(index).map_err(read_err)?),
                sqlite::Type::String => {
                    let value = statement.read::<String, _>(index).map_err(read_err)?;
                    param.set_str(&key, &value)
                }
                _ => param.set_null(&key),
            };
        }
        list.push(T::from_json_object(&param)?);
    }
    Ok(list)
}
