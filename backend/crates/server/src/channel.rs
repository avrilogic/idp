//! The channels that programs keep open, and over which idp asks them
//! (specs/017-settings-of-programs/contracts/channel.md). How it looks on the
//! wire is in `notification/rpc.rs`.

use std::collections::HashMap;
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_util::{Stream, StreamExt};
use http::{Extensions, HeaderMap};
use idp_core::kernel::{Error, Kind, Result, TenantId, Uuid, async_trait, refusal};
use idp_core::notification::{Answer, Ask, Asks, InPrograms};
use idp_core::provider::{self, CHANNEL_SCOPE, Site};
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::time::{Instant, interval_at, sleep_until, timeout, timeout_at};

use crate::now;
use crate::provider::http::bearer;

/// What the internal name of a tenant serves of these.
pub const INTERNAL: &[&str] = &["/idp.v1.ChannelService/Open"];

/// Both sides say so often that they are there.
const BEAT: Duration = Duration::from_secs(20);
/// Whoever says nothing for so long is gone.
const SILENCE: Duration = Duration::from_secs(60);
/// So long somebody waits for a program, and an ending channel for its answers.
const PATIENCE: Duration = Duration::from_secs(3);
/// So soon a program is back when its channel ended.
const BACK: Duration = Duration::from_secs(5);
/// Two copies of a program, while a new version of both starts (T28).
const MAX_CHANNELS: usize = 4;
/// Questions that a program has not answered yet.
const MAX_ASKED: usize = 32;
/// Messages that wait for somebody to read them.
pub const MAX_SAYS: usize = 64;
/// Bytes of one message.
pub const MAX_MESSAGE: usize = 256 << 10;

/// What idp says.
#[derive(Debug, PartialEq)]
pub enum Says {
    Welcome,
    Question(Question),
    Beat,
}

#[derive(Debug, PartialEq)]
pub struct Question {
    pub number: u64,
    pub account: Uuid,
    pub language: Option<String>,
    pub ask: Ask,
}

/// What a program says.
#[derive(Debug, PartialEq)]
pub enum Said {
    Hello {
        notifications: bool,
    },
    Answer(u64, Answer),
    Beat,
    /// Something newer than this idp.
    Else,
}

type Program = (TenantId, String);

struct Asked {
    question: Question,
    answer: oneshot::Sender<Answer>,
}

/// Knows which channels are open.
#[derive(Clone, Default)]
pub struct Hub(Arc<Inside>);

#[derive(Default)]
struct Inside {
    all: Mutex<All>,
    opened: Notify,
    stopped: watch::Sender<bool>,
}

#[derive(Default)]
struct All {
    last: u64,
    open: HashMap<Program, Vec<(u64, mpsc::Sender<Asked>)>>,
    /// When a channel ended last.
    ended: HashMap<Program, Instant>,
}

impl All {
    fn newest(&self, of: &Program) -> Option<&mpsc::Sender<Asked>> {
        self.open.get(of)?.last().map(|(_, asked)| asked)
    }

    /// Channels end with their token. The program is there all the same.
    fn is_coming_back(&self, of: &Program) -> bool {
        self.ended.get(of).is_some_and(|at| at.elapsed() < BACK)
    }
}

/// An open channel. It is asked nothing more when this is dropped.
struct Channel {
    hub: Hub,
    of: Program,
    number: u64,
    asked: mpsc::Receiver<Asked>,
}

impl Channel {
    fn leave(&mut self) {
        let mut all = self.hub.all();
        if let Some(open) = all.open.get_mut(&self.of) {
            open.retain(|(number, _)| *number != self.number);
            if open.is_empty() {
                all.open.remove(&self.of);
                all.ended.retain(|_, at| at.elapsed() < BACK);
                all.ended.insert(self.of.clone(), Instant::now());
            }
        }
        drop(all);
        self.asked.close();
    }

