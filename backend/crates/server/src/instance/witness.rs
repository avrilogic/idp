//! `idp witness`: one line in one file, at a third place. It gets no data, no
//! names, no key of idp (T52).

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use idp_core::instance::witness::Heard;
use idp_core::instance::{Line, Number, Refused};
use idp_core::kernel::{Duration, Kind, Result, async_trait, refusal};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

use super::peer::{Answer, Answers, Caller, Report, State, Wish, Written, serve};
use super::tls::{Known, Who, certificate};

/// Every setting of the witness; docu/configuration.md describes them.
#[derive(Clone, Debug)]
pub struct Settings {
    pub listen: String,
    pub key_file: String,
    /// The certificates of instance 1 and 2.
    pub instances: [String; 2],
    pub file: String,
}

struct Memory {
    line: Line,
    heard: Option<Instant>,
}

pub struct Witness {
    file: PathBuf,
    memory: Mutex<Memory>,
}

impl Witness {
    pub fn open(file: &Path) -> Result<Witness> {
        let line = match std::fs::read(file) {
            Ok(text) => serde_json::from_slice::<Written>(&text)
                .map_err(|e| {
                    let text = format!("{} is not the file of a witness: {e}", file.display());
                    refusal(Kind::Invalid, text)
                })?
                .read()?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Line::NEW,
            Err(e) => return Err(e.into()),
        };
        let witness = Witness {
            file: file.to_owned(),
            memory: Mutex::new(Memory { line, heard: None }),
        };
        // Whether it can write shows now, not when it matters.
        let memory = witness.memory.try_lock()?;
        witness.write(&memory.line)?;
        drop(memory);
        Ok(witness)
    }

    /// The whole file or nothing of it, also if the power goes.
    fn write(&self, line: &Line) -> Result<()> {
        let part = self.file.with_extension("part");
        let mut f = File::create(&part)?;
        f.write_all(&serde_json::to_vec(&Written::from(line))?)?;
        f.sync_all()?;
        std::fs::rename(part, &self.file)?;
        #[cfg(unix)]
        if let Some(dir) = self.file.parent().filter(|d| !d.as_os_str().is_empty()) {
            File::open(dir)?.sync_all()?;
        }
        Ok(())
    }
}

/// For people, in the log and in `idp instance status`.
fn why(refused: Refused) -> &'static str {
    match refused {
        Refused::TooLate => "somebody else was first",
        Refused::Alone => "the writer went on without its copy, so the copy lacks something",
        Refused::Heard => "the writer works",
        Refused::Unsure => "the witness has not heard from the writer since it was started",
        Refused::TooOften => {
            "it changed by itself a moment ago or three times today; now a person has to look"
        }
    }
}

#[async_trait]
impl Answers for Witness {
    async fn state(&self, _: Who) -> Option<State> {
        Some(State {
            version: crate::VERSION.to_owned(),
            ..State::default()
        })
    }

    async fn report(&self, from: Number, r: Report) -> Option<Written> {
        let mut memory = self.memory.lock().await;
        let writer = from == memory.line.writer && r.term == memory.line.term;
        if writer && r.working {
            memory.heard = Some(Instant::now());
        }
        Some((&memory.line).into())
    }

    async fn ask(&self, from: Number, wish: Wish) -> Result<Answer> {
        let mut memory = self.memory.lock().await;
        let heard = memory.heard.map(|at| Duration::try_from(at.elapsed()));
        let heard = Heard {
            writer: heard.transpose()?,
        };
        let answer = memory.line.answer(from, wish.into(), heard, crate::now());
        let refused = match answer {
            Ok(line) => {
                self.write(&line)?;
                if line.writer != memory.line.writer || line.term != memory.line.term {
                    memory.heard = None;
                }
                tracing::info!(
                    term = line.term,
                    writer = line.writer,
                    alone = line.alone,
                    "noted"
                );
                memory.line = line;
                None
            }
            Err(e) => {
                tracing::warn!(from, ?wish, "refused: {}", why(e));
                Some(why(e).to_owned())
            }
        };
        Ok(Answer {
            line: (&memory.line).into(),
            refused,
        })
    }
}

/// Runs the witness until `stop`.
pub async fn run(s: &Settings, stop: impl Future<Output = ()> + Send + 'static) -> Result<()> {
    let known = Known::new(vec![
        (Who::Instance(1), certificate(&s.instances[0])?),
        (Who::Instance(2), certificate(&s.instances[1])?),
        (Who::Me, certificate(&s.key_file)?),
    ]);
    let witness = Arc::new(Witness::open(s.file.as_ref())?);
    let listener = TcpListener::bind(&s.listen).await?;
    tracing::info!(addr = %s.listen, version = crate::VERSION, "the witness is listening");
    serve(listener, known, &s.key_file, witness, stop).await
}

/// Asks the witness that runs here whether it does.
pub async fn check(s: &Settings) -> Result<()> {
    let known = Known::new(vec![(Who::Me, certificate(&s.key_file)?)]);
    let address = s.listen.replace("0.0.0.0:", "127.0.0.1:");
    let here = Caller::new(&known, &s.key_file, &address)?;
    here.state().await.map(drop)
}

