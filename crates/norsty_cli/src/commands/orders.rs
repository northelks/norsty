//! `norsty halt` and `norsty resume`: the kill switch from the command line.

use norsty_alpaca::orders::accounts;

use crate::api::{Api, control::Accounts};

pub fn halt(account: Option<String>, all: bool, reason: &str) -> anyhow::Result<()> {
    let which = match (account, all) {
        (Some(_), true) => anyhow::bail!("an account or --all, not both"),
        (Some(name), false) => Accounts::Named(name),
        (None, true) => Accounts::All,
        (None, false) => Accounts::TheOnly,
    };
    for halt in Api::load().halt(&which, reason)?.accounts {
        println!(
            "{} halted: {}; purchases cancelled: {}",
            halt.account,
            halt.reason.unwrap_or_default(),
            halt.cancelled
        );
        if let Some(problem) = halt.problem {
            eprintln!(
                "not every purchase is cancelled ({problem}): norsty run trade tries again while it runs"
            );
        }
    }
    Ok(())
}

pub fn resume(account: Option<String>, all: bool, typed: Option<String>) -> anyhow::Result<()> {
    let api = Api::load();
    let name = match (account, all) {
        (Some(_), true) => anyhow::bail!("an account or --all, not both"),
        (None, false) => anyhow::bail!("name the account, or pass --all"),
        (None, true) => {
            for name in api.resume_all(typed.as_deref().unwrap_or(""))?.accounts {
                println!("{name} resumed");
            }
            return Ok(());
        }
        (Some(name), false) => name,
    };
    let known = api.accounts()?;
    let account = accounts::find(&known, &name).map_err(anyhow::Error::msg)?;
    let Some(why) = accounts::halted(account) else {
        println!("{} is not halted", account.name);
        return Ok(());
    };
    let typed = match typed {
        Some(t) => t,
        None => {
            eprintln!("{} is halted: {why}", account.name);
            eprint!("type \"{}\" to resume: ", accounts::resume_text(account));
            let mut line = String::new();
            std::io::stdin().read_line(&mut line)?;
            line
        }
    };
    for name in api.resume(&name, &typed)?.accounts {
        println!("{name} resumed");
    }
    Ok(())
}
