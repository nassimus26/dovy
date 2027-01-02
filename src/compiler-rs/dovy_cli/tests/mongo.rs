// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The MongoDB driver (chapter 24.6) against real servers, when
//! `DOVY_MONGO_URL` names a replica set (`mongodb://127.0.0.1:27017/dovy`;
//! transactions and change streams need one) and `DOVY_MONGO_AUTH_URL` a
//! server with a user (`mongodb://user:secret@127.0.0.1:27018/dovy`):
//! SCRAM-SHA-256, inserts, finds, updates, deletes, unique indexes,
//! aggregation, cursors read in batches, transactions in a session, a
//! change stream, and the pool shared by fibers; and a `DocumentRepository`
//! with queries derived from its method names. Without them the tests
//! say so and pass; `src/packages/drivers/mongo/checks/mongo_bson.dovy` covers BSON.

use std::process::Command;

/// A project in a temporary directory that depends on the `mongo` driver of
/// `db-drivers` by path, with `program` as its `src/main.dovy`.
fn project(program: &str) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let driver =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/drivers/mongo").canonicalize().unwrap();
    let path = driver.display().to_string().replace('\\', "/");
    std::fs::write(
        tmp.path().join("dovy.toml"),
        format!(
            "[package]\nname = \"check\"\nversion = \"0.1.0\"\n\n[dependencies]\nmongo = {{ path = \"{path}\" }}\n"
        ),
    )
    .unwrap();
    std::fs::create_dir(tmp.path().join("src")).unwrap();
    std::fs::write(tmp.path().join("src/main.dovy"), program).unwrap();
    tmp
}

const PROGRAM: &str = r#"import mongo
import mongo.{Config, Client, Document, FindOptions, Pool}

value Todo(@Id id: String = "", title: String, done: Bool, score: f64? = null, tags: List<String> = [])

fun main(): Result<Unit, mongo.MongoError> {
    let auth = Client.connect(Config.url("AUTH_URL")?)?
    print("authenticated: ${((auth.command("admin", Document().with("connectionStatus", 1))?).at("authInfo.authenticatedUsers")) != null}")
    let wrong = Config.url("AUTH_URL")?
    match Client.connect(Config(wrong.host, wrong.port, wrong.user, "wrong")) {
        Ok(_)  -> print("unexpected")
        Err(e) -> print(e)
    }
    let client = Client.connect(Config.url("URL")?)?
    let todos = client.database("dovy_test").collection("todos")
    todos.drop()?
    let a = todos.insert(Todo(title = "milk", done = false, score = 1.5, tags = ["shop"]))?
    todos.insert(Todo(title = "bread", done = true))?
    todos.insertMany([Todo(title = "eggs", done = false, score = -0.375), Todo(title = "tea", done = false)])?
    print(a.show().byteCount)
    print(todos.count()?)
    let open = todos.find<Todo>(Document().with("done", false), FindOptions(sort = Document().with("title", 1)))?
    print(open.map { "${it.title} ${it.score} ${it.tags} ${it.id.byteCount}" })
    print(todos.updateOne(Document().with("title", "milk"), Document().with("\$set", Document().with("done", true)))?)
    print((todos.findOne<Todo>(Document().with("title", "milk"))?)?.done)
    print(todos.deleteMany(Document().with("done", true))?)
    todos.createIndex(Document().with("title", 1), unique = true)?
    match todos.insert(Todo(title = "tea", done = true)) {
        Ok(_)  -> print("unexpected")
        Err(e) -> print("duplicate: ${e.isDuplicateKey}")
    }
    let groups = todos.aggregate([
        Document.parse("{\"\$group\": {\"_id\": \"\$done\", \"n\": {\"\$sum\": 1}}}")?,
    ])?
    print(groups)
    let c = todos.cursor(options = FindOptions(batchSize = 1, sort = Document().with("title", 1)))?
    var titles: List<String> = []
    while true {
        let d = c.next()? ?? break
        titles.add(d.get("title")?.asString ?? "?")
    }
    print(titles)

    let session = client.startSession()?
    let r: Result<Unit, mongo.MongoError> = session.transaction { s ->
        s.database("dovy_test").collection("todos").insert(Todo(title = "in txn", done = false))?
        Err(mongo.MongoError(0, "", "rolled back"))
    }
    print(r)
    let committed: Result<Unit, mongo.MongoError> = session.transaction { s ->
        s.database("dovy_test").collection("todos").insert(Todo(title = "committed", done = false))?
        Ok(())
    }
    committed?
    session.close()
    print(todos.count()?)

    let stream = todos.watch()?
    let other = Client.connect(Config.url("URL")?)?
    other.database("dovy_test").collection("todos").insert(Document().with("title", "watched").with("done", false))?
    let change = stream.next()?
    print("${change.get("operationType")?.asString} ${change.at("fullDocument.title")?.asString}")
    stream.close()

    let pool = Pool(Config.url("URL")?, size = 2)
    pool.client().database("dovy_test").collection("hits").drop()?
    var tasks: List<Task<Result<Unit, mongo.MongoError>>> = []
    for f in 0..<5 {
        tasks.add(async {
            let col = pool.client().database("dovy_test").collection("hits")
            for n in 0..<3 {
                col.insert(Document().with("f", f).with("n", n))?
            }
            Ok(())
        })
    }
    for t in tasks {
        (await t)?
    }
    print("hits ${pool.client().database("dovy_test").collection("hits").count()?} open ${pool.open}")
    pool.close()
    client.database("dovy_test").drop()?
    return Ok(())
}
"#;

