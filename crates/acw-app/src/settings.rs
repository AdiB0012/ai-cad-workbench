//! The app's own settings, apart from any project: `settings.json` in the
//! app's config folder (docs/architecture.md, "Files"). Local-only mode
//! (F-304), the model the assistant uses (F-300, F-313), what the user
//! set by hand of what each model can do (F-302), the limits of an AI turn
//! (F-209), whether the assistant looks at pictures of what it built
//! (F-206), the prices and monthly budgets the user set (F-305), the
//! printer new projects start with (F-500), the first-run guide (NF-18),
//! the slicer that opens the user's parts (F-509), what filament costs and
//! whether parts are sliced in the background (F-510), whether programs from
//! outside may connect (F-310), and how the user left the window and its
//! panels live here. No secret does: keys stay in the OS keychain (F-306).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use acw_agent::Mode;
use serde::{Deserialize, Serialize};

use crate::first_run::FirstRun;
use crate::outside::SlicerChoice;
use crate::splitting::SplitMode;
use crate::window::WindowPlace;
use crate::workbench::Failure;

/// The settings file's name in the app's config folder.
pub const FILE: &str = "settings.json";

/// Where a settings file the app could not read is set aside before the
/// first save after it, so nothing in it is lost, such as the settings of
/// a newer version of the app.
pub const SET_ASIDE: &str = "settings.unreadable.json";

/// The version of the file's layout. Version 1 had no models, version 2
/// no Claude subscription, version 3 no capabilities set by hand, version
/// 4 no turn limits, version 5 no prices or budgets, version 6 no printer,
/// version 7 no first-run guide, version 8 no slicer, version 9 no switch
/// for the assistant's pictures, version 10 no folded sections, version 11
/// no window and no panel sizes, version 12 no filament prices, version 13
/// no programs from outside, version 14 no switch for how the assistant
/// works and version 15 no split mode; each reads as version 16 with the
/// defaults of what it lacked.
const SCHEMA_VERSION: u32 = 16;

/// The app's own settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppSettings {
    pub schema_version: u32,
    /// No network traffic except to this computer (F-304).
    pub local_only: bool,
    /// The model the assistant uses, and each adapter's settings (F-300).
    #[serde(default)]
    pub models: ModelSettings,
    /// The limits of one AI turn (F-209). Missing from files before
    /// version 5, which read with the defaults.
    #[serde(default)]
    pub limits: LimitSettings,
    /// Whether the assistant looks at pictures of what it built before it
    /// says done (F-206). Missing from files before version 10: it does.
    #[serde(default = "yes")]
    pub looks_at_pictures: bool,
    /// Whether the assistant builds a plan in one piece, or alone in stages,
    /// or picks by the plan (F-215). Missing from files before version 15.
    #[serde(default)]
    pub mode: Mode,
    /// The id of the printer new projects start with (F-500). `None` until
    /// the user picks one, and in files before version 7.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printer: Option<String>,
    /// The first-run guide (spec section 7, "First run"). `None` in files
    /// before version 8 and in an app that never showed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_run: Option<FirstRun>,
    /// The slicer the user picked to open parts in (F-509). `None` until
    /// then, and in files before version 9: the first one found opens them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slicer: Option<SlicerChoice>,
    /// How the user left the panels. Missing until they fold a section or
    /// resize a panel, and from files before version 11: every section is
    /// open.
    #[serde(default, skip_serializing_if = "PanelSettings::is_first")]
    pub panel: PanelSettings,
    /// Where the window was last. `None` until it has been open once, and
    /// in files before version 12.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowPlace>,
    /// What filament costs, and whether parts are sliced in the background
    /// (F-510). Missing until the user changes one, and from files before
    /// version 13.
    #[serde(default, skip_serializing_if = "PrintingSettings::is_first")]
    pub printing: PrintingSettings,
    /// Whether programs from outside, such as the user's Claude Code, may
    /// connect and work in the app (F-310, NF-15). Off until the user turns
    /// it on, and in files before version 14.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outside_programs: bool,
    /// What the app does when a part is too big for its printer (F-804).
    /// Missing until the user picks one, and from files before version 16:
    /// it asks.
    #[serde(default, skip_serializing_if = "SplitMode::is_first")]
    pub split: SplitMode,
}

/// What a print costs, and whether the slicer works its time out by itself
/// (F-510).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrintingSettings {
    /// Whether the app runs the slicer in the background on each part that
    /// changed.
    pub slices: bool,
    /// The currency of the prices, as an ISO 4217 code, such as `EUR`.
    pub currency: String,
    /// What a kilogram costs, by the material's id. A material the user
    /// entered no price for has none: the app ships no prices.
    pub prices_per_kg: BTreeMap<String, f64>,
}

impl Default for PrintingSettings {
    fn default() -> Self {
        Self {
            slices: true,
            currency: "EUR".into(),
            prices_per_kg: BTreeMap::new(),
        }
    }
}

/// The range a kilogram's price takes. A currency with small units, such as
/// the yen, needs large numbers.
pub const PRICE_PER_KG: std::ops::RangeInclusive<f64> = 0.0..=1_000_000.0;

impl PrintingSettings {
    /// Whether the user changed nothing.
    fn is_first(&self) -> bool {
        *self == Self::default()
    }

    /// What `grams` of `material` cost, if the user entered its price.
    pub fn cost(&self, material: &str, grams: f64) -> Option<crate::slicing::Cost> {
        let price = self.prices_per_kg.get(material)?;
        Some(crate::slicing::Cost {
            amount: price * grams / 1000.0,
            currency: self.currency.clone(),
        })
    }

    /// The settings, if every price lies in its range and the currency is a
    /// code; else why not.
    pub fn checked(self) -> Result<Self, Failure> {
        let invalid = |detail: String| Err(Failure::new("price_invalid", detail));
        if self.currency.len() != 3 || !self.currency.bytes().all(|b| b.is_ascii_uppercase()) {
            return invalid("a currency is a code of three letters, such as EUR".into());
        }
        // NaN lies in no range.
        if !self
            .prices_per_kg
            .values()
            .all(|price| PRICE_PER_KG.contains(price))
        {
            return invalid(format!(
                "a kilogram takes a price of {} to {}",
                PRICE_PER_KG.start(),
                PRICE_PER_KG.end()
            ));
        }
        Ok(self)
    }
}

fn yes() -> bool {
    true
}

