//! A reply that failed and is asked for again (F-209, F-309).
//!
//! A failed reply ends its turn, and a build loses every step it made. Some
//! failures are gone a moment later, so the turn asks again first, at most
//! [`TRIES`] times in a row. The conversation keeps each failed reply and
//! says that it was asked for again, so the user sees what the wait is for,
//! and Stop and the turn's time limit hold as for any reply. The app and
//! the evaluation suite both go by this one rule, since it lives in the
//! turn loop.
//!
//! - **A broken tool call** ([`GatewayError::BadCall`]) is the model's own
//!   mistake, so it is asked again at once, and hears what was wrong. A
//!   small local model makes this mistake often, and the same request again
//!   may well give the same broken call. The tokens of the lost reply count
//!   towards the turn's limits, the costs and the budget where the provider
//!   names them (F-305), and a turn at one of its limits asks no more.
//! - **A busy provider** gets time: 10, 30 and 60 seconds.
//! - **A lost connection or a fault of the server** gets the same, but only
//!   once the turn has a reply. Before that the likely reason is that no
//!   server runs or that the model does not load, and the user should read
//!   that at once.
//! - **A request that is longer than the window** is asked for again when
//!   the server names another window than the turn went by
//!   ([`GatewayError::TooLong`]): cut to that one (F-307).
//!
//! Every other failure stands: the same request gets the same answer.

use acw_gateway::GatewayError;

/// How often a reply is asked for again before its failure stands.
pub const TRIES: u32 = 3;

/// The seconds before each further try of a reply its provider could not
/// give.
const WAITS: [u64; TRIES as usize] = [10, 30, 60];

/// The most characters of the server's message the model reads.
const WHY_CHARS: usize = 200;

/// Which further try follows a failed reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retry {
    /// 1 for the first.
    pub number: u32,
    /// How many there are at most.
    pub of: u32,
    /// How long the app waits before it, in seconds.
    pub wait_s: u64,
}

impl Retry {
    /// The try after `failed` replies in a row, `wait_s` seconds from now.
    /// `None` once there were enough.
    pub(crate) fn after(failed: u32, wait_s: u64) -> Option<Self> {
        (failed < TRIES).then_some(Self {
            number: failed + 1,
            of: TRIES,
            wait_s,
        })
    }
}

/// The try that follows `error`, after `failed` earlier failures in a row.
/// `answered`: the turn already has a reply. `tried`: the provider has
/// tried again by itself ([`acw_gateway::Provider::tries_again`]).
pub(crate) fn next(
    error: &GatewayError,
    failed: u32,
    answered: bool,
    tried: bool,
) -> Option<Retry> {
    let wait_s = match error {
        GatewayError::BadCall { .. } => 0,
        _ if tried => return None,
        GatewayError::Provider { status, message } if is_busy(*status, message) => {
            *WAITS.get(failed as usize)?
        }
        GatewayError::Provider {
            status: 500..=599, ..
        } if answered => *WAITS.get(failed as usize)?,
        // The user has just cut the connection: waiting changes nothing.
        GatewayError::Network(why) if answered && !why.contains("local-only mode is on") => {
            *WAITS.get(failed as usize)?
        }
        _ => return None,
    };
    Retry::after(failed, wait_s)
}

/// Whether the provider has too much to do right now. A quota that is used
/// up has the status of too many requests too, and lasts.
fn is_busy(status: u16, message: &str) -> bool {
    matches!(status, 429 | 502..=504 | 529) && !message.to_lowercase().contains("quota")
}

/// What the model reads after a reply that was lost to a broken tool call,
/// in its server's words `why`.
pub(crate) fn note(why: &str) -> String {
    let mut said: String = why.chars().take(WHY_CHARS).collect();
    if said.len() < why.len() {
        said.push('…');
    }
    format!(
        "[Your last reply was lost, and no tool ran: its tool call could not be read ({said}). \
         Send the call again in full. Its input is one valid JSON object: check each quote, \
         comma, colon and bracket.]"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(status: u16, message: &str) -> GatewayError {
        GatewayError::Provider {
            status,
            message: message.into(),
        }
    }

    /// The waits before the further tries of `error`, in seconds.
    fn waits(error: &GatewayError, answered: bool, tried: bool) -> Vec<u64> {
        (0..10)
            .map_while(|failed| next(error, failed, answered, tried))
            .map(|retry| retry.wait_s)
            .collect()
    }

    #[test]
    fn a_broken_call_is_asked_for_again_at_once_a_few_times() {
        let broken = GatewayError::BadCall {
            why: "invalid character ':' after array element".into(),
            usage: acw_gateway::Usage::default(),
        };
        for (answered, tried) in [(false, false), (true, false), (true, true)] {
            assert_eq!(waits(&broken, answered, tried), [0, 0, 0]);
        }
        assert_eq!(
            next(&broken, 1, true, false),
            Some(Retry {
                number: 2,
                of: 3,
                wait_s: 0
            })
        );
    }

    #[test]
    fn a_busy_provider_gets_time_and_a_provider_that_tried_again_none() {
        for status in [429, 502, 503, 504, 529] {
            let busy = refused(status, "overloaded");
            assert_eq!(waits(&busy, false, false), [10, 30, 60], "{status}");
            assert!(waits(&busy, true, true).is_empty(), "{status}");
        }
        let spent = refused(429, "You exceeded your current quota");
        assert!(waits(&spent, true, false).is_empty());
    }

    #[test]
    fn a_fault_is_told_at_once_until_the_turn_has_a_reply() {
        let faults = [
            GatewayError::Network("the provider sent nothing for 300 s".into()),
            refused(500, "llama-server process has terminated"),
        ];
        for fault in &faults {
            assert!(waits(fault, false, false).is_empty(), "{fault}");
            assert_eq!(waits(fault, true, false), [10, 30, 60], "{fault}");
        }
    }

    #[test]
    fn a_failure_that_stays_is_not_asked_for_again() {
        for stays in [
            refused(400, "bad request"),
            refused(401, "no key"),
            refused(404, "model not found"),
            // The model declined to answer.
            refused(200, "refusal"),
            GatewayError::Protocol("not JSON".into()),
            GatewayError::Setup("no key".into()),
            GatewayError::TooLong {
                message: "too long".into(),
                window: Some(4096),
            },
            GatewayError::Network(
                "local-only mode is on, and api.anthropic.com is not this computer".into(),
            ),
        ] {
            assert!(waits(&stays, true, false).is_empty(), "{stays}");
        }
    }

    #[test]
    fn the_note_quotes_the_server_and_stays_short() {
        let text = note("unexpected end of JSON input");
        assert!(text.contains("(unexpected end of JSON input)"), "{text}");
        assert!(text.contains("no tool ran"), "{text}");
        let long = note(&"ä".repeat(900));
        assert!(long.contains("ä…)"), "{long}");
        assert!(long.chars().count() < 450, "{}", long.chars().count());
    }
}
