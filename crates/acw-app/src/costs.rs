//! What the assistant's replies cost (F-305; docs/architecture.md,
//! "Gateway"): the ledger's totals per provider and project, the monthly
//! budgets, and the price of each adapter's model.
//!
//! The library database keeps the ledger, one row for each reply whose
//! provider reported its tokens. While the library cannot take a row, the
//! row waits here and still counts, and goes in with the next one. The
//! month is the calendar month in UTC.

use std::collections::BTreeMap;

use acw_agent::{Budget, Tally, WARN_SHARE};
use acw_gateway::Price;
use acw_store::{LedgerRow, LedgerTotal, Library};
use serde::Serialize;

use crate::settings::{ModelSettings, PriceSettings, ProviderKind};
use crate::workbench::Failure;

/// The costs slice.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CostsView {
    /// The month the providers' totals are of, such as `2026-12`, in UTC;
    /// `None` until the app has added them up.
    pub month: Option<String>,
    /// Each adapter, in the settings' order.
    pub providers: Vec<ProviderCostsView>,
    /// The open project over all its sessions on this computer.
    pub project: TotalView,
    /// Why the library cannot keep or read the ledger, until it can. The
    /// totals then hold only what the app counted since it started.
    pub error: Option<Failure>,
}

impl Default for CostsView {
    fn default() -> Self {
        Costs::default().view(&ModelSettings::default(), None)
    }
}

/// What one adapter's replies cost, and what they may.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProviderCostsView {
    /// `anthropic`, `claude_code` or `openai_compatible`.
    pub provider: &'static str,
    pub month: TotalView,
    /// Since the app started.
    pub since_start: TotalView,
    /// The budget for the month, if the user set one.
    pub budget: Option<BudgetView>,
    pub price: PriceView,
}

/// Tokens, and what they cost in US dollars.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct TotalView {
    pub tokens: u64,
    /// The cost of the replies with a known price.
    pub cost_usd: f64,
    /// The tokens of replies without a known price: `cost_usd` leaves
    /// them out.
    pub unpriced_tokens: u64,
}

impl From<Tally> for TotalView {
    fn from(tally: Tally) -> Self {
        Self {
            tokens: tally.tokens,
            cost_usd: tally.cost_usd,
            unpriced_tokens: tally.unpriced_tokens,
        }
    }
}

/// A provider's budget for the month, in US dollars.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct BudgetView {
    pub allowed_usd: f64,
    pub used_usd: f64,
    /// `ok`, `near` from [`WARN_SHARE`] of the budget on, or `reached`.
    pub state: &'static str,
}

/// What an adapter's model costs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PriceView {
    pub model: String,
    /// `set` by the user, `built_in`, `free`, or `unknown`.
    pub state: &'static str,
    /// The price in US dollars per million tokens; `None` when unknown.
    pub input_usd_per_mtok: Option<f64>,
    pub output_usd_per_mtok: Option<f64>,
    /// The higher built-in price of a long prompt, if the model has one.
    pub long_prompt: Option<LongPromptView>,
    /// Where a built-in price comes from, and when it was read.
    pub source: Option<&'static str>,
}

/// What a request whose prompt has more than `over_tokens` tokens costs.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct LongPromptView {
    pub over_tokens: u64,
    pub input_usd_per_mtok: f64,
    pub output_usd_per_mtok: f64,
}

/// The ledger's totals, and the rows the library has not taken yet.
#[derive(Debug, Default)]
pub struct Costs {
    /// The month `providers` is of.
    month: Option<String>,
    /// What the library holds for that month, by provider.
    providers: BTreeMap<String, Tally>,
    /// The open project's folder, and what the library holds for it.
    project: Option<(String, Tally)>,
    /// The rows the library could not take, oldest first.
    waiting: Vec<LedgerRow>,
    /// What each provider's replies cost since the app started.
    since_start: BTreeMap<String, Tally>,
    error: Option<Failure>,
}

/// `2026-12` of `2026-12-22T13:28:43Z`.
fn month_of(at: &str) -> &str {
    at.get(..7).unwrap_or(at)
}

fn tally(total: LedgerTotal) -> Tally {
    Tally {
        tokens: total.tokens,
        cost_usd: total.cost_usd,
        unpriced_tokens: total.unpriced_tokens,
    }
}

