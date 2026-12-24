//! Preview, confirm or apply a command that changes the user's setup.
use crate::failure::usage;
use anyhow::{Result, bail};
use std::io::{self, IsTerminal, Write};

#[derive(clap::Args)]
pub(crate) struct Confirmation {
    /// Show what would change without changing anything.
    #[arg(long, conflicts_with = "yes")]
    pub dry_run: bool,
    /// Apply without prompting.
    #[arg(long)]
    pub yes: bool,
}

impl Confirmation {
    /// Whether to ask before `command` changes anything. Without a terminal to ask in, the
    /// caller must choose a flag.
    pub(crate) fn interactive(&self, command: &str) -> Result<bool> {
        let interactive = !self.yes && !self.dry_run;
        if interactive && (!io::stdin().is_terminal() || !io::stdout().is_terminal()) {
            return Err(usage(format!(
                "Run {command} in a terminal, or use --dry-run to preview and --yes to apply."
            ))
            .into());
        }
        Ok(interactive)
    }
}

pub(crate) fn ask(prompt: &str, default: bool) -> Result<bool> {
    loop {
        print!("{prompt} {} ", if default { "[Y/n]" } else { "[y/N]" });
        io::stdout().flush()?;
        let mut line = String::new();
        if io::stdin().read_line(&mut line)? == 0 {
            bail!("Canceled before changing anything.")
        }
        match line.trim().to_ascii_lowercase().as_str() {
            "" => return Ok(default),
            "y" | "yes" => return Ok(true),
            "n" | "no" => return Ok(false),
            _ => println!("Enter y or n."),
        }
    }
}
