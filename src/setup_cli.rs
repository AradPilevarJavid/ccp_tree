use anyhow::{bail, Result};
use ccp_tree::cli::SetupCommand;
use std::io::{self, IsTerminal};

pub(super) fn run(_command: &SetupCommand) -> Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        bail!("ccp setup needs an interactive terminal; run it without redirected input or output");
    }
    bail!("The setup wizard is not available yet")
}
