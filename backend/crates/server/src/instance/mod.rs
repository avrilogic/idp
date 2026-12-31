//! Two instances, one writes (docu/instances.md). Once a second: look, ask the
//! rules (`idp_core::instance::next`), do it. Whoever may write is open, as an
//! idp that is alone; the other one answers nobody.

pub mod peer;
pub mod pg;
pub mod tls;
pub mod witness;
pub mod words;

use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use idp_core::instance::{
    Ask, Base, Copy, Line, Said, Standing, Step, View, Watch, Why, next, other,
};
use idp_core::kernel::{Duration as Span, Kind, Result, async_trait, refusal};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use self::peer::{Answers, Caller, Report, State};
use self::pg::{Database, Look};
use self::tls::{Known, Who, certificate};
use crate::config::Two;
use crate::seal::Keys;
use crate::{VERSION, db, reseal};

const EVERY: Duration = Duration::from_secs(1);
/// What the other one said counts for so long.
const FRESH: Duration = Duration::from_secs(3);
/// So long a request may take that is under way when this one closes.
const LAST_ANSWERS: Duration = Duration::from_secs(5);
/// So long a hand-over waits for a copy that still lacks something.
const CATCHES_UP: Duration = Duration::from_secs(2);
/// The last change of a hand-over arrives in this time, or nobody knows.
const LAST_CHANGE: Duration = Duration::from_secs(10);
/// The other one opens in this time after a hand-over.
const OPENS: Duration = Duration::from_secs(60);
/// How often a copy looks whether it could take over.
const FIT: Duration = Duration::from_secs(20);

/// Serves people until it is told to stop, as an idp that is alone. Says when it
/// begins to.
pub type Open = Arc<
    dyn Fn(watch::Receiver<bool>, Answering) -> Pin<Box<dyn Future<Output = Result<()>> + Send>>
        + Send
        + Sync,
>;

/// Whether people are answered: true once the ports are there.
#[derive(Clone, Default)]
pub struct Answering(Arc<AtomicBool>);

impl Answering {
    pub fn yes(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// What a person wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    HandOver,
    /// "The other one is off."
    TakeOver,
    Alone,
    /// There is one instance again.
    Single,
}

/// What was heard, and when.
struct Heard<T>(Option<(T, Instant)>);

impl<T: Clone> Heard<T> {
    fn hear(&mut self, what: T) {
        self.0 = Some((what, Instant::now()));
    }

    fn fresh(&self) -> Option<T> {
        let fresh = self.0.as_ref().filter(|(_, at)| at.elapsed() < FRESH);
        fresh.map(|(what, _)| what.clone())
    }

