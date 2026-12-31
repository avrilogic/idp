//! Two processes of idp on one database, as after a second one was started:
//! what happens once is told once, and if the one that sends dies, the other
//! goes on (docu/mail.md). A command is a process as well, and a short one.

use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, Command};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

/// The test database of compose.yml.
const DATABASE: &str = "postgres://idp:idp@127.0.0.1:5440/idp_test?sslmode=disable";
const HOST: &str = "id.example.test";
/// A process looks for what is due at once; so long it has time for more.
const A_WHILE: Duration = Duration::from_secs(3);

/// A mail server that writes down whom it got a mail for, and its Message-ID.
struct Post {
    addr: String,
    mails: Arc<Mutex<Vec<(String, String)>>>,
}

impl Post {
    /// One that takes a mail and says after `pause` that it has it.
    async fn open(pause: Duration) -> Post {
        let door = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = door.local_addr().unwrap().to_string();
        let mails = Arc::new(Mutex::default());
        let all = mails.clone();
        tokio::spawn(async move {
            while let Ok((line, _)) = door.accept().await {
                tokio::spawn(talk(line, all.clone(), pause));
            }
        });
        Post { addr, mails }
    }

    fn got(&self) -> Vec<(String, String)> {
        self.mails.lock().unwrap().clone()
    }

    async fn wait_for(&self, n: usize) -> Vec<(String, String)> {
        let there = async {
            while self.got().len() < n {
                sleep(Duration::from_millis(50)).await;
            }
        };
        let in_time = timeout(Duration::from_secs(20), there).await;
        in_time.unwrap_or_else(|_| panic!("{n} mails should be there, not {:?}", self.got()));
        self.got()
    }
}

async fn talk(line: TcpStream, mails: Arc<Mutex<Vec<(String, String)>>>, pause: Duration) {
    let (ear, mut mouth) = line.into_split();
    let mut lines = BufReader::new(ear).lines();
    mouth.write_all(b"220 test\r\n").await.unwrap();
    let mut to = String::new();
    while let Ok(Some(said)) = lines.next_line().await {
        let answer: &[u8] = match said.split([' ', ':']).next().unwrap() {
            "EHLO" => b"250 test\r\n",
            "RCPT" => {
                to = said.split(['<', '>']).nth(1).unwrap().to_owned();
                b"250 ok\r\n"
            }
            "DATA" => {
                mouth.write_all(b"354 go on\r\n").await.unwrap();
                let mut id = String::new();
                while let Ok(Some(said)) = lines.next_line().await {
                    if let Some(found) = said.strip_prefix("Message-ID: ") {
                        found.clone_into(&mut id);
                    }
                    if said == "." {
                        break;
                    }
                }
                mails.lock().unwrap().push((to.clone(), id));
                sleep(pause).await;
                b"250 ok\r\n"
            }
            _ => b"250 ok\r\n",
        };
        if mouth.write_all(answer).await.is_err() {
            break;
        }
    }
}

/// idp as others run it, on a schema of its own.
struct Installation {
    url: String,
    schema: String,
    keys: std::path::PathBuf,
}

impl Installation {
    fn idp(&self, post: &Post) -> Command {
        let mut idp = Command::new(env!("CARGO_BIN_EXE_idp"));
        let sep = if self.url.contains('?') { '&' } else { '?' };
        let url = format!("{}{sep}options[search_path]={}", self.url, self.schema);
        idp.env("IDP_DATABASE_URL", url)
            .env("IDP_SEALING_KEY_FILE", &self.keys)
            .env("IDP_PLAIN_HTTP", "true")
            .env("IDP_SMTP_HOST", &post.addr)
            .env("IDP_SMTP_PLAIN", "true")
            .env("IDP_MAIL_FROM", "Idp <idp@example.test>")
            .stdin(Stdio::null())
            .kill_on_drop(true);
        idp
    }

    async fn command(&self, post: &Post, words: &[&str]) {
        let done = self.idp(post).args(words).output().await.unwrap();
        let said = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{words:?}: {said}");
    }