fn add(to: &mut Tally, row: &LedgerRow) {
    to.add(
        row.input_tokens.saturating_add(row.output_tokens),
        row.cost_usd,
    );
}

fn unavailable(why: impl std::fmt::Display) -> Failure {
    Failure::new(
        "library",
        format!("the library database cannot keep the cost ledger: {why}"),
    )
}

impl Costs {
    /// Hands the library the rows that wait, and adds up the month of `at`
    /// and the project in the folder `project`. Another app instance may
    /// have added rows since the last time.
    pub fn refresh(&mut self, library: Result<&Library, &str>, project: Option<&str>, at: &str) {
        let month = month_of(at);
        if self.month.as_deref() != Some(month) {
            self.month = Some(month.to_owned());
            self.providers.clear();
        }
        // Another project's total never stands for this one's.
        if self.project.as_ref().map(|(folder, _)| folder.as_str()) != project {
            self.project = project.map(|folder| (folder.to_owned(), Tally::default()));
        }
        self.error = self.read(library, month).err();
    }

    fn read(&mut self, library: Result<&Library, &str>, month: &str) -> Result<(), Failure> {
        let library = library.map_err(unavailable)?;
        let mut kept = Ok(());
        while let Some(row) = self.waiting.first() {
            kept = library.add_ledger_row(row);
            if kept.is_err() {
                break;
            }
            // The row counts here until the totals are read again, which
            // may fail.
            let row = self.waiting.remove(0);
            self.count_kept(&row);
        }
        // The library can still be read while it takes no row.
        self.providers = library
            .ledger_month(month)
            .map_err(unavailable)?
            .into_iter()
            .map(|(provider, total)| (provider, tally(total)))
            .collect();
        if let Some((folder, total)) = &mut self.project {
            *total = tally(library.ledger_project(folder).map_err(unavailable)?);
        }
        kept.map_err(unavailable)
    }

    /// Adds a row the library took to the totals it belongs to.
    fn count_kept(&mut self, row: &LedgerRow) {
        if Some(month_of(&row.at)) == self.month.as_deref() {
            add(self.providers.entry(row.provider.clone()).or_default(), row);
        }
        if let Some((folder, total)) = &mut self.project
            && *folder == row.project
        {
            add(total, row);
        }
    }

    /// Whether the month the totals are of has ended by `at`.
    pub fn month_ended(&self, at: &str) -> bool {
        self.month
            .as_deref()
            .is_some_and(|month| month != month_of(at))
    }

    /// Adds a reply to the ledger. `project` is the open project's folder:
    /// a reply can end after its own project closed.
    pub fn record(
        &mut self,
        library: Result<&Library, &str>,
        row: LedgerRow,
        project: Option<&str>,
    ) {
        add(
            self.since_start.entry(row.provider.clone()).or_default(),
            &row,
        );
        let at = row.at.clone();
        self.waiting.push(row);
        self.refresh(library, project, &at);
    }

    /// What `provider`'s replies in the month cost, with the rows the
    /// library has not taken.
    pub(crate) fn month(&self, provider: &str) -> Tally {
        let mut total = self.providers.get(provider).copied().unwrap_or_default();
        for row in &self.waiting {
            if row.provider == provider && Some(month_of(&row.at)) == self.month.as_deref() {
                add(&mut total, row);
            }
        }
        total
    }

    /// The budget that holds the model in use, whose tokens cost `price`,
    /// with what its month has cost (F-305). `None` without a budget, and
    /// for a model that costs nothing.
    pub fn budget(&self, models: &ModelSettings, price: Option<Price>) -> Option<Budget> {
        let kind = models.provider?;
        let allowed_usd = models.monthly_budget_usd(kind)?;
        (price != Some(Price::FREE)).then(|| Budget {
            allowed_usd,
            used_usd: self.month(kind.name()).cost_usd,
        })
    }