/// How the user left the panels (spec section 7, "Layout").
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelSettings {
    /// The sections of the project panel that are folded away.
    #[serde(default)]
    pub closed: BTreeSet<Section>,
    /// The size of each panel the user resized, in CSS pixels: the width
    /// of a side panel, the height of the bottom panel's list. The window
    /// keeps them within its own limits. Missing from files before version
    /// 12.
    #[serde(default)]
    pub sizes: BTreeMap<Panel, u32>,
}

impl PanelSettings {
    /// Whether the panels are as the app first shows them.
    fn is_first(&self) -> bool {
        *self == Self::default()
    }
}

/// A panel the user can resize.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Panel {
    Project,
    Assistant,
    Checks,
}

/// A section of the project panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Layout,
    Parts,
    Components,
    Features,
    Prints,
    Parameters,
    Imports,
    Decisions,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            local_only: false,
            models: ModelSettings::default(),
            limits: LimitSettings::default(),
            looks_at_pictures: true,
            mode: Mode::default(),
            printer: None,
            first_run: None,
            slicer: None,
            panel: PanelSettings::default(),
            window: None,
            printing: PrintingSettings::default(),
            outside_programs: false,
            split: SplitMode::default(),
        }
    }
}

impl AppSettings {
    /// Whether the file's layout version is one the app reads, and the file
    /// holds nothing its version did not have. An older file cannot name
    /// what only a newer one knows.
    fn fits_its_version(&self) -> bool {
        let models = &self.models;
        let v = self.schema_version;
        (1..=SCHEMA_VERSION).contains(&v)
            && (v >= 2 || *models == ModelSettings::default())
            && (v >= 3 || models.claude_code == ClaudeCodeSettings::default())
            && (v >= 4 || models.sets_no_capabilities())
            && (v >= 5 || self.limits == LimitSettings::default())
            && (v >= 6 || models.sets_no_costs())
            && (v >= 7 || self.printer.is_none())
            && (v >= 8 || self.first_run.is_none())
            && (v >= 9 || self.slicer.is_none())
            && (v >= 10 || self.looks_at_pictures)
            && (v >= 11 || self.panel.closed.is_empty())
            && (v >= 12 || (self.panel.sizes.is_empty() && self.window.is_none()))
            && (v >= 13 || self.printing == PrintingSettings::default())
            && (v >= 14 || !self.outside_programs)
            && (v >= 15 || self.mode == Mode::default())
            && (v >= 16 || self.split.is_first())
    }
}

/// The limits of one AI turn, as the user sets them (F-209).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimitSettings {
    pub tool_calls: u32,
    pub minutes: u32,
    pub tokens: u64,
    pub cost_usd: f64,
}

impl Default for LimitSettings {
    fn default() -> Self {
        Self::from(acw_agent::Limits::DEFAULT)
    }
}

impl From<acw_agent::Limits> for LimitSettings {
    fn from(limits: acw_agent::Limits) -> Self {
        Self {
            tool_calls: limits.tool_calls,
            minutes: limits.minutes,
            tokens: limits.tokens,
            cost_usd: limits.cost_usd,
        }
    }
}

impl From<LimitSettings> for acw_agent::Limits {
    fn from(limits: LimitSettings) -> Self {
        Self {
            tool_calls: limits.tool_calls,
            minutes: limits.minutes,
            tokens: limits.tokens,
            cost_usd: limits.cost_usd,
        }
    }
}

/// The range each limit takes: from a turn that can do something to one
/// that cannot run away.
pub const TOOL_CALLS: std::ops::RangeInclusive<u32> = 1..=acw_agent::MAX_TOOL_CALLS;
pub const MINUTES: std::ops::RangeInclusive<u32> = 1..=240;
pub const TOKENS: std::ops::RangeInclusive<u64> = 1_000..=acw_agent::MAX_TURN_TOKENS;
pub const COST_USD: std::ops::RangeInclusive<f64> = 0.01..=1_000.0;

impl LimitSettings {
    /// The limits, if each lies in its range; else why not.
    pub fn checked(self) -> Result<Self, Failure> {
        let invalid = |detail: String| Err(Failure::new("limits_invalid", detail));
        if !TOOL_CALLS.contains(&self.tool_calls) {
            return invalid(format!(
                "tool calls take {} to {}",
                TOOL_CALLS.start(),
                TOOL_CALLS.end()
            ));
        }
        if !MINUTES.contains(&self.minutes) {
            return invalid(format!(
                "minutes take {} to {}",
                MINUTES.start(),
                MINUTES.end()
            ));
        }
        if !TOKENS.contains(&self.tokens) {
            return invalid(format!(
                "tokens take {} to {}",
                TOKENS.start(),
                TOKENS.end()
            ));
        }
        // NaN lies in no range.
        if !COST_USD.contains(&self.cost_usd) {
            return invalid(format!(
                "the cost takes {} to {} US dollars",
                COST_USD.start(),
                COST_USD.end()
            ));
        }
        Ok(self)
    }
}

/// An R1 adapter (F-300, F-313), named as the keychain files its key and
/// the connection log its requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Anthropic,
    /// Claude on the user's own plan, through their Claude Code (AD-22).
    ClaudeCode,
    OpenaiCompatible,
}

impl ProviderKind {
    /// The adapter's name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Anthropic => acw_gateway::anthropic::PROVIDER,
            Self::ClaudeCode => acw_gateway::claude_code::PROVIDER,
            Self::OpenaiCompatible => acw_gateway::openai::PROVIDER,
        }
    }

    /// The adapter named `name`, if it is one.
    pub fn named(name: &str) -> Option<Self> {
        [Self::Anthropic, Self::ClaudeCode, Self::OpenaiCompatible]
            .into_iter()
            .find(|kind| kind.name() == name)
    }
}

/// Which adapter the assistant uses, and what each one reaches. Each
/// adapter keeps its own, so switching back and forth keeps both (UC-08).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelSettings {
    /// The adapter in use; none until the user picks one.
    pub provider: Option<ProviderKind>,
    pub anthropic: AnthropicSettings,
    /// Missing from version 2 files, which read with the default.
    #[serde(default)]
    pub claude_code: ClaudeCodeSettings,
    pub openai_compatible: OpenAiSettings,
}

impl Default for ModelSettings {
    fn default() -> Self {
        Self {
            provider: None,
            anthropic: AnthropicSettings {
                model: acw_gateway::anthropic::DEFAULT_MODEL.into(),
                capabilities: BTreeMap::new(),
                prices: BTreeMap::new(),
                monthly_budget_usd: None,
            },
            claude_code: ClaudeCodeSettings::default(),
            openai_compatible: OpenAiSettings {
                base_url: acw_gateway::openai::DEFAULT_BASE_URL.into(),
                model: String::new(),
                capabilities: BTreeMap::new(),
                prices: BTreeMap::new(),
                monthly_budget_usd: None,
            },
        }
    }
}