    fn silent_for(&self) -> Option<Duration> {
        self.0.as_ref().map(|(_, at)| at.elapsed())
    }
}

struct Shared {
    mine: State,
    other: Heard<State>,
    line: Heard<Line>,
    /// What the witness answered when it refused.
    refused: Option<String>,
    began: Instant,
}

/// What the page of administrators shows; also `idp instance status`.
#[derive(Clone, Debug)]
pub struct Overview {
    pub mine: State,
    pub other: Option<State>,
    /// `None`: there is no witness. Else for how long it has been silent.
    pub witness: Option<Duration>,
    /// How long ago somebody with an unknown key was refused.
    pub stranger: Option<Duration>,
}

pub struct Instance {
    two: Two,
    keys: Keys,
    db: Arc<Database>,
    /// For what needs more than one row: whether it could take over.
    url: String,
    known: Arc<Known>,
    caller: Caller,
    witness: Option<Caller>,
    shared: Mutex<Shared>,
    orders: mpsc::Sender<(Order, oneshot::Sender<Result<String>>)>,
}

pub type Orders = mpsc::Receiver<(Order, oneshot::Sender<Result<String>>)>;

/// The service while it is open.
struct Running {
    stop: watch::Sender<bool>,
    done: JoinHandle<Result<()>>,
    answers: Answering,
}

/// What only the loop knows.
struct Memory {
    running: Option<Running>,
    /// When a working writer was seen last.
    seen: Instant,
    /// Whether the other one was the writer when I looked last, as a copy.
    was_copy: bool,
    arrived: bool,
    /// The copy has said that it has more than I do. That holds until this
    /// database is another one, whoever is silent meanwhile.
    lost: bool,
    fit: Option<Instant>,
}

impl Instance {
    pub fn new(two: Two, url: &str, keys: Keys) -> Result<(Arc<Instance>, Orders)> {
        let mut all = vec![
            (Who::Me, certificate(&two.key_file)?),
            (Who::Other, certificate(&two.other_cert_file)?),
        ];
        let witness = match &two.witness {
            Some((at, file)) => {
                all.push((Who::Instance(0), certificate(file)?));
                Some(at)
            }
            None => None,
        };
        if all[0].1 == all[1].1 {
            let text =
                "IDP_OTHER_CERT_FILE is the certificate of this instance, not of the other one";
            return Err(refusal(Kind::Invalid, text));
        }
        let known = Known::new(all);
        let caller = |at: &str| Caller::new(&known, &two.key_file, at);
        let (orders, taken) = mpsc::channel(1);
        let me = Instance {
            db: Database::new(url, two.me)?,
            url: url.to_owned(),
            caller: caller(&two.other)?,
            witness: witness.map(|at| caller(at)).transpose()?,
            shared: Mutex::new(Shared {
                mine: State {
                    instance: two.me,
                    version: VERSION.to_owned(),
                    newest: db::newest(),
                    keys: keys.ids(),
                    closed: "it has just been started".to_owned(),
                    ..State::default()
                },
                other: Heard(None),
                line: Heard(None),
                refused: None,
                began: Instant::now(),
            }),
            known,
            keys,
            two,
            orders,
        };
        Ok((Arc::new(me), taken))
    }