    /// The slice. `project` is the open project's folder.
    pub fn view(&self, models: &ModelSettings, project: Option<&str>) -> CostsView {
        let mut of_project = match &self.project {
            Some((folder, total)) if Some(folder.as_str()) == project => *total,
            _ => Tally::default(),
        };
        for row in &self.waiting {
            if Some(row.project.as_str()) == project {
                add(&mut of_project, row);
            }
        }
        CostsView {
            month: self.month.clone(),
            providers: [
                ProviderKind::ClaudeCode,
                ProviderKind::Anthropic,
                ProviderKind::OpenaiCompatible,
            ]
            .into_iter()
            .map(|kind| {
                let month = self.month(kind.name());
                ProviderCostsView {
                    provider: kind.name(),
                    month: month.into(),
                    since_start: self
                        .since_start
                        .get(kind.name())
                        .copied()
                        .unwrap_or_default()
                        .into(),
                    budget: models
                        .monthly_budget_usd(kind)
                        .map(|allowed| budget_view(allowed, month.cost_usd)),
                    price: price_view(models, kind),
                }
            })
            .collect(),
            project: if project.is_some() {
                of_project.into()
            } else {
                TotalView::default()
            },
            error: self.error.clone(),
        }
    }
}

fn budget_view(allowed_usd: f64, used_usd: f64) -> BudgetView {
    BudgetView {
        allowed_usd,
        used_usd,
        state: if used_usd >= allowed_usd {
            "reached"
        } else if used_usd >= allowed_usd * WARN_SHARE {
            "near"
        } else {
            "ok"
        },
    }
}

fn price_view(models: &ModelSettings, kind: ProviderKind) -> PriceView {
    let model = models.model(kind).to_owned();
    let set = models
        .prices(kind)
        .is_some_and(|prices| prices.contains_key(&model));
    let price = crate::turn::price_at(models, kind);
    let state = match price {
        _ if set => "set",
        Some(Price::FREE) => "free",
        Some(_) => "built_in",
        None => "unknown",
    };
    PriceView {
        model,
        state,
        input_usd_per_mtok: price.map(|p| p.input_usd_per_mtok),
        output_usd_per_mtok: price.map(|p| p.output_usd_per_mtok),
        long_prompt: price
            .and_then(|p| p.long_prompt)
            .map(|long| LongPromptView {
                over_tokens: long.over_tokens,
                input_usd_per_mtok: long.input_usd_per_mtok,
                output_usd_per_mtok: long.output_usd_per_mtok,
            }),
        source: (state == "built_in").then_some(acw_gateway::price::SOURCE),
    }
}

/// The adapter `provider` names, if its replies can cost money.
fn paid(provider: &str, code: &'static str) -> Result<ProviderKind, Failure> {
    match ProviderKind::named(provider) {
        Some(ProviderKind::ClaudeCode) => Err(Failure::new(
            code,
            "Claude on the user's plan costs nothing per token",
        )),
        Some(kind) => Ok(kind),
        None => Err(Failure::new(
            "model_invalid",
            format!("\"{provider}\" is not a provider the app has an adapter for"),
        )),
    }
}

/// `settings` with the price of `provider`'s model `model` set to `price`,
/// or back to the built-in one with `None` (F-305).
pub fn set_price(
    settings: &ModelSettings,
    provider: &str,
    model: &str,
    price: Option<PriceSettings>,
) -> Result<ModelSettings, Failure> {
    let kind = paid(provider, "price_invalid")?;
    let model = crate::models::checked_model(model)?;
    let mut settings = settings.clone();
    if let Some(prices) = settings.prices_mut(kind) {
        match price {
            Some(price) => prices.insert(model, price.checked()?),
            None => prices.remove(&model),
        };
    }
    Ok(settings)
}

