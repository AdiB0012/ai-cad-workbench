//! One AI turn's guardrails in the app (F-209; docs/architecture.md,
//! "Guardrails"): the stop that reaches a tool call in the geometry worker,
//! and the clock of the turn's time limit. The conversation has neither a
//! clock nor a worker, so the app keeps both and tells it what happened
//! ([`acw_agent::Host::stopped`]).

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use acw_agent::Cause;
use acw_gateway::Price;

use crate::settings::{ModelSettings, ProviderKind};

/// What the tokens of the model the settings pick cost, for the cost limit
/// and the ledger (F-209, F-305).
pub fn price_of(models: &ModelSettings) -> Option<Price> {
    price_at(models, models.provider?)
}

/// What the tokens of `kind`'s model cost. A price the user set goes first,
/// then the built-in one. Under a set price, Claude's cached tokens keep
/// their share of the input price. Claude on the user's plan costs nothing
/// per token, and neither does a server on this computer, unless the user
/// set a price: it may pass requests on to a paid one. A model without a
/// known price, such as one on another server, is held to the other limits
/// only.
pub fn price_at(models: &ModelSettings, kind: ProviderKind) -> Option<Price> {
    if let Some(set) = models
        .prices(kind)
        .and_then(|prices| prices.get(models.model(kind)))
    {
        let price = Price::from(*set);
        return Some(match kind {
            ProviderKind::Anthropic => price.cached_as_claude(&models.anthropic.model),
            _ => price,
        });
    }
    match kind {
        ProviderKind::Anthropic => acw_gateway::price::claude(&models.anthropic.model),
        ProviderKind::ClaudeCode => Some(Price::FREE),
        ProviderKind::OpenaiCompatible => acw_net::endpoint(&models.openai_compatible.base_url)
            .is_ok_and(|e| e.this_computer)
            .then_some(Price::FREE),
    }
}

/// Stops the geometry worker's calls of an AI turn (F-209). A running
/// kernel call cannot be stopped from outside, so the worker is killed
/// (architecture, "Runtime processes"); the next rebuild starts a fresh
/// one. Until the turn lets go, later calls fail at once, so a stopped
/// call does not start the worker again for its next part.
#[derive(Clone, Default)]
pub struct Halt(Arc<HaltInner>);

/// What cancels the running call of a geometry's worker.
type Cancel = Arc<dyn Fn() + Send + Sync>;

struct HaltInner {
    /// Whether the halt is held; a call that runs watches it.
    held: tokio::sync::watch::Sender<bool>,
    cancel: Mutex<Option<Cancel>>,
}

impl Default for HaltInner {
    fn default() -> Self {
        Self {
            held: tokio::sync::watch::Sender::new(false),
            cancel: Mutex::new(None),
        }
    }
}

impl Halt {
    /// What stops the worker's running call. The geometry connects it when
    /// it starts. A geometry set later, such as a test's, takes the place
    /// of the one before: it serves the projects opened from then on. A
    /// call of an earlier geometry still hears the halt, since each call
    /// watches it ([`Halt::until_held`]).
    pub fn connect(&self, cancel: impl Fn() + Send + Sync + 'static) {
        *self.0.cancel.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(cancel));
    }

    /// Stops the running call, and every call until [`Halt::release`].
    pub(crate) fn hold(&self) {
        self.0.held.send_replace(true);
        let cancel = self
            .0
            .cancel
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(cancel) = cancel {
            cancel();
        }
    }

    fn release(&self) {
        self.0.held.send_replace(false);
    }

    /// Whether calls fail at once: a stopped turn's call is under way.
    pub fn held(&self) -> bool {
        *self.0.held.borrow()
    }

    /// Ends once the halt is held, at once if it is. A call that started
    /// as the halt was taken waits on this, so the stop reaches it too.
    pub async fn until_held(&self) {
        let mut held = self.0.held.subscribe();
        // The sender lives in `self`, so the channel stays open.
        let _ = held.wait_for(|held| *held).await;
    }
}

/// One turn's stop and clock. It lives from the turn's first message until
/// the turn ends, through any wait for the user's click.
pub struct TurnControl {
    halt: Halt,
    /// Why the turn was stopped; the first cause stays.
    stopped: Mutex<Option<Cause>>,
    /// Set while a call or Verify of the turn runs.
    working: Mutex<bool>,
    clock: Mutex<Clock>,
    /// A program from outside gives the turn's replies (F-310).
    program: bool,
}

