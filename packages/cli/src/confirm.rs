//! Preview, confirm or apply a command that changes the user's setup.
use crate::failure::usage;
use anyhow::{Result, bail};
use std::{
    env,
    io::{self, IsTerminal, Write},
};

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

#[derive(Clone, Copy)]
pub(crate) enum Prompt {
    Plain,
    Styled,
}

impl Prompt {
    /// Called only after checking for a terminal. Match the installer prompt.
    pub(crate) fn terminal() -> Self {
        if env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
            && env::var_os("TERM").is_some_and(|v| !v.is_empty() && v != "dumb")
        {
            Self::Styled
        } else {
            Self::Plain
        }
    }

    pub(crate) fn heading(self, title: &str) {
        match self {
            Self::Styled => println!("\n\x1b[1m{title}\x1b[0m"),
            Self::Plain => println!("\n{title}"),
        }
    }

    pub(crate) fn ask(self, prompt: &str, default: bool) -> Result<bool> {
        let choices = if default { "[Y/n]" } else { "[y/N]" };
        loop {
            match self {
                Self::Styled => print!("{prompt} \x1b[36m{choices}\x1b[0m "),
                Self::Plain => print!("{prompt} {choices} "),
            }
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
}