#[cfg(test)]
mod tests {
    use idp_core::instance::Ask;
    use idp_core::kernel::Uuid;
    use tokio::sync::oneshot;

    use super::super::tls::{certificate_pem, new_key};
    use super::*;

    /// A witness on a port, and the keys of everybody who comes to it.
    struct Place {
        dir: PathBuf,
        settings: Settings,
        stop: Option<oneshot::Sender<()>>,
        runs: Option<tokio::task::JoinHandle<Result<()>>>,
    }

    impl Place {
        async fn new() -> Place {
            let dir = std::env::temp_dir().join(format!("idp-{}", Uuid::now_v7()));
            std::fs::create_dir(&dir).unwrap();
            let file = |name: &str| dir.join(name).to_str().unwrap().to_owned();
            for name in ["witness", "first", "second", "stranger"] {
                let key = file(&format!("{name}.pem"));
                std::fs::write(&key, new_key().unwrap()).unwrap();
                let certificate = certificate_pem(&key).unwrap();
                assert!(!certificate.contains("PRIVATE"));
                std::fs::write(file(&format!("{name}.crt")), certificate).unwrap();
            }
            let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let settings = Settings {
                listen: free.local_addr().unwrap().to_string(),
                key_file: file("witness.pem"),
                instances: [file("first.crt"), file("second.crt")],
                file: file("line.json"),
            };
            drop(free);
            let mut place = Place {
                dir,
                settings,
                stop: None,
                runs: None,
            };
            place.start().await;
            place
        }

        async fn start(&mut self) {
            let (stop, stopped) = oneshot::channel();
            let s = self.settings.clone();
            self.stop = Some(stop);
            self.runs = Some(tokio::spawn(async move {
                run(&s, async {
                    let _ = stopped.await;
                })
                .await
            }));
            for _ in 0..100 {
                if check(&self.settings).await.is_ok() {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            panic!("the witness does not answer");
        }

        async fn stop(&mut self) {
            drop(self.stop.take());
            self.runs.take().unwrap().await.unwrap().unwrap();
        }

        /// Somebody with a key of their own who knows one certificate.
        fn caller(&self, key: &str, knows: &str) -> Caller {
            let file = |name: String| self.dir.join(name).to_str().unwrap().to_owned();
            let theirs = certificate(&file(format!("{knows}.crt"))).unwrap();
            let known = Known::new(vec![(Who::Other, theirs)]);
            Caller::new(&known, &file(format!("{key}.pem")), &self.settings.listen).unwrap()
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[tokio::test]
    async fn hears_only_the_two_it_knows() {
        let mut place = Place::new().await;
        let is = Ask::Is {
            term: 1,
            alone: true,
        };
        let first = place.caller("first", "witness");
        let (line, refused) = first.ask(is).await.unwrap();
        assert_eq!((line.term, line.writer, line.alone), (1, 1, true));
        assert_eq!(refused, None);

        // Another key, on either side (T54).
        let stranger = place.caller("stranger", "witness");
        assert!(stranger.ask(is).await.is_err());
        assert!(place.caller("first", "stranger").ask(is).await.is_err());
        // Who asks is known by the key, not by what is said: the second one
        // is not the writer.
        let second = place.caller("second", "witness");
        let mine = Ask::Is {
            term: 1,
            alone: false,
        };
        assert!(second.ask(mine).await.unwrap().1.is_some());
        // Nobody gives orders to a witness.
        assert!(first.order("hand-over").await.is_err());
        place.stop().await;
    }

    #[tokio::test]
    async fn remembers_its_line_and_admits_what_it_does_not_know() {
        let mut place = Place::new().await;
        let first = place.caller("first", "witness");
        for alone in [true, false] {
            let is = Ask::Is { term: 1, alone };
            assert_eq!(first.ask(is).await.unwrap().1, None);
        }
        place.stop().await;
        place.start().await;
        // The line is there again, but nobody was heard since (FR-1327).
        let second = place.caller("second", "witness");
        let take = Ask::TakeOver { term: 1 };
        let (line, refused) = second.ask(take).await.unwrap();
        assert_eq!((line.term, line.writer, line.alone), (1, 1, false));
        assert!(refused.unwrap().contains("has not heard"));
        // Now the writer works, so nobody takes over.
        let report = Report {
            term: 1,
            working: true,
        };
        first.report(report).await.unwrap();
        let (_, refused) = second.ask(take).await.unwrap();
        assert!(refused.unwrap().contains("works"));
        place.stop().await;

        // Without its file it lets nobody take over; with a broken one it does
        // not start.
        std::fs::remove_file(&place.settings.file).unwrap();
        place.start().await;
        assert!(second.ask(take).await.unwrap().1.is_some());
        place.stop().await;
        std::fs::write(&place.settings.file, "{").unwrap();
        assert!(run(&place.settings, async {}).await.is_err());
    }
}