/// The time the turn has run, without its waits for the user.
#[derive(Default)]
struct Clock {
    used: Duration,
    /// When the turn went on last, while it runs.
    since: Option<Instant>,
    /// Counts each start and pause, so a timer set before one does
    /// nothing.
    epoch: u64,
}

impl TurnControl {
    pub fn new(halt: Halt) -> Arc<Self> {
        Self::of(halt, false)
    }

    /// The control of a turn whose replies a program from outside gives,
    /// with `program`.
    pub fn of(halt: Halt, program: bool) -> Arc<Self> {
        Arc::new(Self {
            halt,
            stopped: Mutex::new(None),
            working: Mutex::new(false),
            clock: Mutex::new(Clock::default()),
            program,
        })
    }

    /// Whether a program from outside gives the turn's replies.
    pub fn is_a_programs(&self) -> bool {
        self.program
    }

    /// Stops the turn for `cause`. A call or Verify that runs is cancelled
    /// in the worker, so the stop takes effect at once (F-209, NF-05).
    /// Answers whether this was the turn's first stop.
    pub fn stop(&self, cause: Cause) -> bool {
        {
            let mut stopped = self.stopped.lock().unwrap_or_else(PoisonError::into_inner);
            if stopped.is_some() {
                return false;
            }
            *stopped = Some(cause);
        }
        // Held while the worker is cancelled, so the work cannot end and
        // let go of the halt in between.
        let working = self.working.lock().unwrap_or_else(PoisonError::into_inner);
        if *working {
            self.halt.hold();
        }
        true
    }

