//! The agents' memory (`data/runtime/memory.db`): facts in SQLite, recalled by the words
//! they share with a question.

use std::path::Path;

use norsty_agents::runtime::memory::{Memory, Rules, Words};

/// The host's memory.
pub fn open(data: &Path) -> anyhow::Result<Memory> {
    Ok(Memory::open(&data.join("runtime/memory.db"), Rules::default(), Box::new(Words::default()))?)
}

/// What the agents remember: the live memory, and the memory of every journaled run that
/// did not run live. Such a run gets a fresh memory (the live one knows later facts), so
/// what it learnt is only in its journal; without it the demo's recorded agents look as if
/// they remembered nothing.
pub fn remembered(data: &Path) -> anyhow::Result<Vec<norsty_agents::runtime::memory::Fact>> {
    let mut facts = open(data)?.all()?;
    let path = crate::api::paths::journal(data);
    if !path.exists() {
        return Ok(facts);
    }
    let journal = norsty_agents::runtime::journal::Journal::open(&path)?;
    for run in journal.runs()? {
        let pace = &run.what["pace"];
        if pace.is_null() || pace == "live" {
            // A live run wrote to the live memory as it went; it names no pace.
            continue;
        }
        facts.extend(Memory::rebuild(&journal.events(&run.run)?, Rules::default())?.all()?);
    }
    Ok(facts)
}