    /// Starts a process and waits until it answers.
    async fn serve(&self, post: &Post) -> Running {
        let free = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = free.local_addr().unwrap().to_string();
        drop(free);
        let mut idp = self.idp(post);
        let process = idp
            .env("IDP_ADDR", &addr)
            .stdout(Stdio::null())
            .arg("serve")
            .spawn()
            .unwrap();
        let running = Running { process, addr };
        for _ in 0..200 {
            let asked = reqwest::get(format!("http://{}/readyz", running.addr)).await;
            if asked.is_ok_and(|a| a.status().is_success()) {
                return running;
            }
            sleep(Duration::from_millis(100)).await;
        }
        panic!("idp did not start");
    }
}

struct Running {
    process: Child,
    addr: String,
}

impl Running {
    /// Somebody asks for a link, and this process writes the mail.
    async fn ask_link(&self, email: &str) {
        let url = format!("http://{}/idp.v1.RecoveryService/AskLink", self.addr);
        let asked = reqwest::Client::new().post(url).header("Host", HOST);
        let asked = asked.header("Content-Type", "application/json");
        let body = serde_json::json!({ "email": email }).to_string();
        let answer = asked.body(body).send().await.unwrap();
        assert_eq!(answer.status(), 200, "{:?}", answer.text().await);
    }
}