    /// Carries questions and answers, until the token ends or idp stops: then
    /// it waits for the answers that are under way.
    async fn run<E: Send>(
        mut self,
        until: Instant,
        mut said: impl Stream<Item = std::result::Result<Said, E>> + Send + Unpin,
        says: mpsc::Sender<Result<Says>>,
        token: impl Token,
    ) {
        let mut stopped = self.hub.0.stopped.subscribe();
        let mut stopped = pin!(async move {
            let _ = stopped.wait_for(|stopped| *stopped).await;
        });
        let mut waiting: HashMap<u64, oneshot::Sender<Answer>> = HashMap::new();
        let mut number = 0;
        let mut heard = Instant::now();
        let mut beat = interval_at(heard + BEAT, BEAT);
        let (mut end, mut ending) = (pin!(sleep_until(until)), false);
        // Whoever does not read is as good as gone: nothing waits for them.
        let mut said_so = says.try_send(Ok(Says::Welcome)).is_ok();
        while said_so {
            if ending && waiting.is_empty() && self.asked.is_empty() {
                return;
            }
            tokio::select! {
                () = says.closed() => return,
                Some(Asked { mut question, answer }) = self.asked.recv() => {
                    waiting.retain(|_, answer| !answer.is_closed());
                    // Whoever asks one too many hears that the program is away,
                    // and nobody is asked for somebody who left.
                    if waiting.len() < MAX_ASKED && !answer.is_closed() {
                        number += 1;
                        question.number = number;
                        waiting.insert(number, answer);
                        said_so = says.try_send(Ok(Says::Question(question))).is_ok();
                    }
                }
                message = said.next() => {
                    let Some(Ok(message)) = message else { return };
                    heard = Instant::now();
                    if let Said::Answer(number, answer) = message
                        && let Some(asked) = waiting.remove(&number)
                    {
                        let _ = asked.send(answer);
                    }
                }
                _ = beat.tick() => {
                    if heard.elapsed() >= SILENCE || !token.is_good().await {
                        return;
                    }
                    said_so = says.try_send(Ok(Says::Beat)).is_ok();
                }
                () = async {
                    tokio::select! {
                        () = &mut stopped, if !ending => {}
                        () = &mut end => {}
                    }
                } => {
                    if ending {
                        return;
                    }
                    ending = true;
                    self.leave();
                    end.as_mut().reset(Instant::now() + PATIENCE);
                }
            }
        }
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.leave();
    }
}

impl Hub {
    fn all(&self) -> MutexGuard<'_, All> {
        self.0.all.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Ends every channel, now and from now on.
    pub fn stop(&self) {
        self.0.stopped.send_replace(true);
    }

    /// None: the program has enough of them.
    fn open(&self, of: Program) -> Option<Channel> {
        let (asks, asked) = mpsc::channel(MAX_ASKED);
        let mut all = self.all();
        all.last += 1;
        let number = all.last;
        let open = all.open.entry(of.clone()).or_default();
        if open.len() == MAX_CHANNELS {
            return None;
        }
        open.push((number, asks));
        drop(all);
        self.0.opened.notify_waiters();
        let hub = self.clone();
        Some(Channel {
            hub,
            of,
            number,
            asked,
        })
    }

    /// The channel to ask over. One that ended just now has a next one soon.
    async fn newest(&self, of: &Program, until: Instant) -> Option<mpsc::Sender<Asked>> {
        loop {
            let mut opened = pin!(self.0.opened.notified());
            opened.as_mut().enable();
            {
                let all = self.all();
                if let Some(found) = all.newest(of) {
                    return Some(found.clone());
                }
                if !all.is_coming_back(of) {
                    return None;
                }
            }
            timeout_at(until, opened).await.ok()?;
        }
    }
}

#[async_trait]
impl Asks for Hub {
    fn is_there(&self, t: TenantId, program: &str) -> bool {
        let (all, of) = (self.all(), (t, program.to_owned()));
        all.newest(&of).is_some() || all.is_coming_back(&of)
    }

    async fn ask(
        &self,
        (t, program): (TenantId, &str),
        (account, language): (Uuid, Option<&str>),
        ask: &Ask,
    ) -> Answer {
        let until = Instant::now() + PATIENCE;
        let Some(asks) = self.newest(&(t, program.to_owned()), until).await else {
            return Answer::Away;
        };
        let (answer, said) = oneshot::channel();
        let question = Question {
            number: 0, // the channel counts
            account,
            language: language.map(str::to_owned),
            ask: ask.clone(),
        };
        if asks.try_send(Asked { question, answer }).is_err() {
            return Answer::Away;
        }
        match timeout_at(until, said).await {
            Ok(Ok(said)) => said,
            _ => Answer::Away,
        }
    }
}

/// Lets programs open channels.
#[derive(Clone)]
pub struct Channels {
    pub provider: Arc<provider::Service>,
    pub programs: Arc<InPrograms>,
    pub hub: Hub,
}

/// What opened a channel, and lets it stay.
#[async_trait]
trait Token: Send + Sync {
    async fn is_good(&self) -> bool;
}

/// A program that wants to open one.
pub struct Caller {
    provider: Arc<provider::Service>,
    of: Program,
    token: String,
    until: Instant,
}