    /// Why the turn was stopped, once it was.
    pub fn stopped(&self) -> Option<Cause> {
        *self.stopped.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `work`, a call or Verify of the turn, unless the turn was
    /// stopped first. A stop while it runs cancels it in the worker.
    pub fn work<T>(&self, work: impl FnOnce() -> T) -> Option<T> {
        {
            let mut working = self.working.lock().unwrap_or_else(PoisonError::into_inner);
            if self.stopped().is_some() {
                return None;
            }
            *working = true;
        }
        let out = work();
        let mut working = self.working.lock().unwrap_or_else(PoisonError::into_inner);
        *working = false;
        self.halt.release();
        Some(out)
    }

    /// The turn runs from `now`. Answers how much of `limit` is left and
    /// the epoch a timer for it holds; `None` when the clock runs already.
    pub fn run_clock(&self, limit: Duration, now: Instant) -> Option<(Duration, u64)> {
        let mut clock = self.clock.lock().unwrap_or_else(PoisonError::into_inner);
        if clock.since.is_some() {
            return None;
        }
        clock.since = Some(now);
        clock.epoch += 1;
        Some((limit.saturating_sub(clock.used), clock.epoch))
    }

    /// The turn waits for the user, or has ended: its clock stops, and a
    /// timer set before does nothing.
    pub fn pause_clock(&self, now: Instant) {
        let mut clock = self.clock.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(since) = clock.since.take() {
            clock.used += now.saturating_duration_since(since);
        }
        clock.epoch += 1;
    }

    /// Whether a timer set at `epoch` still counts.
    pub fn current(&self, epoch: u64) -> bool {
        self.clock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .epoch
            == epoch
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use acw_agent::Limit;

    use super::*;

    fn counted() -> (Halt, Arc<AtomicUsize>) {
        let halt = Halt::default();
        let cancels = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&cancels);
        halt.connect(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        (halt, cancels)
    }

    #[test]
    fn a_stop_cancels_the_work_that_runs_and_holds_the_worker_until_it_ends() {
        let (halt, cancels) = counted();
        let control = TurnControl::new(halt.clone());
        let ran = control.work(|| {
            assert!(control.stop(Cause::User));
            // The rest of the call fails at once, without a new worker.
            assert!(halt.held());
            7
        });
        assert_eq!(ran, Some(7));
        assert_eq!(cancels.load(Ordering::SeqCst), 1);
        assert!(!halt.held(), "the next turn's calls run");
        // A stopped turn starts no more work, and keeps its first cause.
        assert_eq!(control.work(|| 8), None);
        assert!(!control.stop(Cause::Limit(Limit::Time)));
        assert_eq!(control.stopped(), Some(Cause::User));
    }

    /// The review of PR 60: a call that starts as the halt is taken waits
    /// on it, so the stop reaches it even when the worker's cancel came
    /// before the call watched for it.
    #[test]
    fn a_call_hears_of_a_halt_taken_before_or_while_it_waits() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let (halt, _) = counted();
        let control = TurnControl::new(halt.clone());
        let waited = control.work(|| {
            assert!(control.stop(Cause::User));
            runtime.block_on(async {
                tokio::time::timeout(Duration::from_secs(1), halt.until_held()).await
            })
        });
        assert_eq!(waited, Some(Ok(())), "held before the wait");
        let halt = Halt::default();
        let control = TurnControl::new(halt.clone());
        let waited = control.work(|| {
            runtime.block_on(async {
                let wait = halt.until_held();
                tokio::pin!(wait);
                assert!(
                    tokio::time::timeout(Duration::from_millis(20), &mut wait)
                        .await
                        .is_err(),
                    "nothing holds it yet"
                );
                assert!(control.stop(Cause::User));
                tokio::time::timeout(Duration::from_secs(1), wait).await
            })
        });
        assert_eq!(waited, Some(Ok(())), "held while it waits");
        assert!(!halt.held());
    }

    /// The review of PR 87: a geometry set later, as a test sets its own
    /// worker, takes the stop's cancel; the earlier one no longer gets it.
    #[test]
    fn a_later_geometry_takes_the_halt_s_cancel() {
        let (halt, first) = counted();
        let second = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&second);
        halt.connect(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        let control = TurnControl::new(halt.clone());
        control.work(|| assert!(control.stop(Cause::User)));
        assert_eq!(first.load(Ordering::SeqCst), 0);
        assert_eq!(second.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_stop_between_calls_cancels_nothing() {
        let (halt, cancels) = counted();
        let control = TurnControl::new(halt.clone());
        assert_eq!(control.work(|| 1), Some(1));
        assert!(control.stop(Cause::User));
        assert_eq!(cancels.load(Ordering::SeqCst), 0);
        assert!(!halt.held());
    }

    #[test]
    fn a_model_s_price_comes_from_where_it_runs() {
        let mut models = ModelSettings::default();
        assert_eq!(price_of(&models), None, "no model picked");
        models.provider = Some(ProviderKind::Anthropic);
        assert_eq!(
            price_of(&models),
            acw_gateway::price::claude("claude-sonnet-5-5")
        );
        models.anthropic.model = "claude-unknown".into();
        assert_eq!(price_of(&models), None);
        models.provider = Some(ProviderKind::ClaudeCode);
        assert_eq!(price_of(&models), Some(Price::FREE));
        models.provider = Some(ProviderKind::OpenaiCompatible);
        assert_eq!(
            price_of(&models),
            Some(Price::FREE),
            "Ollama on this computer"
        );
        models.openai_compatible.base_url = "https://api.openai.com/v1".into();
        assert_eq!(price_of(&models), None);
    }

    /// F-305: the user's price goes over the built-in one and over "free".
    #[test]
    fn a_price_the_user_set_goes_first() {
        let mut models = ModelSettings::default();
        models.openai_compatible.model = "a-model".into();
        let set = crate::settings::PriceSettings {
            input_usd_per_mtok: 1.0,
            output_usd_per_mtok: 3.0,
        };
        // Claude's cached tokens keep their share of the input price.
        let claude = Price::flat(1.0, 3.0).cached_as_claude(&models.anthropic.model);
        assert!(claude.cache_read_usd_per_mtok < 1.0);
        for (kind, price) in [
            (ProviderKind::Anthropic, claude),
            (ProviderKind::OpenaiCompatible, Price::flat(1.0, 3.0)),
        ] {
            let model = models.model(kind).to_owned();
            models.prices_mut(kind).unwrap().insert(model, set);
            assert_eq!(price_at(&models, kind), Some(price));
        }
        // It holds for that model alone.
        models.anthropic.model = "claude-opus-5-5".into();
        assert_eq!(
            price_at(&models, ProviderKind::Anthropic),
            acw_gateway::price::claude("claude-opus-5-5")
        );
        assert_eq!(
            price_at(&models, ProviderKind::ClaudeCode),
            Some(Price::FREE)
        );
    }

    #[test]
    fn the_clock_counts_only_while_the_turn_runs() {
        let control = TurnControl::new(Halt::default());
        let start = Instant::now();
        let limit = Duration::from_secs(60);
        let (left, first) = control.run_clock(limit, start).unwrap();
        assert_eq!(left, limit);
        assert!(control.run_clock(limit, start).is_none(), "it runs already");
        control.pause_clock(start + Duration::from_secs(20));
        assert!(
            !control.current(first),
            "a paused turn's timer does nothing"
        );
        // Waiting for the user's click counts nothing.
        let (left, second) = control
            .run_clock(limit, start + Duration::from_secs(500))
            .unwrap();
        assert_eq!(left, Duration::from_secs(40));
        assert!(control.current(second));
    }
}