impl ModelSettings {
    /// What the user set by hand for `kind`'s models, by model id.
    pub fn capabilities(&self, kind: ProviderKind) -> &BTreeMap<String, CapabilitySettings> {
        match kind {
            ProviderKind::Anthropic => &self.anthropic.capabilities,
            ProviderKind::ClaudeCode => &self.claude_code.capabilities,
            ProviderKind::OpenaiCompatible => &self.openai_compatible.capabilities,
        }
    }

    /// The same, to change.
    pub fn capabilities_mut(
        &mut self,
        kind: ProviderKind,
    ) -> &mut BTreeMap<String, CapabilitySettings> {
        match kind {
            ProviderKind::Anthropic => &mut self.anthropic.capabilities,
            ProviderKind::ClaudeCode => &mut self.claude_code.capabilities,
            ProviderKind::OpenaiCompatible => &mut self.openai_compatible.capabilities,
        }
    }

    /// The model `kind`'s adapter reaches.
    pub fn model(&self, kind: ProviderKind) -> &str {
        match kind {
            ProviderKind::Anthropic => &self.anthropic.model,
            ProviderKind::ClaudeCode => &self.claude_code.model,
            ProviderKind::OpenaiCompatible => &self.openai_compatible.model,
        }
    }

    /// Whether the user set nothing by hand for any model.
    fn sets_no_capabilities(&self) -> bool {
        [
            ProviderKind::Anthropic,
            ProviderKind::ClaudeCode,
            ProviderKind::OpenaiCompatible,
        ]
        .into_iter()
        .all(|kind| self.capabilities(kind).is_empty())
    }

    /// The prices the user set for `kind`'s models, by model id (F-305).
    /// Claude on the plan costs nothing per token, so it has none.
    pub fn prices(&self, kind: ProviderKind) -> Option<&BTreeMap<String, PriceSettings>> {
        match kind {
            ProviderKind::Anthropic => Some(&self.anthropic.prices),
            ProviderKind::ClaudeCode => None,
            ProviderKind::OpenaiCompatible => Some(&self.openai_compatible.prices),
        }
    }

    /// The same, to change.
    pub fn prices_mut(
        &mut self,
        kind: ProviderKind,
    ) -> Option<&mut BTreeMap<String, PriceSettings>> {
        match kind {
            ProviderKind::Anthropic => Some(&mut self.anthropic.prices),
            ProviderKind::ClaudeCode => None,
            ProviderKind::OpenaiCompatible => Some(&mut self.openai_compatible.prices),
        }
    }

    /// What `kind`'s replies may cost in a month, in US dollars, if the
    /// user set a budget (F-305).
    pub fn monthly_budget_usd(&self, kind: ProviderKind) -> Option<f64> {
        match kind {
            ProviderKind::Anthropic => self.anthropic.monthly_budget_usd,
            ProviderKind::ClaudeCode => None,
            ProviderKind::OpenaiCompatible => self.openai_compatible.monthly_budget_usd,
        }
    }

    /// Sets or removes the monthly budget of an adapter whose replies cost
    /// money. Claude on the plan takes none.
    pub fn set_monthly_budget_usd(&mut self, kind: ProviderKind, budget: Option<f64>) {
        match kind {
            ProviderKind::Anthropic => self.anthropic.monthly_budget_usd = budget,
            ProviderKind::ClaudeCode => {}
            ProviderKind::OpenaiCompatible => self.openai_compatible.monthly_budget_usd = budget,
        }
    }

    /// Whether the user set no price and no budget.
    fn sets_no_costs(&self) -> bool {
        [ProviderKind::Anthropic, ProviderKind::OpenaiCompatible]
            .into_iter()
            .all(|kind| {
                self.prices(kind).is_none_or(BTreeMap::is_empty)
                    && self.monthly_budget_usd(kind).is_none()
            })
    }

    /// Whether every price and budget lies in its range; else why not.
    fn check_costs(&self) -> Result<(), Failure> {
        for kind in [ProviderKind::Anthropic, ProviderKind::OpenaiCompatible] {
            for price in self.prices(kind).into_iter().flat_map(BTreeMap::values) {
                price.checked()?;
            }
            if let Some(budget) = self.monthly_budget_usd(kind) {
                checked_budget(budget)?;
            }
        }
        Ok(())
    }
}

/// What a million tokens of a model cost, as the user set it (F-305). It
/// goes over the built-in price.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriceSettings {
    pub input_usd_per_mtok: f64,
    pub output_usd_per_mtok: f64,
}

/// The range of a price the user sets, in US dollars per million tokens.
pub const PRICE_USD: std::ops::RangeInclusive<f64> = 0.0..=10_000.0;

/// The range of a monthly budget, in US dollars.
pub const BUDGET_USD: std::ops::RangeInclusive<f64> = 0.01..=100_000.0;

impl PriceSettings {
    /// The price, if both numbers lie in their range; else why not.
    pub fn checked(self) -> Result<Self, Failure> {
        // NaN lies in no range.
        if PRICE_USD.contains(&self.input_usd_per_mtok)
            && PRICE_USD.contains(&self.output_usd_per_mtok)
        {
            return Ok(self);
        }
        Err(Failure::new(
            "price_invalid",
            format!(
                "a price takes {} to {} US dollars per million tokens",
                PRICE_USD.start(),
                PRICE_USD.end()
            ),
        ))
    }
}

/// A monthly budget, if it lies in its range; else why not.
pub fn checked_budget(usd: f64) -> Result<f64, Failure> {
    if BUDGET_USD.contains(&usd) {
        return Ok(usd);
    }
    Err(Failure::new(
        "budget_invalid",
        format!(
            "a monthly budget takes {} to {} US dollars",
            BUDGET_USD.start(),
            BUDGET_USD.end()
        ),
    ))
}

impl From<PriceSettings> for acw_gateway::Price {
    fn from(price: PriceSettings) -> Self {
        Self::flat(price.input_usd_per_mtok, price.output_usd_per_mtok)
    }
}

/// What the user set by hand of what one model can do (F-302). A value
/// left out goes by detection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilitySettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_output: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streaming: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u32>,
}

impl CapabilitySettings {
    /// Whether it sets nothing.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl From<CapabilitySettings> for acw_gateway::Capabilities {
    fn from(set: CapabilitySettings) -> Self {
        Self {
            tools: set.tools,
            images: set.images,
            structured_output: set.structured_output,
            streaming: set.streaming,
            thinking: set.thinking,
            context_tokens: set.context_tokens,
            output_tokens: set.output_tokens,
        }
    }
}