    fn shared(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn overview(&self) -> Overview {
        let s = self.shared();
        let silent = s.line.silent_for().unwrap_or_else(|| s.began.elapsed());
        Overview {
            mine: s.mine.clone(),
            other: s.other.fresh(),
            witness: self.witness.as_ref().map(|_| silent),
            stranger: self.known.stranger(),
        }
    }

    /// Runs until `stop`.
    pub async fn run(
        self: Arc<Self>,
        mut orders: Orders,
        open: Open,
        mut stop: watch::Receiver<bool>,
    ) -> Result<()> {
        let listener = TcpListener::bind(&self.two.listen).await?;
        tracing::info!(addr = %self.two.listen, instance = self.two.me, "listening for the other instance");
        let mut stopping = stop.clone();
        let port = peer::serve(
            listener,
            self.known.clone(),
            &self.two.key_file,
            self.clone(),
            async move {
                let _ = stopping.wait_for(|s| *s).await;
            },
        );
        let mut background = vec![
            tokio::spawn(self.db.clone().beat()),
            tokio::spawn(self.clone().hear_the_other()),
            tokio::spawn(self.clone().hear_the_witness()),
        ];
        let mut memory = Memory {
            running: None,
            seen: Instant::now(),
            was_copy: false,
            arrived: false,
            lost: false,
            fit: None,
        };
        let mut tick = tokio::time::interval(EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let work = async {
            loop {
                let died = async {
                    match &mut memory.running {
                        Some(r) => (&mut r.done).await,
                        None => std::future::pending().await,
                    }
                };
                tokio::select! {
                    _ = tick.tick() => {}
                    died = died => {
                        memory.running = None;
                        // As an idp that is alone: whoever started it starts it again.
                        died??;
                        return Ok(());
                    }
                    Some((order, answer)) = orders.recv() => {
                        let done = self.obey(order, &mut memory).await;
                        if let Err(e) = &done {
                            tracing::warn!(?order, "not done: {e}");
                        }
                        let _ = answer.send(done);
                    }
                    _ = stop.wait_for(|s| *s) => return Ok(()),
                }
                // Several steps may follow each other.
                for _ in 0..8 {
                    if !self.turn(&mut memory, &open).await {
                        break;
                    }
                }
            }
        };
        let done = tokio::select! {
            done = work => done,
            done = port => done,
        };
        self.close(&mut memory).await;
        for task in background.drain(..) {
            task.abort();
        }
        done
    }

    async fn hear_the_other(self: Arc<Self>) {
        loop {
            if let Ok(state) = self.caller.state().await {
                self.shared().other.hear(state);
            }
            tokio::time::sleep(EVERY).await;
        }
    }

    async fn hear_the_witness(self: Arc<Self>) {
        let Some(witness) = &self.witness else { return };
        loop {
            let report = {
                let mine = &self.shared().mine;
                Report {
                    term: mine.term.unwrap_or(0),
                    working: mine.open && mine.writes && self.saves(),
                }
            };
            if let Ok(line) = witness.report(report).await {
                self.shared().line.hear(line);
            }
            tokio::time::sleep(EVERY).await;
        }
    }

    fn saves(&self) -> bool {
        self.db.unconfirmed() < idp_core::instance::USELESS.unsigned_abs()
    }

    async fn look(&self, m: &mut Memory) -> (Look, View) {
        // What the copy had before I look at mine: a copy that works never has
        // more than that.
        let before = self.shared().other.fresh();
        let look = self.db.look().await;
        let view = self.view(&look, before, m);
        (look, view)
    }

    fn view(&self, look: &Look, before: Option<State>, m: &mut Memory) -> View {
        let me = self.two.me;
        let s = self.shared();
        // Another installation at this address has nothing to say.
        let ours = |o: &State| {
            o.instance == other(me)
                && (o.which.is_none() || look.which.is_none() || o.which == look.which)
        };
        let theirs = s.other.fresh().filter(ours);
        let before = before.filter(ours);
        // It may have answered while I was looking.
        let said = |o: &Option<State>| o.as_ref().and_then(|o| Some((o.term?, o.writer)));
        let compared = said(&before) == said(&theirs);
        let has_more = before.is_some_and(|o| {
            let same = look.base.standing().is_some_and(|mine| {
                o.term == Some(mine.term) && o.writer == mine.writer && mine.writer == me
            });
            same && !o.writes && o.reached > look.reached
        });
        let writes = matches!(look.base, Base::Writes { .. });
        m.lost = (m.lost && !matches!(look.base, Base::Copies { .. })) || (writes && has_more);
        let copies = matches!(look.base, Base::Copies { .. });
        let writer = look.base.standing().map(|s| s.writer);
        let works = match &theirs {
            Some(o) => o.open,
            // Not to be reached, but its changes still come.
            None => copies && look.quiet < Duration::from_secs(5),
        };
        if works {
            m.seen = Instant::now();
        }
        if copies && m.was_copy && writer == Some(me) {
            m.arrived = true;
        }
        m.was_copy = copies && writer == Some(other(me));
        m.arrived &= copies && writer == Some(me);
        View {
            me,
            base: look.base.clone(),
            open: m.running.is_some(),
            unconfirmed: span(self.db.unconfirmed()),
            other: theirs.map(|o| Said {
                standing: o.standing(),
                open: o.open,
                copies: o.term.is_some() && !o.writes,
                alone: o.alone_since.is_some() || (o.writes && !o.waits),
            }),
            gone: span(m.seen.elapsed()),
            witness: match (&self.witness, s.line.fresh()) {
                (None, _) => Watch::None,
                (Some(_), None) => Watch::Silent,
                (Some(_), Some(line)) => Watch::Says(line),
            },
            arrived: m.arrived,
            lost: m.lost,
            compared,
        }
    }

    /// One look and one step. Says whether to look again at once.
    async fn turn(&self, m: &mut Memory, open: &Open) -> bool {
        let (look, view) = self.look(m).await;
        let mut step = next(&view);
        // Whoever could not open anyway leaves the place to the other one,
        // should that come back.
        let term = look.base.standing().map(|s| s.term);
        let by_itself = match &step {
            Step::Ask(Ask::TakeOver { .. }) => true,
            Step::Raise(s) => term != Some(s.term),
            _ => false,
        };
        if by_itself && let Some(why) = self.unfit(&look).await {
            tracing::error!(why, "instance {} cannot take over", self.two.me);
            step = Step::Stay;
        }
        if !matches!(step, Step::Stay | Step::Close(_))
            || (m.running.is_some() && step != Step::Stay)
        {
            tracing::info!(?step, "instance {}", self.two.me);
        }
        self.publish(&look, &step, m).await;
        let done = match step {
            Step::Stay => return false,
            Step::Open => {
                let (stop, stopping) = watch::channel(false);
                let answers = Answering::default();
                let done = tokio::spawn(open(stopping, answers.clone()));
                m.running = Some(Running {
                    stop,
                    done,
                    answers,
                });
                return false;
            }
            Step::Close(_) => {
                self.close(m).await;
                return false;
            }
            Step::WaitForCopy(yes) => self.db.wait_for_copy(yes).await,
            Step::NoteAlone => {
                let alone = idp_core::instance::Alone {
                    since: crate::now() - view.unconfirmed,
                    by_person: false,
                };
                self.note(&look, Some(alone)).await
            }
            Step::NoteTogether => match self.db.surely_waits().await {
                Ok(()) => self.note(&look, None).await,
                no => no,
            },
            Step::Raise(s) => {
                let itself = look.base.standing().is_some_and(|old| old.term != s.term);
                match self.db.raise().await {
                    Ok(()) if itself => self.db.stand(&s, "itself", LAST_CHANGE).await,
                    done => done,
                }
            }
            Step::Record(s) => self.db.stand(&s, "itself", LAST_CHANGE).await,
            Step::Ask(ask) => self.ask(ask).await,
        };
        if let Err(e) = &done {
            tracing::warn!(error = %e, "that did not work");
        }
        done.is_ok()
    }

    async fn note(&self, look: &Look, alone: Option<idp_core::instance::Alone>) -> Result<()> {
        let now = look.base.standing().cloned().unwrap_or(Standing::ONE);
        self.db
            .stand(&Standing { alone, ..now }, "", LAST_CHANGE)
            .await
    }

    async fn ask(&self, ask: Ask) -> Result<()> {
        let Some(witness) = &self.witness else {
            return Ok(());
        };
        let (line, refused) = witness.ask(ask).await?;
        let mut s = self.shared();
        s.line.hear(line);
        s.refused = refused.clone();
        match refused {
            None => Ok(()),
            Some(why) => Err(refusal(
                Kind::Precondition,
                format!("the witness refuses: {why}"),
            )),
        }
    }

    /// Answers nobody any more.
    async fn close(&self, m: &mut Memory) {
        let Some(mut running) = m.running.take() else {
            return;
        };
        {
            let mine = &mut self.shared().mine;
            (mine.open, mine.answers) = (false, false);
        }
        let _ = running.stop.send(true);
        match tokio::time::timeout(LAST_ANSWERS, &mut running.done).await {
            Ok(Ok(Ok(()))) => {}
            Ok(Ok(Err(e))) => tracing::warn!(error = %e, "it ended with an error"),
            Ok(Err(e)) => tracing::warn!(error = %e, "it ended badly"),
            Err(_) => {
                running.done.abort();
                let _ = running.done.await;
            }
        }
    }

    /// Lets others know how it stands.
    async fn publish(&self, look: &Look, step: &Step, m: &mut Memory) {
        let copies = matches!(look.base, Base::Copies { .. });
        let unfit = if !copies {
            None
        } else if m.fit.is_none_or(|at| at.elapsed() >= FIT) {
            m.fit = Some(Instant::now());
            Some(self.unfit(look).await)
        } else {
            Some(self.shared().mine.unfit.clone())
        };
        let mut s = self.shared();
        let mine = &mut s.mine;
        mine.open = m.running.is_some() && !matches!(step, Step::Close(_)) || *step == Step::Open;
        let answers = |r: &Running| r.answers.0.load(Ordering::Relaxed);
        mine.answers = mine.open && m.running.as_ref().is_some_and(answers);
        mine.closed = match step {
            Step::Close(why) => say(*why, other(self.two.me)),
            _ if mine.open => String::new(),
            _ => "it is about to open".to_owned(),
        };
        mine.which.clone_from(&look.which);
        mine.schema = look.version;
        mine.unfit = unfit.flatten();
        let standing = look.base.standing();
        mine.term = standing.map(|s| s.term);
        mine.writer = standing.map_or(0, |s| s.writer);
        let alone = standing.and_then(|s| s.alone.as_ref());
        mine.alone_since = alone.map(|a| a.since.unix_timestamp());
        mine.alone_by_person = alone.is_some_and(|a| a.by_person);
        (mine.writes, mine.waits, mine.copy_there) = match &look.base {
            Base::Writes { waits, copy, .. } => (true, *waits, *copy == Copy::There),
            _ => (false, false, false),
        };
        mine.reached = look.reached;
        (mine.streams, mine.last) = match &look.base {
            Base::Copies { streams, last, .. } => (*streams, last.map(|at| at.unix_timestamp())),
            _ => (false, None),
        };
    }

    /// Why this copy could not write now, if it could not (FR-1304).
    async fn unfit(&self, look: &Look) -> Option<String> {
        let there = look.version.unwrap_or(0);
        // Whoever made these tables knows which programs run on them.
        if there > db::newest() && (look.runs_from == 0 || db::newest() < look.runs_from) {
            return Some("a much newer idp changed the database; update this one first".to_owned());
        }
        let look = async {
            let db = db::connect_only(&self.url).await?;
            let fits = async {
                db.opens(&self.keys).await?;
                reseal::check(&db, &self.keys).await
            };
            let fits = fits.await;
            db.close().await;
            fits
        };
        match tokio::time::timeout(Duration::from_secs(5), look).await {
            Ok(Ok(())) => None,
            Ok(Err(e)) => Some(e.to_string()),
            Err(_) => Some("its database is too slow".to_owned()),
        }
    }

    async fn obey(&self, order: Order, m: &mut Memory) -> Result<String> {
        match order {
            Order::HandOver => self.hand_over(m).await,
            Order::TakeOver | Order::Alone => self.word(order).await,
            Order::Single => self.single(m).await,
        }
    }

    async fn hand_over(&self, m: &mut Memory) -> Result<String> {
        let no = |text: String| Err(refusal(Kind::Precondition, text));
        let asked = Instant::now();
        let (mut look, mut view) = self.look(m).await;
        // The copy is measured against the look before. If that was only a
        // moment ago, what is still on its way counts as missing.
        while let Base::Writes {
            copy: Copy::Behind, ..
        } = look.base
            && asked.elapsed() < CATCHES_UP
        {
            tokio::time::sleep(Duration::from_millis(200)).await;
            (look, view) = self.look(m).await;
        }
        let them = other(self.two.me);
        // How it is now, not how it was some seconds ago: it may have been
        // started again since, with other keys.
        let theirs = self.caller.state().await.ok();
        let Base::Writes {
            standing,
            waits,
            copy,
        } = &look.base
        else {
            return no(format!("instance {them} writes; run this there"));
        };
        if !view.open || standing.writer != self.two.me {
            return no("this instance does not write now; see `idp instance status`".to_owned());
        }
        let Some(theirs) = theirs else {
            return no(format!("instance {them} does not answer"));
        };
        if theirs.which != look.which || !theirs.streams {
            return no(format!(
                "instance {them} does not follow this one; run follow.sh there"
            ));
        }
        if !waits || *copy != Copy::There || standing.alone.is_some() {
            return no(format!(
                "instance {them} does not have everything yet; wait a moment"
            ));
        }
        if let Some(why) = theirs.unfit {
            return no(format!("instance {them} could not take over: {why}"));
        }
        let schema = look.version.unwrap_or(0);
        let from = look.runs_from;
        let runs = theirs.newest >= schema || (from > 0 && theirs.newest >= from);
        if !runs {
            return no(format!(
                "instance {them} runs {}, which is too old for these tables",
                theirs.version
            ));
        }
        let began = Instant::now();
        self.close(m).await;
        let seen = match view.witness {
            Watch::Says(line) => line.term,
            _ => 0,
        };
        let last = standing.next(seen, them);
        self.db.stand(&last, "hand_over", LAST_CHANGE).await.map_err(|e| {
            refusal(
                Kind::Precondition,
                format!(
                    "nobody knows whether instance {them} has the last change ({e}); if it has, it opens in a \
                     moment, and if not, this one does. If neither does within a minute, instance {them} is gone: \
                     stop it and `idp instance take-over --the-other-is-off` here; see `idp instance status`"
                ),
            )
        })?;
        while began.elapsed() < OPENS {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let theirs = self.caller.state().await.ok();
            if theirs.is_some_and(|t| t.answers && t.term == Some(last.term)) {
                return Ok(format!(
                    "instance {them} writes, after {:.1} s. Run follow.sh here now, so that there is a copy again",
                    began.elapsed().as_secs_f32()
                ));
            }
        }
        no(format!(
            "instance {them} has the last change, but does not answer people yet; see `idp instance status` there"
        ))
    }

    /// Somebody says that the other one is off.
    async fn word(&self, order: Order) -> Result<String> {
        let no = |text: String| Err(refusal(Kind::Precondition, text));
        let them = other(self.two.me);
        if let Some(theirs) = self.shared().other.fresh() {
            return no(match (theirs.open, theirs.closed) {
                (true, _) => format!("instance {them} answers and works; use `hand-over` there"),
                (false, why) => format!(
                    "instance {them} answers, so it is not off ({why}). Stop it first, with `docker compose down`"
                ),
            });
        }
        let look = self.db.look().await;
        let Some(standing) = look.base.standing().cloned() else {
            return no("the database here does not answer, or there is nothing in it".to_owned());
        };
        let copies = matches!(look.base, Base::Copies { .. });
        match order {
            Order::TakeOver if standing.term == 0 => {
                return no(
                    "there is no other instance yet; `idp instance alone` begins".to_owned(),
                );
            }
            Order::Alone if copies || (standing.writer != self.two.me && standing.term > 0) => {
                return no(
                    "this instance is a copy; that is `take-over --the-other-is-off`".to_owned(),
                );
            }
            _ => {}
        }
        if copies && let Some(why) = self.unfit(&look).await {
            return no(format!("this instance could not work with the data: {why}"));
        }
        let line = self.shared().line.fresh();
        let seen = line.as_ref().map_or(0, |l| l.term);
        let word = standing.by_word(seen, self.two.me, crate::now());
        // First the witness, so that the old one finds it out.
        let told = match line {
            Some(_) => {
                self.ask(Ask::Is {
                    term: word.term,
                    alone: true,
                })
                .await?;
                true
            }
            None => self.witness.is_none(),
        };
        if copies {
            self.db.raise().await?;
        } else {
            self.db.wait_for_copy(false).await?;
        }
        let how = match order {
            Order::TakeOver => "take_over",
            _ => "alone",
        };
        self.db.stand(&word, how, LAST_CHANGE).await?;
        let mut text = format!("instance {} writes now, alone", self.two.me);
        if order == Order::TakeOver {
            text += &format!(
                ".\nInstance {them} must not run before its data is copied anew: follow.sh there, once it is back"
            );
        }
        if !told {
            text += &format!(
                ".\nThe witness does not answer, so it does not know. Keep instance {them} off until \
                 `idp instance status` here says that the witness knows"
            );
        }
        Ok(text)
    }

    async fn single(&self, m: &mut Memory) -> Result<String> {
        let look = self.db.look().await;
        let writes =
            matches!(&look.base, Base::Writes { standing, .. } if standing.writer == self.two.me);
        if !writes || m.running.is_none() {
            let text = "only the instance that writes can go on as the only one";
            return Err(refusal(Kind::Precondition, text));
        }
        self.close(m).await;
        self.db.wait_for_copy(false).await?;
        self.db.stand(&Standing::ONE, "", LAST_CHANGE).await?;
        Ok("there is one instance again. Take IDP_INSTANCE and IDP_OTHER out of the settings and start it; \
            the other one must not run any more"
            .to_owned())
    }
}

fn span(d: Duration) -> Span {
    Span::try_from(d).unwrap_or(Span::MAX)
}

/// For people: why it answers nobody.
fn say(why: Why, them: u8) -> String {
    match why {
        Why::Copy => format!("instance {them} writes, this one follows"),
        Why::Behind => format!("instance {them} writes; this one should follow it and does not at the moment"),
        Why::Old => format!("instance {them} writes, and this database went another way; run follow.sh here"),
        Why::Lost => format!(
            "instance {them} has changes that were made here and are not here any more: this is an old state of the \
             machine. Without a witness: stop idp here, `take-over --the-other-is-off` there, then follow.sh here"
        ),
        Why::Unsaid => {
            "nobody has said that there are two: `idp instance alone` here, then follow.sh at the other one"
                .to_owned()
        }
        Why::Empty => "there is nothing in the database; follow.sh makes it a copy".to_owned(),
        Why::NoDatabase => "the database does not answer".to_owned(),
        Why::NobodyAnswers => format!(
            "neither instance {them} nor a witness agrees that this one may write. Start instance {them}; if it \
             is off for good: `idp instance alone`, or `take-over --the-other-is-off` at a copy"
        ),
        Why::CannotSave => "no change can be saved; is the disk full?".to_owned(),
    }
}

#[async_trait]
impl Answers for Instance {
    async fn state(&self, who: Who) -> Option<State> {
        let s = self.shared();
        let mut mine = s.mine.clone();
        if who == Who::Me {
            mine.other = s.other.fresh().map(Box::new);
            mine.witness = self
                .witness
                .as_ref()
                .map(|_| match (s.line.fresh(), &s.refused) {
                    (None, _) => "does not answer".to_owned(),
                    (Some(l), refused) => {
                        let alone = if l.alone { ", alone" } else { "" };
                        let refused = refused.as_ref();
                        let refused =
                            refused.map_or(String::new(), |why| format!(" (refused last: {why})"));
                        format!(
                            "knows: instance {} writes, number {}{alone}{refused}",
                            l.writer, l.term
                        )
                    }
                });
        }
        Some(mine)
    }

    async fn order(&self, what: &str) -> Result<String> {
        let order = match what {
            "hand-over" => Order::HandOver,
            "take-over" => Order::TakeOver,
            "alone" => Order::Alone,
            "single" => Order::Single,
            _ => return Err(refusal(Kind::NotFound, "there is no such order")),
        };
        let (answer, done) = oneshot::channel();
        self.orders.send((order, answer)).await?;
        done.await?
    }
}

/// Asks the idp that runs on this machine, as a command does.
pub fn here(two: &Two) -> Result<Caller> {
    let known = Known::new(vec![(Who::Me, certificate(&two.key_file)?)]);
    let address = two.listen.replace("0.0.0.0:", "127.0.0.1:");
    Caller::new(&known, &two.key_file, &address)
}

/// Whether a command may use the database of this machine: only where people
/// are answered, too.
pub async fn may_write(db: &db::Db, two: Option<&Two>) -> Result<()> {
    let no = |text: String| Err(refusal(Kind::Precondition, text));
    let (term, writer, copies) = pg::standing(db).await?;
    let Some(two) = two else {
        return match (term, copies) {
            (0, false) => Ok(()),
            _ => no(
                "this database belongs to one of two instances, but IDP_OTHER is not set. If there is to be one \
                 again: set it once more and run `idp instance single` where it writes"
                    .to_owned(),
            ),
        };
    };
    if term > 0 && (copies || writer != two.me) {
        return no(format!("instance {} writes; run this there", other(two.me)));
    }
    if term > 0 {
        let open = here(two)?.state().await.is_ok_and(|s| s.open);
        if !open {
            return no(
                "start idp here first: it has to find out whether this instance may write"
                    .to_owned(),
            );
        }
    }
    Ok(())
}
