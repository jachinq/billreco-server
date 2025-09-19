use lib_sql::{
    sources::Dao,
    traits::{CommInterface, Error, Table},
    utils::{Operator, Search},
};

// 封装一个数据库操作类，默认对操作带上用户id
pub struct UserDao {
    user_id: i32,
    dao: Dao<lib_sql::SqliteConnection>,
}

impl UserDao {
    pub fn new(user_id: i32) -> Result<Self, Error> {
        if user_id <= 0 {
            return Err(Error::ArgError("Invalid user id".to_string()));
        }

        let dao = match Dao::new() {
            Ok(dao) => dao,
            Err(e) => return Err(e),
        };
        Ok(UserDao { user_id, dao })
    }

    // 获取用户ID
    pub fn get_user_id(&self) -> i32 {
        self.user_id
    }

    // 返回当前用户对应的全部数据
    pub fn all<T: Table>(&self) -> Result<Vec<T>, Error> {
        self.list_with_key(&mut Search::new(), "user_id")
    }

    // 根据指定条件，返回当前用户对应的筛选数据
    pub fn search<T: Table>(&self, search: &mut Search) -> Result<Vec<T>, Error> {
        self.list_with_key(search, "user_id")
    }

    
    pub fn list_with_key<T: Table>(&self, search: &mut Search, user_key: &str) -> Result<Vec<T>, Error> {
        search.matcher.and(user_key, Operator::Eq, self.user_id);
        self.dao.list(search)
    }

    pub fn add<T: Table>(&self, item: T) -> Result<usize, Error> {
        self.dao.add(item)
    }
    pub fn set<T: Table>(&self, item: T) -> Result<usize, Error> {
        self.dao.set(item)
    }
    pub fn delete<T: Table>(&self, item: T) -> Result<usize, Error> {
        self.dao.delete(item)
    }
}