impl Channels {
    /// Which program calls, if its token is good for this.
    pub async fn caller(&self, about: &Extensions, headers: &HeaderMap) -> Result<Caller> {
        let no = |kind, text| Err(refusal(kind, text));
        let (Some(site), Some(token)) = (about.get::<Site>(), bearer(headers)) else {
            return no(Kind::Unauthenticated, "a channel needs a token");
        };
        let Some(own) = self.provider.holder(site.tenant, token).await? else {
            return no(Kind::Unauthenticated, "this token is not valid");
        };
        if !own.scopes.iter().any(|s| s == CHANNEL_SCOPE) {
            return no(Kind::Forbidden, "this token opens no channel");
        }
        let left = Duration::try_from(own.expires_at - now()).unwrap_or_default();
        Ok(Caller {
            provider: self.provider.clone(),
            of: (site.tenant, own.client),
            token: token.to_owned(),
            until: Instant::now() + left,
        })
    }

    /// Keeps a channel until its token is over, idp stops or the program is
    /// gone. What it hears is an error if it was no message.
    pub async fn keep<E: Send>(
        self,
        caller: Caller,
        said: impl Stream<Item = std::result::Result<Said, E>> + Send,
        says: mpsc::Sender<Result<Says>>,
    ) {
        let mut said = pin!(said);
        let first = match timeout(PATIENCE, said.next()).await {
            Ok(Some(Ok(first))) => first,
            Ok(_) => return,
            Err(_) => Said::Else,
        };
        match self.begin(&caller, &first).await {
            Ok(channel) => channel.run(caller.until, said, says, caller).await,
            Err(e) => {
                let _ = says.try_send(Err(e));
            }
        }
    }

    async fn begin(&self, caller: &Caller, first: &Said) -> Result<Channel> {
        let Said::Hello { notifications } = first else {
            let text = "a channel begins with hello";
            return Err(refusal(Kind::Invalid, text));
        };
        let (t, program) = &caller.of;
        self.programs.heard(*t, program, *notifications).await?;
        let channel = self.hub.open(caller.of.clone());
        channel.ok_or_else(|| {
            let text = format!("a program has at most {MAX_CHANNELS} channels");
            refusal(Kind::Exhausted, text)
        })
    }
}