const EXPECTED: &str = "authenticated: true
Authentication failed. [18 AuthenticationFailed]
26
4
[eggs -0.375 [] 24, milk 1.5 [shop] 24, tea null [] 24]
UpdateResult(matched=1, modified=1, upsertedId=null)
true
2
duplicate: true
[{\"_id\":false,\"n\":2}]
[eggs, tea]
Err(rolled back)
3
insert watched
hits 15 open 2
";

#[test]
fn the_driver_talks_to_real_servers() {
    let (Ok(url), Ok(auth)) = (std::env::var("DOVY_MONGO_URL"), std::env::var("DOVY_MONGO_AUTH_URL")) else {
        eprintln!("DOVY_MONGO_URL or DOVY_MONGO_AUTH_URL is not set: no MongoDB server to test against");
        return;
    };
    let tmp = project(&PROGRAM.replace("AUTH_URL", &auth).replace("\"URL\"", &format!("\"{url}\"")));
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["run"])
        .current_dir(tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}{}", stdout, String::from_utf8_lossy(&out.stderr));
    assert_eq!(stdout, EXPECTED);
}

const REPOSITORY: &str = r#"import mongo.docs
import mongo.docs.{DocumentRepository, Changes}
import mongo

value Author(name: String, country: String)

@Document("articles")
value Article(@Id id: String = "", title: String, tags: List<String>, author: Author, views: Int, published: Bool = true)

@Repository
trait ArticleRepo : DocumentRepository<Article, String> {
    fun findByTagsContaining(tag: String): Result<List<Article>>
    fun findByAuthorNameOrderByViewsDesc(name: String): Result<List<Article>>
    fun findFirstByOrderByViewsDesc(): Result<Article?>
    fun findByViewsBetween(low: Int, high: Int): Result<List<Article>>
    fun findByTitleStartingWithIgnoreCase(prefix: String): Result<List<Article>>
    fun findByViewsGreaterThanOrAuthorCountry(views: Int, country: String): Result<List<Article>>
    fun getByTitle(title: String): Result<Article>
    fun countByPublishedTrue(): Result<Int>
    fun existsByAuthorCountry(country: String): Result<Bool>
    fun deleteByViewsLessThan(views: Int): Result<Int>
}

fun main(): Result<Unit> {
    let client = mongo.Client.connect(mongo.Config.url("URL")?)?
    let db = client.database("dovy_test")
    db.collection("articles").drop()?
    let repo: any ArticleRepo = ArticleRepoImpl(db)
    let a = repo.insert(Article(title = "Fibers", tags = ["dovy", "runtime"], author = Author("Ana", "PT"), views = 10))?
    print("key made: ${a.id.byteCount == 24}")
    repo.insertAll([
        Article(title = "Regions", tags = ["dovy"], author = Author("Bo", "SE"), views = 50),
        Article(title = "fiber pools", tags = ["runtime"], author = Author("Ana", "PT"), views = 5, published = false),
    ])?
    print("count ${repo.count()?}")
    print((repo.findByTagsContaining("dovy")?).map { it.title })
    print((repo.findByAuthorNameOrderByViewsDesc("Ana")?).map { it.title })
    print((repo.findFirstByOrderByViewsDesc()?)?.title ?? "none")
    print((repo.findByViewsBetween(5, 10)?).map { it.title })
    print((repo.findByTitleStartingWithIgnoreCase("FIB")?).map { it.title })
    print((repo.findByViewsGreaterThanOrAuthorCountry(40, "PT")?).map { it.title }.count)
    print((repo.getByTitle("Regions")?).author.name)
    match repo.getByTitle("Nothing") {
        Ok(_) -> print("unexpected")
        Err(e) -> print(e.message)
    }
    print("published ${repo.countByPublishedTrue()?}, from SE ${repo.existsByAuthorCountry("SE")?}, from US ${repo.existsByAuthorCountry("US")?}")
    print(repo.patch(a.id, Changes().increment("views", by = 5).push("tags", "fibers").set("author.country", "BR"))?)
    let b = repo.get(a.id)?
    print("${b.views} ${b.tags} ${b.author.country}")
    repo.update(Article(b.id, "Fibers, again", b.tags, b.author, b.views))?
    print((repo.find(a.id)?)?.title ?? "none")
    print((repo.findByExample(mongo.Document().with("title", "Regions"))?).count)
    print(repo.exists(a.id)?)
    print(repo.deleteByViewsLessThan(10)?)
    print(repo.delete(a.id)?)
    print("left ${(repo.all()?).map { it.title }}")
    return Ok(())
}
"#;

const REPOSITORY_EXPECTED: &str = "key made: true
count 3
[Fibers, Regions]
[Fibers, fiber pools]
Regions
[Fibers, fiber pools]
[Fibers, fiber pools]
3
Bo
no `Article` matches
published 2, from SE true, from US false
true
15 [dovy, runtime, fibers] BR
Fibers, again
1
true
1
true
left [Regions]
";

#[test]
fn document_repositories_run_on_a_real_server() {
    let Ok(url) = std::env::var("DOVY_MONGO_URL") else {
        eprintln!("DOVY_MONGO_URL is not set: no MongoDB server to test against");
        return;
    };
    let tmp = project(&REPOSITORY.replace("\"URL\"", &format!("\"{url}\"")));
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["run"])
        .current_dir(tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}{}", stdout, String::from_utf8_lossy(&out.stderr));
    assert_eq!(stdout, REPOSITORY_EXPECTED);
}
