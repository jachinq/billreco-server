use lib_json::object::JsonObject;
use lib_sql::{
    sources::Dao,
    traits::{CommInterface, Error, Table},
    utils::{Matcher, Operator, Search},
};

#[derive(Debug, Default, Clone, PartialEq)]
struct Note {
    id: i32,
    user_id: i32,
    title: String,
    tag: Option<i32>,
}

impl Table for Note {
    fn id() -> &'static str {
        "id"
    }
    fn id_auto_increase() -> bool {
        true
    }
    fn columns() -> Vec<&'static str> {
        vec!["id", "user_id", "title", "tag"]
    }
    fn id_value(&self) -> String {
        self.id.to_string()
    }
    fn table_name() -> &'static str {
        "notes"
    }
    fn from_json_object(v: &JsonObject) -> Result<Self, Error> {
        Ok(Note {
            id: v.get_i32("id").unwrap_or(0),
            user_id: v.get_i32("user_id").unwrap_or(0),
            title: v.get_str("title").unwrap_or("").to_string(),
            tag: v.get_i32("tag"),
        })
    }
    fn to_json_object(&self) -> Result<JsonObject, Error> {
        let mut obj = JsonObject::new();
        obj.set_i32("id", self.id);
        obj.set_i32("user_id", self.user_id);
        obj.set_str("title", &self.title);
        if let Some(tag) = self.tag {
            obj.set_i32("tag", tag);
        }
        Ok(obj)
    }
}

fn setup() -> Dao<lib_sql::SqliteConnection> {
    let dao = Dao::with_datasource(":memory:").unwrap();
    dao.create_table(
        "CREATE TABLE notes (id INTEGER PRIMARY KEY AUTOINCREMENT, user_id INTEGER NOT NULL, title TEXT NOT NULL, tag INTEGER)",
    )
    .unwrap();
    dao
}

fn note(user_id: i32, title: &str) -> Note {
    Note {
        id: 0,
        user_id,
        title: title.to_string(),
        tag: None,
    }
}

#[test]
fn text_with_quotes_round_trips_unchanged() {
    let dao = setup();
    let title = r#"Tom's "note"'); DROP TABLE notes; --"#;
    dao.add(note(1, title)).unwrap();

    let list: Vec<Note> = dao.list_all().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].title, title);
}

#[test]
fn injected_condition_value_cannot_widen_the_query() {
    let dao = setup();
    dao.add(note(1, "mine")).unwrap();
    dao.add(note(2, "theirs")).unwrap();

    let mut search = Search::new();
    search.matcher.and("title", Operator::Ge, "x' OR 1=1 --");
    search.matcher.and("user_id", Operator::Eq, 1);
    let list: Vec<Note> = dao.list(&mut search).unwrap();
    assert!(list.is_empty());
}

#[test]
fn like_treats_wildcards_in_the_keyword_literally() {
    let dao = setup();
    dao.add(note(1, "100% done")).unwrap();
    dao.add(note(1, "1000 items")).unwrap();

    let mut search = Search::new();
    search.matcher.and("title", Operator::Like, "100%");
    let list: Vec<Note> = dao.list(&mut search).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].title, "100% done");
}

#[test]
fn in_and_or_groups_combine_with_and() {
    let dao = setup();
    dao.add(note(1, "a")).unwrap();
    dao.add(note(1, "b")).unwrap();
    dao.add(note(2, "a")).unwrap();

    let mut search = Search::new();
    let mut titles = Matcher::new();
    titles.or("title", Operator::Eq, "a");
    titles.or("title", Operator::Eq, "zzz");
    search.matcher.and_matcher(titles);
    search.matcher.and_in("user_id", [1, 3]);
    let list: Vec<Note> = dao.list(&mut search).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].user_id, list[0].title.as_str()), (1, "a"));
}

#[test]
fn empty_in_list_matches_nothing() {
    let dao = setup();
    dao.add(note(1, "a")).unwrap();

    let mut search = Search::new();
    search.matcher.and_in::<i32>("id", []);
    let list: Vec<Note> = dao.list(&mut search).unwrap();
    assert!(list.is_empty());
}

#[test]
fn pagination_reports_total_across_pages() {
    let dao = setup();
    for i in 0..5 {
        dao.add(note(1, &format!("n{i}"))).unwrap();
    }
    let mut search = Search::new();
    search.sort.add("id", false);
    search.start = 2;
    search.limit = 2;
    let list: Vec<Note> = dao.list(&mut search).unwrap();
    assert_eq!(search.total, 5);
    assert_eq!(
        list.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(),
        vec!["n2", "n3"]
    );
}

#[test]
fn add_returns_new_id_via_last_insert_id() {
    let dao = setup();
    dao.add(note(1, "a")).unwrap();
    dao.add(note(1, "b")).unwrap();
    assert_eq!(dao.last_insert_id().unwrap(), 2);
}

#[test]
fn set_clears_optional_columns_that_are_none() {
    let dao = setup();
    let mut n = note(1, "a");
    n.tag = Some(7);
    dao.add(n).unwrap();

    let mut stored: Note = dao.list_all::<Note>().unwrap().remove(0);
    assert_eq!(stored.tag, Some(7));
    stored.tag = None;
    dao.set(stored).unwrap();
    assert_eq!(dao.list_all::<Note>().unwrap()[0].tag, None);
}

#[test]
fn set_where_and_delete_where_respect_extra_conditions() {
    let dao = setup();
    dao.add(note(1, "mine")).unwrap();
    let mut theirs: Note = dao.list_all::<Note>().unwrap().remove(0);

    let mut other_user = Matcher::new();
    other_user.and("user_id", Operator::Eq, 2);
    theirs.title = "hijacked".to_string();
    assert_eq!(dao.set_where(theirs.clone(), &other_user).unwrap(), 0);
    assert_eq!(dao.delete_where(theirs.clone(), &other_user).unwrap(), 0);
    assert_eq!(dao.list_all::<Note>().unwrap()[0].title, "mine");

    let mut owner = Matcher::new();
    owner.and("user_id", Operator::Eq, 1);
    assert_eq!(dao.delete_where(theirs, &owner).unwrap(), 1);
    assert!(dao.list_all::<Note>().unwrap().is_empty());
}

#[test]
fn transaction_rolls_back_on_error() {
    let dao = setup();
    let result: Result<(), Error> = dao.transaction(|| {
        dao.add(note(1, "a"))?;
        Err(Error::ArgError("boom".to_string()))
    });
    assert!(result.is_err());
    assert!(dao.list_all::<Note>().unwrap().is_empty());

    dao.transaction(|| dao.add(note(1, "b")).map(|_| ())).unwrap();
    assert_eq!(dao.list_all::<Note>().unwrap().len(), 1);
}
