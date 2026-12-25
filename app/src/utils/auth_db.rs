use lib_sql::{
    SqliteConnection,
    sources::Dao,
    traits::{CommInterface, Error, Table},
    utils::{Matcher, Operator, Search},
};

/// 封装一个数据库操作类，所有读写都限定在当前用户（user_id）的数据范围内
pub struct UserDao {
    user_id: i32,
    dao: Dao<SqliteConnection>,
}

impl UserDao {
    pub fn new(user_id: i32) -> Result<Self, Error> {
        if user_id <= 0 {
            return Err(Error::ArgError("Invalid user id".to_string()));
        }
        Ok(UserDao {
            user_id,
            dao: Dao::new()?,
        })
    }

    /// 使用指定的连接创建（测试中传入内存数据库）
    #[cfg(test)]
    pub fn with_dao(user_id: i32, dao: Dao<SqliteConnection>) -> Self {
        UserDao { user_id, dao }
    }

    /// 底层连接（测试中用于不限用户的校验）
    #[cfg(test)]
    pub fn inner(&self) -> &Dao<SqliteConnection> {
        &self.dao
    }

    pub fn user_id(&self) -> i32 {
        self.user_id
    }

    fn owner(&self) -> Matcher {
        let mut matcher = Matcher::new();
        matcher.and("user_id", Operator::Eq, self.user_id);
        matcher
    }

    // 返回当前用户对应的全部数据
    pub fn all<T: Table>(&self) -> Result<Vec<T>, Error> {
        self.search(&mut Search::new())
    }

    // 根据指定条件，返回当前用户对应的筛选数据（自动排除已软删除的数据）
    pub fn search<T: Table>(&self, search: &mut Search) -> Result<Vec<T>, Error> {
        search.matcher.and("user_id", Operator::Eq, self.user_id);
        if let Some(column) = T::soft_delete_column() {
            search.matcher.and(column, Operator::Eq, 0);
        }
        self.dao.list(search)
    }

    /// 根据指定条件返回当前用户对应的筛选数据（包含已软删除的记录，用于流水关联已作废账单等只读场景）
    pub fn search_including_deleted<T: Table>(&self, search: &mut Search) -> Result<Vec<T>, Error> {
        search.matcher.and("user_id", Operator::Eq, self.user_id);
        self.dao.list(search)
    }

    /// 按主键获取当前用户的一条数据，不存在或不属于当前用户时返回 None
    pub fn get<T: Table>(&self, id: i32) -> Result<Option<T>, Error> {
        let mut search = Search::new();
        search.matcher.and(T::id(), Operator::Eq, id);
        Ok(self.search::<T>(&mut search)?.into_iter().next())
    }

    /// 新增数据，返回新记录的自增 id
    pub fn add<T: Table>(&self, item: T) -> Result<i32, Error> {
        self.dao.add(item)?;
        Ok(self.dao.last_insert_id()? as i32)
    }

    /// 修改数据，仅当记录属于当前用户时生效，返回受影响行数
    pub fn set<T: Table>(&self, item: T) -> Result<usize, Error> {
        self.dao.set_where(item, &self.owner())
    }

    /// 删除数据，仅当记录属于当前用户时生效，返回受影响行数。
    /// 账单、账户、流水等账务数据不要物理删除
    pub fn delete<T: Table>(&self, item: T) -> Result<usize, Error> {
        self.dao.delete_where(item, &self.owner())
    }

    /// 在事务中执行：闭包返回 Ok 提交，返回 Err 回滚
    pub fn transaction<R, E, F>(&self, f: F) -> Result<R, E>
    where
        F: FnOnce() -> Result<R, E>,
        E: From<Error>,
    {
        self.dao.transaction(f)
    }
}