/// The Anthropic adapter's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnthropicSettings {
    /// The model's id, such as `claude-sonnet-5-5`.
    pub model: String,
    /// What the user set by hand, by model id (F-302). Missing from
    /// version 3 files.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub capabilities: BTreeMap<String, CapabilitySettings>,
    /// The prices the user set, by model id (F-305). Missing from files
    /// before version 6.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub prices: BTreeMap<String, PriceSettings>,
    /// What the adapter's replies may cost in a month, in US dollars; none
    /// until the user sets one (F-305).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_budget_usd: Option<f64>,
}

/// The Claude subscription's settings (F-313).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClaudeCodeSettings {
    /// The model's id, as Claude Code takes it, such as `claude-sonnet-5-5`.
    pub model: String,
    /// What the user set by hand, by model id (F-302).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub capabilities: BTreeMap<String, CapabilitySettings>,
}

impl Default for ClaudeCodeSettings {
    fn default() -> Self {
        Self {
            model: acw_gateway::claude_code::DEFAULT_MODEL.into(),
            capabilities: BTreeMap::new(),
        }
    }
}

/// The OpenAI-compatible adapter's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenAiSettings {
    /// The server's address up to its version, such as
    /// `http://localhost:11434/v1`.
    pub base_url: String,
    /// The model's name on that server, such as `qwen3:8b`; empty until
    /// the user names one.
    pub model: String,
    /// What the user set by hand, by model name (F-302). A name means the
    /// same on every server the adapter reaches.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub capabilities: BTreeMap<String, CapabilitySettings>,
    /// The prices the user set, by model id (F-305). Missing from files
    /// before version 6.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub prices: BTreeMap<String, PriceSettings>,
    /// What the adapter's replies may cost in a month, in US dollars; none
    /// until the user sets one (F-305).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_budget_usd: Option<f64>,
}

/// The settings as read at start, and why they could not be read.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub settings: AppSettings,
    /// Set when the file exists but cannot be read. The app then starts in
    /// local-only mode, so a damaged file never turns the mode off.
    pub unreadable: Option<String>,
    /// Whether there is no file yet, so the app starts for the first time.
    pub first_start: bool,
}

/// Reads the settings in `folder`. No file gives the defaults; a file that
/// cannot be read gives local-only mode, and says why.
pub fn load(folder: &Path) -> Loaded {
    let path = folder.join(FILE);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        // No file yet: the defaults. Windows also says "not found" when the
        // folder is inside a file, so that case fails closed as on other
        // systems.
        Err(err) if err.kind() == std::io::ErrorKind::NotFound && !inside_a_file(folder) => {
            return Loaded {
                settings: AppSettings::default(),
                unreadable: None,
                first_start: true,
            };
        }
        Err(err) => return fail_closed(format!("{}: {err}", path.display())),
    };
    match serde_json::from_str::<AppSettings>(&text) {
        // Limits, prices or budgets outside their ranges, such as from a
        // hand edit, make the file one the app cannot read (F-209, F-305).
        Ok(settings) if settings.fits_its_version() => {
            match settings
                .limits
                .checked()
                .and_then(|_| settings.models.check_costs())
                .and_then(|()| settings.printing.clone().checked().map(|_| ()))
            {
                Ok(_) => Loaded {
                    settings: AppSettings {
                        schema_version: SCHEMA_VERSION,
                        ..settings
                    },
                    unreadable: None,
                    first_start: false,
                },
                Err(err) => fail_closed(format!("{}: {}", path.display(), err.detail)),
            }
        }
        Ok(settings) => fail_closed(format!(
            "{} has layout version {}, and this app reads {SCHEMA_VERSION}",
            path.display(),
            settings.schema_version
        )),
        Err(err) => fail_closed(format!("{}: {err}", path.display())),
    }
}

fn fail_closed(reason: String) -> Loaded {
    Loaded {
        settings: AppSettings {
            local_only: true,
            ..AppSettings::default()
        },
        unreadable: Some(reason),
        first_start: false,
    }
}

/// Moves the settings file in `folder` to [`SET_ASIDE`], in place of any
/// set aside before. Without a file there is nothing to move.
pub fn set_aside(folder: &Path) -> Result<(), Failure> {
    let path = folder.join(FILE);
    // Windows also says "not found" when the folder is inside a file. As in
    // `load`, that case is not "no file": the move is tried and fails as on
    // other systems.
    if fs::symlink_metadata(&path).is_err_and(|err| err.kind() == std::io::ErrorKind::NotFound)
        && !inside_a_file(folder)
    {
        return Ok(());
    }
    fs::rename(&path, folder.join(SET_ASIDE)).map_err(|err| {
        Failure::new(
            "io",
            format!("{} could not be set aside: {err}", path.display()),
        )
    })
}

/// Whether `folder` is a file, or lies below one.
fn inside_a_file(folder: &Path) -> bool {
    folder.ancestors().any(Path::is_file)
}

/// Writes `settings` to `folder`, through a temporary file.
pub fn save(folder: &Path, settings: &AppSettings) -> Result<(), Failure> {
    fs::create_dir_all(folder).map_err(|err| Failure::new("io", err.to_string()))?;
    let text = serde_json::to_string_pretty(settings)
        .map_err(|err| Failure::new("io", err.to_string()))?;
    acw_store::files::write_atomic(&folder.join(FILE), &format!("{text}\n"))
        .map_err(|err| Failure::new("io", err.to_string()))
}

#[cfg(test)]
mod tests {
    use acw_print::open::SlicerApp;
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn a_file_set_aside_keeps_its_text_and_replaces_an_older_one() {
        let dir = TempDir::new().unwrap();
        // Nothing to set aside.
        set_aside(dir.path()).unwrap();
        assert!(!dir.path().join(SET_ASIDE).exists());
        for text in ["{ \"schema_version\": 3 }", "not json"] {
            fs::write(dir.path().join(FILE), text).unwrap();
            set_aside(dir.path()).unwrap();
            assert!(!dir.path().join(FILE).exists());
            assert_eq!(
                fs::read_to_string(dir.path().join(SET_ASIDE)).unwrap(),
                text
            );
        }
        // A file where the folder should be: nothing can move. Windows says
        // "not found" here, and this must still fail on every system.
        let blocked = dir.path().join("blocked");
        fs::write(&blocked, "not a folder").unwrap();
        assert_eq!(set_aside(&blocked).unwrap_err().code, "io");
        assert_eq!(set_aside(&blocked.join("deeper")).unwrap_err().code, "io");
        assert_eq!(fs::read_to_string(&blocked).unwrap(), "not a folder");
        // A folder in the way of the set-aside name: the file stays put.
        let stuck = dir.path().join("stuck");
        fs::create_dir_all(stuck.join(SET_ASIDE)).unwrap();
        fs::write(stuck.join(SET_ASIDE).join("kept"), "").unwrap();
        fs::write(stuck.join(FILE), "not json").unwrap();
        assert_eq!(set_aside(&stuck).unwrap_err().code, "io");
        assert_eq!(fs::read_to_string(stuck.join(FILE)).unwrap(), "not json");
        assert!(stuck.join(SET_ASIDE).join("kept").is_file());
    }

