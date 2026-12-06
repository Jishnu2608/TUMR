//! USB-702 known limit, narrowed: CLI actions that delete data, trust code, answer approvals or
//! hand out access need a person at a real terminal. Coding agents run commands through pipes,
//! so `--yes` alone no longer lets an agent do these through `tumr` (it gets a message telling
//! it to ask the user or use the MCP tool, which asks in the TUMR window).
//!
//! Limit: an agent that runs commands in a pseudo-terminal, or calls `adb` / the Core API itself
//! as the same Windows user, is not stopped by this. That needs the agent's own sandbox.

use std::io::IsTerminal;

/// Whether stdin and stdout are a console a person can type in.
#[must_use]
pub fn at_terminal() -> bool {
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

/// The refusal for `what` when nobody is at a terminal.
#[must_use]
pub fn refusal(what: &str) -> String {
    format!(
        "{what} needs a person at the keyboard: run it yourself in a terminal. Coding agents: ask the user, or use the TUMR MCP tool, which asks them in the TUMR window"
    )
}

/// `Err(message)` unless a person is at a terminal.
pub fn require(what: &str) -> Result<(), String> {
    if at_terminal() {
        Ok(())
    } else {
        Err(refusal(what))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_refusal_says_what_to_do() {
        let m = super::refusal("Clearing an app's data");
        assert!(m.starts_with("Clearing an app's data needs a person"));
        assert!(m.contains("ask the user") && m.contains("MCP tool"));
    }

    /// Tests run with piped output: the check refuses there, as it does for agents.
    #[test]
    fn piped_runs_are_refused() {
        if !super::at_terminal() {
            assert!(super::require("x").is_err());
        }
    }
}