#[async_trait]
impl Token for Caller {
    /// A program that is removed has none.
    async fn is_good(&self) -> bool {
        match self.provider.holder(self.of.0, &self.token).await {
            Ok(found) => found.is_some(),
            // The database is away for a moment. The token ends anyway.
            Err(e @ Error::Fault(_)) => {
                tracing::warn!(error = %e, program = self.of.1, "nobody knows whether the token of a channel is still good");
                true
            }
            Err(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use futures_util::stream;

    use super::*;

    const ADA: Uuid = Uuid::from_u128(1);
    const TOKEN: Duration = Duration::from_mins(10);

    #[async_trait]
    impl Token for bool {
        async fn is_good(&self) -> bool {
            *self
        }
    }

    fn wiki() -> Program {
        (TenantId(Uuid::nil()), "wiki".into())
    }

    /// The other end of a channel.
    struct There {
        says: mpsc::Sender<std::result::Result<Said, ()>>,
        hears: mpsc::Receiver<Result<Says>>,
    }

    impl There {
        async fn opens(hub: &Hub, until: Duration) -> There {
            let (says, mut said) = mpsc::channel(8);
            let (tells, hears) = mpsc::channel(MAX_SAYS);
            let channel = hub.open(wiki()).unwrap();
            let said = stream::poll_fn(move |cx| said.poll_recv(cx));
            let until = Instant::now() + until;
            tokio::spawn(channel.run(until, said, tells, true));
            let mut there = There { says, hears };
            assert_eq!(there.hears().await, Some(Says::Welcome));
            there
        }

        async fn hears(&mut self) -> Option<Says> {
            self.hears.recv().await.map(Result::unwrap)
        }

        async fn question(&mut self) -> Question {
            match self.hears().await {
                Some(Says::Question(q)) => q,
                other => panic!("no question: {other:?}"),
            }
        }

        async fn answers_next(&mut self, text: &str) {
            let number = self.question().await.number;
            self.answers(number, text).await;
        }

        async fn answers(&self, number: u64, text: &str) {
            let answer = Said::Answer(number, Answer::NotAllowed(text.into()));
            self.says.send(Ok(answer)).await.unwrap();
        }
    }

    fn ask(hub: &Hub) -> tokio::task::JoinHandle<Answer> {
        let hub = hub.clone();
        tokio::spawn(async move {
            let (t, program) = wiki();
            hub.ask((t, &program), (ADA, Some("de")), &Ask::Ways).await
        })
    }

    #[tokio::test(start_paused = true)]
    async fn answers_find_their_question() {
        let hub = Hub::default();
        let mut wiki = There::opens(&hub, TOKEN).await;
        let one = ask(&hub);
        let first = wiki.question().await;
        assert_eq!(
            (first.account, first.language.as_deref()),
            (ADA, Some("de"))
        );
        let two = ask(&hub);
        let second = wiki.question().await;
        wiki.answers(99, "nobody asked").await;
        wiki.answers(second.number, "two").await;
        wiki.answers(first.number, "one").await;
        assert_eq!(one.await.unwrap(), Answer::NotAllowed("one".into()));
        assert_eq!(two.await.unwrap(), Answer::NotAllowed("two".into()));
        // The newest is asked, and the one before when that is gone.
        let mut newer = There::opens(&hub, TOKEN).await;
        let asked = ask(&hub);
        newer.answers_next("newer").await;
        assert_eq!(asked.await.unwrap(), Answer::NotAllowed("newer".into()));
        drop(newer);
        tokio::task::yield_now().await;
        let asked = ask(&hub);
        wiki.answers_next("older").await;
        assert_eq!(asked.await.unwrap(), Answer::NotAllowed("older".into()));
    }

    #[tokio::test(start_paused = true)]
    async fn nobody_waits_long_for_a_program() {
        let (hub, start) = (Hub::default(), Instant::now());
        assert_eq!(ask(&hub).await.unwrap(), Answer::Away);
        assert_eq!(start.elapsed(), Duration::ZERO, "it was never there");
        let mut wiki = There::opens(&hub, TOKEN).await;
        let asked = ask(&hub);
        let late = wiki.question().await.number;
        assert_eq!(asked.await.unwrap(), Answer::Away);
        assert_eq!(start.elapsed(), PATIENCE);
        // Its answer comes too late, and harms nobody.
        wiki.answers(late, "late").await;
        let asked = ask(&hub);
        wiki.answers_next("now").await;
        assert_eq!(asked.await.unwrap(), Answer::NotAllowed("now".into()));
    }

    /// The token ends every ten minutes: nobody at a page notices.
    #[tokio::test(start_paused = true)]
    async fn the_next_channel_takes_over() {
        let hub = Hub::default();
        let (t, name) = wiki();
        let mut old = There::opens(&hub, Duration::from_secs(1)).await;
        let under_way = ask(&hub);
        let number = old.question().await.number;
        tokio::time::sleep(Duration::from_secs(2)).await;
        // It ends, but takes the answer that is under way.
        let next = ask(&hub);
        assert!(hub.is_there(t, &name));
        old.answers(number, "still").await;
        assert_eq!(under_way.await.unwrap(), Answer::NotAllowed("still".into()));
        assert_eq!(old.hears().await, None);
        let mut new = There::opens(&hub, TOKEN).await;
        new.answers_next("new").await;
        assert_eq!(next.await.unwrap(), Answer::NotAllowed("new".into()));

        drop(new);
        tokio::time::sleep(BACK).await;
        assert!(!hub.is_there(t, &name), "it did not come back");
        assert_eq!(ask(&hub).await.unwrap(), Answer::Away);
    }

    /// T68: a program that says nothing any more, or whose token is not good any
    /// more, has no channel.
    #[tokio::test(start_paused = true)]
    async fn a_channel_ends_with_the_program() {
        let (hub, start) = (Hub::default(), Instant::now());
        let mut silent = There::opens(&hub, TOKEN).await;
        assert_eq!(silent.hears().await, Some(Says::Beat));
        assert_eq!(silent.hears().await, Some(Says::Beat));
        assert_eq!(silent.hears().await, None);
        assert_eq!(start.elapsed(), SILENCE);

        let (says, hears) = mpsc::channel(MAX_SAYS);
        let channel = hub.open(wiki()).unwrap();
        let said = stream::pending::<std::result::Result<Said, ()>>();
        let until = Instant::now() + TOKEN;
        channel.run(until, said, says, false).await;
        assert_eq!(start.elapsed(), SILENCE + BEAT);
        drop(hears);

        let mut idle = There::opens(&hub, TOKEN).await;
        hub.stop();
        assert_eq!(idle.hears().await, None);
        assert_eq!(There::opens(&hub, TOKEN).await.hears().await, None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_program_has_so_many_and_no_more() {
        let hub = Hub::default();
        let mut open: Vec<_> = (0..MAX_CHANNELS).map(|_| hub.open(wiki())).collect();
        assert!(open.iter().all(Option::is_some));
        assert!(hub.open(wiki()).is_none());
        open.clear();
        // More questions than it may have at once.
        let mut wiki = There::opens(&hub, TOKEN).await;
        let asked: Vec<_> = (0..3 * MAX_ASKED).map(|_| ask(&hub)).collect();
        for _ in 0..MAX_ASKED {
            wiki.question().await;
        }
        for one in asked {
            assert_eq!(one.await.unwrap(), Answer::Away);
        }
        // They are forgotten.
        let asked = ask(&hub);
        wiki.answers_next("yes").await;
        assert_eq!(asked.await.unwrap(), Answer::NotAllowed("yes".into()));
    }
}