async fn run(db: &mut PgConnection, sql: String) {
    sqlx::query(AssertSqlSafe(sql)).execute(db).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn one_of_them_sends_and_the_other_takes_over() {
    let url = std::env::var("IDP_TEST_DATABASE_URL").unwrap_or_else(|_| DATABASE.to_owned());
    let mut db = match PgConnection::connect(&url).await {
        Ok(db) => db,
        Err(e) if std::env::var("IDP_TEST_REQUIRE_DB").as_deref() == Ok("1") => {
            panic!("test database: {e}")
        }
        Err(e) => return eprintln!("skipped, no test database ({e})"),
    };
    let name = format!("t_{}", Uuid::now_v7().simple());
    let keys = std::env::temp_dir().join(format!("{name}.keys"));
    let key = "MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIzNDU2Nzg5MDE=";
    std::fs::write(&keys, format!("test {key}")).unwrap();
    run(&mut db, format!("CREATE SCHEMA {name}")).await;
    run(&mut db, format!("SET search_path = {name}")).await;
    let home = Installation {
        url,
        schema: name.clone(),
        keys,
    };

    // Three people, and a key of yesterday that Ada did not hear of by mail yet.
    let post = Post::open(Duration::ZERO).await;
    let host = ["tenant", "create", "--host", HOST, "--name", "Home"];
    let at_once = ["--gather-minutes", "0"];
    home.command(&post, &[&host[..], &at_once].concat()).await;
    for who in ["ada", "bob", "eve"] {
        let email = format!("{who}@example.test");
        let make = ["account", "create", "--host", HOST, "--email", &email];
        home.command(&post, &[&make[..], &["--name", who]].concat())
            .await;
    }
    let all = "SELECT set_config('idp.tenant', id::text, false) FROM tenants";
    run(&mut db, all.to_owned()).await;
    let yesterday = "INSERT INTO notifications \
         (tenant_id, id, account_id, kind, title, text, target, at, listed, daily) \
         SELECT tenant_id, gen_random_uuid(), account_id, 'keys', 'A key was made', '', '/account', \
             now() - interval '2 days', true, true \
         FROM addresses WHERE email = 'ada@example.test'";
    run(&mut db, yesterday.to_owned()).await;

    // Whoever gives a right on the machine tells it, and ends only then: the
    // turn of a process that is gone would hold up every mail for a minute.
    let slow = Post::open(Duration::from_secs(1)).await;
    let bob = ["--host", HOST, "--email", "bob@example.test"];
    for (n, what) in [(1, "give-admin"), (2, "take-admin")] {
        home.command(&slow, &[&["account", what], &bob[..]].concat())
            .await;
        let turns = sqlx::query("SELECT FROM mail_turns").fetch_all(&mut db);
        assert_eq!(
            turns.await.unwrap().len(),
            0,
            "{what} is over, and so is its turn"
        );
        assert_eq!(slow.got().len(), n, "{what} told it");
    }

    // If news wait for more, two commands write into one mail, and somebody else
    // sends it. Three minutes later: nobody waits for them here.
    let wait = |minutes| format!("UPDATE tenants SET gather_minutes = {minutes}");
    run(&mut db, wait(3)).await;
    for what in ["give-admin", "take-admin"] {
        home.command(&slow, &[&["account", what], &bob[..]].concat())
            .await;
    }
    assert_eq!(slow.got().len(), 2, "it waits");
    let due = "UPDATE mails SET next_at = now(), grows_until = now()";
    run(&mut db, due.to_owned()).await;
    run(&mut db, wait(0)).await;

    // Both look for it as soon as they run.
    let (one, two) = tokio::join!(home.serve(&post), home.serve(&post));
    post.wait_for(2).await;
    sleep(A_WHILE).await;
    let mut told: Vec<String> = post.got().into_iter().map(|(to, _)| to).collect();
    told.sort();
    let once = ["ada@example.test", "bob@example.test"];
    assert_eq!(told, once, "one event, one mail");
    drop((one, two));

    // One that is told to stop in the middle of a mail ends after it.
    #[cfg(unix)]
    {
        let before = slow.got().len();
        let mut one = home.serve(&slow).await;
        one.ask_link("eve@example.test").await;
        slow.wait_for(before + 1).await;
        let stop = format!("kill -TERM {}", one.process.id().unwrap());
        let told = Command::new("sh").args(["-c", &stop]).status().await;
        assert!(told.unwrap().success());
        assert!(one.process.wait().await.unwrap().success());
        let turns = sqlx::query("SELECT FROM mail_turns").fetch_all(&mut db);
        assert_eq!(turns.await.unwrap().len(), 0, "it gave the turn back");
    }

    // The first one is sending when it dies.
    let (dead_end, post) = (
        Post::open(Duration::MAX).await,
        Post::open(Duration::ZERO).await,
    );
    let (mut one, two) = tokio::join!(home.serve(&dead_end), home.serve(&post));
    one.ask_link("ada@example.test").await;
    let tried = dead_end.wait_for(1).await;
    two.ask_link("bob@example.test").await;
    sleep(A_WHILE).await;
    assert_eq!(post.got(), [], "it is the turn of the first one");
    one.process.kill().await.unwrap();
    two.ask_link("bob@example.test").await;
    sleep(A_WHILE).await;
    assert_eq!(post.got(), [], "nobody knows yet that it is dead");

    // A minute later. Nobody waits for it here.
    let turn = "UPDATE mail_turns SET until = now() - interval '1 second' RETURNING sender";
    let turns = sqlx::query(turn).fetch_all(&mut db).await.unwrap();
    assert_eq!(turns.len(), 1);
    let sender: Uuid = turns[0].get(0);
    let due = "UPDATE mails SET next_at = now() WHERE done_at IS NULL";
    run(&mut db, due.to_owned()).await;
    two.ask_link("eve@example.test").await;
    let mut sent = post.wait_for(4).await;
    sleep(A_WHILE).await;
    assert_eq!(post.got().len(), 4, "{:?}", post.got());
    sent.sort();
    let to: Vec<_> = sent
        .iter()
        .map(|(to, _)| to.split('@').next().unwrap())
        .collect();
    assert_eq!(to, ["ada", "bob", "bob", "eve"]);
    // If the server had taken it after all, Ada's mail program sees that the
    // two are one.
    assert_eq!(sent[0], tried[0]);
    let left: Vec<(Uuid,)> = sqlx::query_as("SELECT sender FROM mail_turns")
        .fetch_all(&mut db)
        .await
        .unwrap();
    assert!(!left.contains(&(sender,)), "the dead one has no turn");

    drop(two);
    run(&mut db, format!("DROP SCHEMA {name} CASCADE")).await;
    std::fs::remove_file(&home.keys).unwrap();
}