/// `settings` with `provider`'s budget for a month set to `usd`, or none
/// with `None` (F-305).
pub fn set_budget(
    settings: &ModelSettings,
    provider: &str,
    usd: Option<f64>,
) -> Result<ModelSettings, Failure> {
    let kind = paid(provider, "budget_invalid")?;
    let usd = usd.map(crate::settings::checked_budget).transpose()?;
    let mut settings = settings.clone();
    settings.set_monthly_budget_usd(kind, usd);
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DECEMBER: &str = "2026-12-22T13:28:43Z";

    fn row(at: &str, provider: &str, project: &str, cost: Option<f64>) -> LedgerRow {
        LedgerRow {
            at: at.into(),
            provider: provider.into(),
            model: "a-model".into(),
            project: project.into(),
            input_tokens: 900,
            output_tokens: 100,
            cost_usd: cost,
        }
    }

    fn of(costs: &Costs, provider: &str) -> ProviderCostsView {
        costs
            .view(&ModelSettings::default(), Some("/car"))
            .providers
            .into_iter()
            .find(|p| p.provider == provider)
            .unwrap()
    }

    #[test]
    fn a_reply_counts_for_its_provider_s_month_and_its_project() {
        let library = Library::in_memory().unwrap();
        library
            .add_ledger_row(&row(
                "2026-12-01T00:00:00Z",
                "anthropic",
                "/other",
                Some(1.0),
            ))
            .unwrap();
        library
            .add_ledger_row(&row("2026-11-30T23:00:00Z", "anthropic", "/car", Some(4.0)))
            .unwrap();
        let mut costs = Costs::default();
        costs.refresh(Ok(&library), Some("/car"), DECEMBER);
        let mut record = |row| costs.record(Ok(&library), row, Some("/car"));
        record(row(DECEMBER, "anthropic", "/car", Some(0.5)));
        record(row(DECEMBER, "openai_compatible", "/car", None));
        let view = costs.view(&ModelSettings::default(), Some("/car"));
        assert_eq!(view.error, None);
        assert_eq!(view.month.as_deref(), Some("2026-12"));
        assert_eq!(
            view.project,
            TotalView {
                tokens: 3_000,
                cost_usd: 4.5,
                unpriced_tokens: 1_000,
            }
        );
        let anthropic = of(&costs, "anthropic");
        assert_eq!(anthropic.month.cost_usd, 1.5);
        // What the app started with is not this session's.
        assert_eq!(anthropic.since_start.cost_usd, 0.5);
        assert_eq!(of(&costs, "openai_compatible").month.unpriced_tokens, 1_000);
        assert_eq!(of(&costs, "claude_code").month, TotalView::default());
        // Closed, no project's total shows. A new month starts at zero.
        assert_eq!(
            costs.view(&ModelSettings::default(), None).project,
            TotalView::default()
        );
        let january = "2027-01-01T00:00:00Z";
        assert!(!costs.month_ended(DECEMBER));
        assert!(costs.month_ended(january));
        costs.refresh(Ok(&library), Some("/car"), january);
        assert!(!costs.month_ended(january));
        assert_eq!(of(&costs, "anthropic").month, TotalView::default());
        assert_eq!(of(&costs, "anthropic").since_start.cost_usd, 0.5);
    }

    #[test]
    fn rows_the_library_cannot_take_still_count_and_go_in_later() {
        let mut costs = Costs::default();
        for _ in 0..2 {
            costs.record(
                Err("it is not open"),
                row(DECEMBER, "anthropic", "/car", Some(0.5)),
                Some("/car"),
            );
        }
        let view = costs.view(&ModelSettings::default(), Some("/car"));
        let error = view.error.unwrap();
        assert_eq!(error.code, "library");
        assert!(error.detail.ends_with("it is not open"), "{}", error.detail);
        assert_eq!(view.project.cost_usd, 1.0);
        assert_eq!(of(&costs, "anthropic").month.cost_usd, 1.0);

        let library = Library::in_memory().unwrap();
        costs.refresh(Ok(&library), Some("/car"), DECEMBER);
        let view = costs.view(&ModelSettings::default(), Some("/car"));
        assert_eq!(view.error, None);
        assert_eq!(view.project.cost_usd, 1.0, "each row counts once");
        assert_eq!(library.ledger_project("/car").unwrap().cost_usd, 1.0);
        assert!(costs.waiting.is_empty());
    }

    /// The library took the row, but the totals could not be read again:
    /// the row still counts where it belongs.
    #[test]
    fn a_row_the_library_took_counts_before_the_totals_are_read_again() {
        let library = Library::in_memory().unwrap();
        let mut costs = Costs::default();
        costs.refresh(Ok(&library), Some("/car"), DECEMBER);
        costs.count_kept(&row(DECEMBER, "anthropic", "/car", Some(0.5)));
        costs.count_kept(&row(DECEMBER, "anthropic", "/other", Some(0.25)));
        costs.count_kept(&row("2026-11-30T23:00:00Z", "anthropic", "/car", Some(4.0)));
        assert_eq!(of(&costs, "anthropic").month.cost_usd, 0.75);
        let view = costs.view(&ModelSettings::default(), Some("/car"));
        assert_eq!(view.project.cost_usd, 4.5);
    }

    #[test]
    fn a_budget_holds_a_model_that_costs_money() {
        let library = Library::in_memory().unwrap();
        let mut costs = Costs::default();
        let used = row(DECEMBER, "anthropic", "/car", Some(8.0));
        costs.record(Ok(&library), used, None);
        let mut models = ModelSettings::default();
        let price = Some(Price::flat(2.0, 10.0));
        assert_eq!(costs.budget(&models, price), None, "no model picked");
        models.provider = Some(ProviderKind::Anthropic);
        assert_eq!(costs.budget(&models, price), None, "no budget set");
        let state = |models: &ModelSettings| {
            costs.view(models, None).providers[1]
                .budget
                .map(|b| b.state)
        };
        assert_eq!(state(&models), None);
        for (allowed, says) in [(10.5, "ok"), (10.0, "near"), (8.0, "reached")] {
            models = set_budget(&models, "anthropic", Some(allowed)).unwrap();
            assert_eq!(state(&models), Some(says), "{allowed}");
        }
        let budget = Some(Budget {
            allowed_usd: 8.0,
            used_usd: 8.0,
        });
        assert_eq!(costs.budget(&models, price), budget);
        // A model of unknown price costs something; a free one does not.
        assert_eq!(costs.budget(&models, None), budget);
        assert_eq!(costs.budget(&models, Some(Price::FREE)), None);
        // Each provider has its own.
        models.provider = Some(ProviderKind::OpenaiCompatible);
        assert_eq!(costs.budget(&models, price), None);
        models = set_budget(&models, "anthropic", None).unwrap();
        assert_eq!(state(&models), None);
    }

    #[test]
    fn a_price_is_the_user_s_the_built_in_one_free_or_unknown() {
        let mut models = ModelSettings::default();
        models.anthropic.model = "claude-haiku-5-5".into();
        let built_in = price_view(&models, ProviderKind::Anthropic);
        assert_eq!(built_in.state, "built_in");
        assert_eq!(built_in.input_usd_per_mtok, Some(0.10));
        assert_eq!(built_in.long_prompt.unwrap().over_tokens, 100_000);
        assert_eq!(built_in.source, Some(acw_gateway::price::SOURCE));
        assert_eq!(price_view(&models, ProviderKind::ClaudeCode).state, "free");

        let price = PriceSettings {
            input_usd_per_mtok: 3.0,
            output_usd_per_mtok: 9.0,
        };
        let changed = set_price(&models, "anthropic", "claude-haiku-5-5", Some(price)).unwrap();
        let set = price_view(&changed, ProviderKind::Anthropic);
        assert_eq!((set.state, set.output_usd_per_mtok), ("set", Some(9.0)));
        assert_eq!((set.long_prompt, set.source), (None, None));
        assert_eq!(
            set_price(&changed, "anthropic", "claude-haiku-5-5", None).unwrap(),
            models
        );

        models.openai_compatible.base_url = "https://api.openai.com/v1".into();
        models.openai_compatible.model = "a-model".into();
        let unknown = price_view(&models, ProviderKind::OpenaiCompatible);
        assert_eq!(
            (unknown.state, unknown.input_usd_per_mtok),
            ("unknown", None)
        );
    }

    #[test]
    fn a_price_or_budget_out_of_range_or_for_the_plan_is_refused() {
        let models = ModelSettings::default();
        let price = |input| {
            Some(PriceSettings {
                input_usd_per_mtok: input,
                output_usd_per_mtok: 1.0,
            })
        };
        for (provider, model, price, code) in [
            ("anthropic", "m", price(-1.0), "price_invalid"),
            ("anthropic", "m", price(f64::NAN), "price_invalid"),
            ("anthropic", "", price(1.0), "model_invalid"),
            ("claude_code", "m", price(1.0), "price_invalid"),
            ("ollama", "m", price(1.0), "model_invalid"),
        ] {
            let err = set_price(&models, provider, model, price).unwrap_err();
            assert_eq!(err.code, code, "{provider} {model}");
        }
        for (provider, usd, code) in [
            ("anthropic", 0.0, "budget_invalid"),
            ("anthropic", f64::INFINITY, "budget_invalid"),
            ("claude_code", 5.0, "budget_invalid"),
            ("ollama", 5.0, "model_invalid"),
        ] {
            let err = set_budget(&models, provider, Some(usd)).unwrap_err();
            assert_eq!(err.code, code, "{provider} {usd}");
        }
    }
}