    #[test]
    fn settings_start_from_the_defaults_and_keep_what_was_saved() {
        let dir = TempDir::new().unwrap();
        let folder = dir.path().join("config");
        assert_eq!(
            load(&folder),
            Loaded {
                settings: AppSettings::default(),
                unreadable: None,
                first_start: true,
            }
        );
        let on = AppSettings {
            local_only: true,
            ..AppSettings::default()
        };
        save(&folder, &on).unwrap();
        assert_eq!(load(&folder).settings, on);
        let text = fs::read_to_string(folder.join(FILE)).unwrap();
        assert_eq!(
            text,
            r#"{
  "schema_version": 16,
  "local_only": true,
  "models": {
    "provider": null,
    "anthropic": {
      "model": "claude-sonnet-5-5"
    },
    "claude_code": {
      "model": "claude-sonnet-5-5"
    },
    "openai_compatible": {
      "base_url": "http://localhost:11434/v1",
      "model": ""
    }
  },
  "limits": {
    "tool_calls": 50,
    "minutes": 15,
    "tokens": 1000000,
    "cost_usd": 2.0
  },
  "looks_at_pictures": true,
  "mode": "auto"
}
"#
        );
        let chosen = AppSettings {
            models: ModelSettings {
                provider: Some(ProviderKind::OpenaiCompatible),
                openai_compatible: OpenAiSettings {
                    base_url: "http://localhost:1234/v1".into(),
                    model: "qwen3:8b".into(),
                    ..ModelSettings::default().openai_compatible
                },
                ..ModelSettings::default()
            },
            ..on
        };
        save(&folder, &chosen).unwrap();
        assert_eq!(load(&folder).settings, chosen);
        assert!(
            fs::read_to_string(folder.join(FILE))
                .unwrap()
                .contains("\"provider\": \"openai_compatible\"")
        );
    }

    #[test]
    fn the_printer_is_kept_and_a_version_6_file_has_none() {
        let dir = TempDir::new().unwrap();
        let limits =
            r#""limits": {"tool_calls": 9, "minutes": 9, "tokens": 9000, "cost_usd": 9.0}"#;
        fs::write(
            dir.path().join(FILE),
            format!(r#"{{"schema_version": 6, "local_only": false, {limits}}}"#),
        )
        .unwrap();
        let loaded = load(dir.path());
        assert_eq!(loaded.unreadable, None);
        assert_eq!(loaded.settings.schema_version, SCHEMA_VERSION);
        assert_eq!(loaded.settings.limits.tool_calls, 9);
        assert_eq!(loaded.settings.printer, None);
        let picked = AppSettings {
            printer: Some("user-ender-3".into()),
            ..loaded.settings
        };
        save(dir.path(), &picked).unwrap();
        assert_eq!(load(dir.path()).settings, picked);
    }

    /// Only a folder without a settings file means a first start (spec
    /// section 7, "First run"): an older file is an app in use, and one
    /// that cannot be read is no reason to start over.
    #[test]
    fn the_first_run_guide_is_kept_and_a_version_7_file_has_none() {
        let dir = TempDir::new().unwrap();
        assert!(load(dir.path()).first_start);
        fs::write(
            dir.path().join(FILE),
            r#"{"schema_version": 7, "local_only": false, "printer": "bambu-lab-p1p"}"#,
        )
        .unwrap();
        let loaded = load(dir.path());
        assert_eq!(loaded.unreadable, None);
        assert!(!loaded.first_start);
        assert_eq!(loaded.settings.first_run, None);
        let guided = AppSettings {
            first_run: Some(FirstRun::started(1_797_581_600)),
            ..loaded.settings
        };
        save(dir.path(), &guided).unwrap();
        let loaded = load(dir.path());
        assert_eq!(loaded.settings, guided);
        assert!(!loaded.first_start);
        for text in [
            // A version 7 file cannot name what only version 8 knows.
            r#"{"schema_version": 7, "local_only": false, "first_run": {"open": true}}"#,
            r#"{"schema_version": 8, "local_only": false, "first_run": {"step": 2}}"#,
        ] {
            fs::write(dir.path().join(FILE), text).unwrap();
            let loaded = load(dir.path());
            assert!(loaded.unreadable.is_some(), "{text}");
            assert!(!loaded.first_start);
            assert_eq!(loaded.settings.first_run, None);
        }
    }

    #[test]
    fn the_assistant_looks_at_its_work_unless_the_user_turned_it_off() {
        let dir = TempDir::new().unwrap();
        let read = |text: &str| {
            fs::write(dir.path().join(FILE), text).unwrap();
            load(dir.path())
        };
        // A file from before the switch.
        let loaded = read(r#"{"schema_version": 9, "local_only": false}"#);
        assert_eq!(loaded.unreadable, None);
        assert!(loaded.settings.looks_at_pictures);
        let off = AppSettings {
            looks_at_pictures: false,
            ..loaded.settings
        };
        save(dir.path(), &off).unwrap();
        assert_eq!(load(dir.path()).settings, off);
        // A version 9 file cannot say what only version 10 knows.
        let loaded =
            read(r#"{"schema_version": 9, "local_only": false, "looks_at_pictures": false}"#);
        assert!(loaded.unreadable.is_some());
    }

    #[test]
    fn the_folded_sections_are_kept_and_a_version_10_file_has_none() {
        let dir = TempDir::new().unwrap();
        let read = |text: &str| {
            fs::write(dir.path().join(FILE), text).unwrap();
            load(dir.path())
        };
        let loaded = read(r#"{"schema_version": 10, "local_only": false}"#);
        assert_eq!(loaded.unreadable, None);
        assert!(loaded.settings.panel.closed.is_empty());
        let folded = AppSettings {
            panel: PanelSettings {
                closed: BTreeSet::from([Section::Components, Section::Parameters]),
                ..PanelSettings::default()
            },
            ..loaded.settings
        };
        save(dir.path(), &folded).unwrap();
        assert_eq!(load(dir.path()).settings, folded);
        for text in [
            // A version 10 file cannot say what only version 11 knows.
            r#"{"schema_version": 10, "local_only": false, "panel": {"closed": ["parts"]}}"#,
            r#"{"schema_version": 11, "local_only": false, "panel": {"closed": ["cellar"]}}"#,
        ] {
            assert!(read(text).unreadable.is_some(), "{text}");
        }
    }

    #[test]
    fn the_window_and_the_panels_sizes_are_kept_and_a_version_11_file_has_none() {
        let dir = TempDir::new().unwrap();
        let read = |text: &str| {
            fs::write(dir.path().join(FILE), text).unwrap();
            load(dir.path())
        };
        // As version 11 wrote it.
        let loaded =
            read(r#"{"schema_version": 11, "local_only": false, "panel": {"closed": ["parts"]}}"#);
        assert_eq!(loaded.unreadable, None);
        assert_eq!(loaded.settings.panel.closed, [Section::Parts].into());
        assert!(loaded.settings.panel.sizes.is_empty());
        assert_eq!(loaded.settings.window, None);
        let left = AppSettings {
            panel: PanelSettings {
                sizes: [(Panel::Assistant, 520), (Panel::Checks, 96)].into(),
                ..loaded.settings.panel.clone()
            },
            window: Some(WindowPlace {
                x: -1920,
                y: 40,
                width: 1500,
                height: 880,
                maximized: true,
            }),
            ..loaded.settings
        };
        save(dir.path(), &left).unwrap();
        assert_eq!(load(dir.path()).settings, left);
        let place = r#"{"x": 0, "y": 0, "width": 1440, "height": 900, "maximized": false}"#;
        for text in [
            // A version 11 file cannot say what only version 12 knows.
            format!(r#"{{"schema_version": 11, "local_only": false, "window": {place}}}"#),
            r#"{"schema_version": 11, "local_only": false, "panel": {"closed": [], "sizes": {"checks": 90}}}"#.into(),
            r#"{"schema_version": 12, "local_only": false, "panel": {"sizes": {"cellar": 90}}}"#.into(),
        ] {
            assert!(read(&text).unreadable.is_some(), "{text}");
        }
    }

    #[test]
    fn the_picked_slicer_is_kept_and_a_version_8_file_has_none() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join(FILE),
            r#"{"schema_version": 8, "local_only": false}"#,
        )
        .unwrap();
        let loaded = load(dir.path());
        assert_eq!(loaded.unreadable, None);
        assert_eq!(loaded.settings.slicer, None);
        for (slicer, text) in [
            (
                SlicerChoice::App(SlicerApp::OrcaSlicer),
                r#""app": "orcaslicer""#,
            ),
            (
                SlicerChoice::Program("/opt/mein slicer".into()),
                r#""program": "/opt/mein slicer""#,
            ),
        ] {
            let picked = AppSettings {
                slicer: Some(slicer),
                ..loaded.settings.clone()
            };
            save(dir.path(), &picked).unwrap();
            assert_eq!(load(dir.path()).settings, picked);
            let saved = fs::read_to_string(dir.path().join(FILE)).unwrap();
            assert!(saved.contains(text), "{saved}");
        }
        for text in [
            // A version 8 file cannot name what only version 9 knows.
            r#"{"schema_version": 8, "local_only": false, "slicer": {"app": "orcaslicer"}}"#,
            r#"{"schema_version": 10, "local_only": false, "slicer": {"app": "cura"}}"#,
        ] {
            fs::write(dir.path().join(FILE), text).unwrap();
            assert!(load(dir.path()).unreadable.is_some(), "{text}");
        }
    }

    #[test]
    fn a_version_1_file_reads_with_the_default_models() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join(FILE),
            "{\"schema_version\": 1, \"local_only\": true}",
        )
        .unwrap();
        assert_eq!(
            load(dir.path()),
            Loaded {
                settings: AppSettings {
                    local_only: true,
                    ..AppSettings::default()
                },
                unreadable: None,
                first_start: false,
            }
        );
        assert_eq!(
            ProviderKind::named("anthropic"),
            Some(ProviderKind::Anthropic)
        );
        assert_eq!(
            ProviderKind::named("claude_code"),
            Some(ProviderKind::ClaudeCode)
        );
        assert_eq!(ProviderKind::named("ollama"), None);
    }

    #[test]
    fn a_version_2_file_reads_with_the_default_claude_subscription() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join(FILE),
            r#"{"schema_version": 2, "local_only": false, "models": {
                "provider": "anthropic",
                "anthropic": {"model": "claude-opus-5-5"},
                "openai_compatible": {"base_url": "http://localhost:11434/v1", "model": "qwen3:8b"}}}"#,
        )
        .unwrap();
        let loaded = load(dir.path());
        assert_eq!(loaded.unreadable, None);
        assert_eq!(loaded.settings.schema_version, SCHEMA_VERSION);
        assert_eq!(loaded.settings.models.anthropic.model, "claude-opus-5-5");
        assert_eq!(
            loaded.settings.models.claude_code,
            ClaudeCodeSettings::default()
        );
        // A version 2 file cannot name what only version 3 knows.
        fs::write(
            dir.path().join(FILE),
            r#"{"schema_version": 2, "local_only": false, "models": {
                "provider": "claude_code",
                "anthropic": {"model": "claude-opus-5-5"},
                "claude_code": {"model": "claude-haiku-5-5"},
                "openai_compatible": {"base_url": "http://localhost:11434/v1", "model": ""}}}"#,
        )
        .unwrap();
        assert!(load(dir.path()).unreadable.is_some());
    }

    #[test]
    fn a_version_4_file_reads_with_the_default_limits() {
        let dir = TempDir::new().unwrap();
        let models = r#""models": {
            "provider": "openai_compatible",
            "anthropic": {"model": "claude-opus-5-5"},
            "claude_code": {"model": "claude-haiku-5-5"},
            "openai_compatible": {"base_url": "http://localhost:11434/v1", "model": "qwen2.5:7b",
                "capabilities": {"qwen2.5:7b": {"images": false}}}}"#;
        fs::write(
            dir.path().join(FILE),
            format!(r#"{{"schema_version": 4, "local_only": false, {models}}}"#),
        )
        .unwrap();
        let loaded = load(dir.path());
        assert_eq!(loaded.unreadable, None);
        assert_eq!(loaded.settings.schema_version, SCHEMA_VERSION);
        assert_eq!(loaded.settings.models.claude_code.model, "claude-haiku-5-5");
        // What version 4 set by hand stays (F-302).
        assert_eq!(
            loaded
                .settings
                .models
                .capabilities(ProviderKind::OpenaiCompatible)["qwen2.5:7b"]
                .images,
            Some(false)
        );
        assert_eq!(loaded.settings.limits, LimitSettings::default());
        // A version 4 file cannot name what only version 5 knows.
        fs::write(
            dir.path().join(FILE),
            format!(
                r#"{{"schema_version": 4, "local_only": false, {models},
                "limits": {{"tool_calls": 9, "minutes": 1, "tokens": 9000, "cost_usd": 1.0}}}}"#
            ),
        )
        .unwrap();
        assert!(load(dir.path()).unreadable.is_some());
    }

    #[test]
    fn a_version_3_file_reads_with_nothing_set_by_hand_and_overrides_round_trip() {
        let dir = TempDir::new().unwrap();
        let v3 = r#"{"schema_version": 3, "local_only": false, "models": {
            "provider": "openai_compatible",
            "anthropic": {"model": "claude-sonnet-5-5"},
            "claude_code": {"model": "claude-sonnet-5-5"},
            "openai_compatible": {"base_url": "http://localhost:11434/v1", "model": "qwen2.5:7b"}}}"#;
        fs::write(dir.path().join(FILE), v3).unwrap();
        let loaded = load(dir.path());
        assert_eq!(loaded.unreadable, None);
        assert_eq!(loaded.settings.schema_version, SCHEMA_VERSION);
        assert!(loaded.settings.models.sets_no_capabilities());

        // F-302: what the user sets by hand is kept by model, and only
        // what they set is written.
        let mut settings = loaded.settings;
        settings
            .models
            .capabilities_mut(ProviderKind::OpenaiCompatible)
            .insert(
                "qwen2.5:7b".into(),
                CapabilitySettings {
                    images: Some(false),
                    context_tokens: Some(32_768),
                    ..CapabilitySettings::default()
                },
            );
        save(dir.path(), &settings).unwrap();
        let text = fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(
            text.contains(
                r#""capabilities": {
        "qwen2.5:7b": {
          "images": false,
          "context_tokens": 32768
        }
      }"#
            ),
            "{text}"
        );
        assert!(!text.contains("\"tools\""));
        assert_eq!(load(dir.path()).settings, settings);
        assert_eq!(
            acw_gateway::Capabilities::from(
                settings.models.capabilities(ProviderKind::OpenaiCompatible)["qwen2.5:7b"]
            ),
            acw_gateway::Capabilities {
                images: Some(false),
                context_tokens: Some(32_768),
                ..acw_gateway::Capabilities::default()
            }
        );

        // A version 3 file cannot name what only a later version knows.
        fs::write(
            dir.path().join(FILE),
            text.replace("\"schema_version\": 16", "\"schema_version\": 3"),
        )
        .unwrap();
        assert!(load(dir.path()).unreadable.is_some());
        // Nor can a value have a name the app does not know.
        fs::write(
            dir.path().join(FILE),
            text.replace("\"images\"", "\"vision\""),
        )
        .unwrap();
        assert!(load(dir.path()).unreadable.is_some());
    }

    #[test]
    fn a_version_5_file_keeps_its_limits_and_prices_and_budgets_round_trip() {
        let dir = TempDir::new().unwrap();
        let file = |version: u32, costs: &str| {
            format!(
                r#"{{"schema_version": {version}, "local_only": false, "models": {{
                "provider": "anthropic",
                "anthropic": {{"model": "claude-opus-5-5"{costs}}},
                "claude_code": {{"model": "claude-haiku-5-5"}},
                "openai_compatible": {{"base_url": "http://localhost:11434/v1", "model": ""}}}},
                "limits": {{"tool_calls": 9, "minutes": 1, "tokens": 9000, "cost_usd": 1.0}}}}"#
            )
        };
        fs::write(dir.path().join(FILE), file(5, "")).unwrap();
        let loaded = load(dir.path());
        assert_eq!(loaded.unreadable, None);
        assert_eq!(loaded.settings.schema_version, SCHEMA_VERSION);
        assert_eq!(loaded.settings.limits.tool_calls, 9);
        assert!(loaded.settings.models.sets_no_costs());

        let mut settings = loaded.settings;
        settings
            .models
            .prices_mut(ProviderKind::OpenaiCompatible)
            .unwrap()
            .insert(
                "vendor/model".into(),
                PriceSettings {
                    input_usd_per_mtok: 1.5,
                    output_usd_per_mtok: 6.0,
                },
            );
        settings
            .models
            .set_monthly_budget_usd(ProviderKind::Anthropic, Some(20.0));
        // Claude on the plan takes neither.
        settings
            .models
            .set_monthly_budget_usd(ProviderKind::ClaudeCode, Some(20.0));
        assert_eq!(
            settings.models.monthly_budget_usd(ProviderKind::ClaudeCode),
            None
        );
        assert!(settings.models.prices(ProviderKind::ClaudeCode).is_none());
        save(dir.path(), &settings).unwrap();
        assert_eq!(load(dir.path()).settings, settings);

        for (version, costs) in [
            // A version 5 file cannot name what only version 6 knows.
            (5, r#", "monthly_budget_usd": 20.0"#),
            (
                5,
                r#", "prices": {"m": {"input_usd_per_mtok": 1.0, "output_usd_per_mtok": 1.0}}"#,
            ),
            // Values outside their ranges.
            (6, r#", "monthly_budget_usd": 0.0"#),
            (
                6,
                r#", "prices": {"m": {"input_usd_per_mtok": -1.0, "output_usd_per_mtok": 1.0}}"#,
            ),
        ] {
            fs::write(dir.path().join(FILE), file(version, costs)).unwrap();
            assert!(load(dir.path()).unreadable.is_some(), "{version}{costs}");
        }
        fs::write(
            dir.path().join(FILE),
            file(6, r#", "monthly_budget_usd": 20"#),
        )
        .unwrap();
        assert_eq!(load(dir.path()).unreadable, None);
    }

    /// NF-15: the switch is off by default, and a file without it is too.
    #[test]
    fn programs_connect_only_once_the_user_turned_it_on() {
        let dir = TempDir::new().unwrap();
        let read = |text: &str| {
            fs::write(dir.path().join(FILE), text).unwrap();
            load(dir.path())
        };
        assert!(!AppSettings::default().outside_programs);
        let loaded = read(r#"{"schema_version": 13, "local_only": false}"#);
        assert_eq!(loaded.unreadable, None);
        assert!(!loaded.settings.outside_programs);
        let on = AppSettings {
            outside_programs: true,
            ..loaded.settings
        };
        save(dir.path(), &on).unwrap();
        assert!(load(dir.path()).settings.outside_programs);
        // A version 13 file cannot say what only version 14 knows.
        let text = r#"{"schema_version": 13, "local_only": false, "outside_programs": true}"#;
        assert!(read(text).unreadable.is_some());
    }

    /// F-804: the app asks before it splits a part, until the user picks
    /// another mode.
    #[test]
    fn the_split_mode_is_kept_and_an_older_file_asks() {
        let dir = TempDir::new().unwrap();
        let read = |text: &str| {
            fs::write(dir.path().join(FILE), text).unwrap();
            load(dir.path())
        };
        let loaded = read(r#"{"schema_version": 15, "local_only": false}"#);
        assert_eq!(loaded.unreadable, None);
        assert_eq!(loaded.settings.split, SplitMode::Ask);
        for split in [SplitMode::Off, SplitMode::Auto, SplitMode::Ask] {
            let picked = AppSettings {
                split,
                ..loaded.settings.clone()
            };
            save(dir.path(), &picked).unwrap();
            assert_eq!(load(dir.path()).settings.split, split);
        }
        // A version 15 file cannot say what only version 16 knows.
        let text = r#"{"schema_version": 15, "local_only": false, "split": "auto"}"#;
        assert!(read(text).unreadable.is_some());
    }

    /// F-510: no price ships with the app, and it slices until the user says
    /// no.
    #[test]
    fn filament_prices_are_kept_and_a_version_12_file_has_none() {
        let dir = TempDir::new().unwrap();
        let read = |text: &str| {
            fs::write(dir.path().join(FILE), text).unwrap();
            load(dir.path())
        };
        let loaded = read(r#"{"schema_version": 12, "local_only": false}"#);
        assert_eq!(loaded.unreadable, None);
        let first = loaded.settings.printing.clone();
        assert!(first.slices);
        assert_eq!(first.cost("pla", 1000.0), None);

        let priced = AppSettings {
            printing: PrintingSettings {
                slices: false,
                currency: "CHF".into(),
                prices_per_kg: [("pla".to_string(), 20.0)].into(),
            },
            ..loaded.settings
        };
        save(dir.path(), &priced).unwrap();
        let printing = load(dir.path()).settings.printing;
        assert_eq!(printing, priced.printing);
        let cost = printing.cost("pla", 18.9).unwrap();
        assert!((cost.amount - 0.378).abs() < 1e-9, "{}", cost.amount);
        assert_eq!(cost.currency, "CHF");
        assert_eq!(printing.cost("petg", 18.9), None);

        let printing = |version: u32, currency: &str, price: &str| {
            format!(
                r#"{{"schema_version": {version}, "local_only": false, "printing":
                {{"slices": true, "currency": "{currency}", "prices_per_kg": {{"pla": {price}}}}}}}"#
            )
        };
        assert_eq!(read(&printing(13, "EUR", "0")).unreadable, None);
        for text in [
            // A version 12 file cannot say what only version 13 knows.
            printing(12, "EUR", "20"),
            // Values outside their ranges.
            printing(13, "EUR", "-1"),
            printing(13, "EUR", "1000001"),
            printing(13, "euro", "20"),
            printing(13, "", "20"),
        ] {
            assert!(read(&text).unreadable.is_some(), "{text}");
        }
    }

    #[test]
    fn each_limit_lies_in_its_range() {
        let limits = LimitSettings::default();
        assert_eq!(limits.checked(), Ok(limits));
        assert_eq!(acw_agent::Limits::from(limits), acw_agent::Limits::DEFAULT);
        let low = LimitSettings {
            tool_calls: 1,
            minutes: 1,
            tokens: 1_000,
            cost_usd: 0.01,
        };
        assert!(low.checked().is_ok());
        for (bad, says) in [
            (
                LimitSettings {
                    tool_calls: 0,
                    ..limits
                },
                "tool calls take 1 to 1000",
            ),
            (
                LimitSettings {
                    minutes: 241,
                    ..limits
                },
                "minutes take 1 to 240",
            ),
            (
                LimitSettings {
                    tokens: 999,
                    ..limits
                },
                "tokens take 1000 to 100000000",
            ),
            (
                LimitSettings {
                    cost_usd: f64::NAN,
                    ..limits
                },
                "the cost takes",
            ),
            (
                LimitSettings {
                    cost_usd: 0.0,
                    ..limits
                },
                "the cost takes",
            ),
        ] {
            let err = bad.checked().unwrap_err();
            assert_eq!(err.code, "limits_invalid");
            assert!(err.detail.starts_with(says), "{}", err.detail);
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_starts_the_app_in_local_only_mode() {
        let dir = TempDir::new().unwrap();
        for text in [
            "{ not json",
            "{\"schema_version\": 1}",
            "{\"schema_version\": 0, \"local_only\": false}",
            "{\"schema_version\": 17, \"local_only\": false}",
            "{\"schema_version\": 6, \"local_only\": false, \"printer\": \"bambu-lab-p1s\"}",
            "{\"schema_version\": 1, \"local_only\": false, \"extra\": 1}",
            "{\"schema_version\": 2, \"local_only\": false, \"models\": {\"provider\": \"ollama\"}}",
            // Limits outside their ranges.
            "{\"schema_version\": 5, \"local_only\": false, \"limits\": {\"tool_calls\": 0, \"minutes\": 15, \"tokens\": 1000000, \"cost_usd\": 2.0}}",
            "{\"schema_version\": 5, \"local_only\": false, \"limits\": {\"tool_calls\": 50, \"minutes\": 15, \"tokens\": 0, \"cost_usd\": 2.0}}",
            "{\"schema_version\": 6, \"local_only\": false, \"limits\": {\"tool_calls\": 0, \"minutes\": 15, \"tokens\": 1000000, \"cost_usd\": 2.0}}",
        ] {
            fs::write(dir.path().join(FILE), text).unwrap();
            let loaded = load(dir.path());
            assert!(loaded.settings.local_only, "{text}");
            assert!(loaded.unreadable.is_some(), "{text}");
        }
        // A file where the folder, or a folder above it, should be. Windows
        // says "not found" here, and this must still fail closed.
        let blocked = dir.path().join("blocked");
        fs::write(&blocked, "not a folder").unwrap();
        for folder in [blocked.clone(), blocked.join("deeper")] {
            let loaded = load(&folder);
            assert!(loaded.settings.local_only, "{}", folder.display());
            assert!(loaded.unreadable.is_some(), "{}", folder.display());
        }
    }
}
