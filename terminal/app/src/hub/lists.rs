//! Tickers and watchlists: the core list, the user's lists and their edits.

use super::*;

/// Whether a word can be a ticker (`BRK.B` too).
pub fn is_ticker(s: &str) -> bool {
    (1..=10).contains(&s.len())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
        && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
}

/// The ticker sets of `tickers/*.tkrs` (plan 11.4): a name and its symbols, `#` lines and
/// blanks skipped, symbols split on commas and whitespace, `include "other"` pulling in
/// another set.
pub fn ticker_sets(dir: &std::path::Path) -> Vec<(String, Vec<String>)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let read =
        |name: &str| std::fs::read_to_string(dir.join(format!("{name}.tkrs"))).unwrap_or_default();
    fn expand(text: &str, read: &dyn Fn(&str) -> String, depth: u8, out: &mut Vec<String>) {
        for l in text.lines().map(str::trim).filter(|l| !l.starts_with('#') && !l.is_empty()) {
            if let Some(rest) = l.strip_prefix("include") {
                if depth < 4 {
                    expand(&read(rest.trim().trim_matches('"')), read, depth + 1, out);
                }
                continue;
            }
            for w in l.split(|c: char| c == ',' || c.is_whitespace()).filter(|w| !w.is_empty()) {
                let w = w.to_uppercase();
                if is_ticker(&w) && !out.contains(&w) {
                    out.push(w);
                }
            }
        }
    }
    let mut out: Vec<(String, Vec<String>)> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension()? != "tkrs" {
                return None;
            }
            let mut symbols = Vec::new();
            expand(&std::fs::read_to_string(&p).ok()?, &read, 0, &mut symbols);
            Some((p.file_stem()?.to_str()?.to_string(), symbols))
        })
        .collect();
    out.sort();
    out
}

/// The first list: fifty of the largest US companies, roughly by size, the first thirty on
/// the realtime stream (the demo market has all of them, stage D).
pub(super) const CORE: [&str; 50] = [
    "NVDA", "AAPL", "MSFT", "GOOGL", "AMZN", "META", "AVGO", "TSLA", "LLY", "JPM", "V", "WMT",
    "ORCL", "MA", "XOM", "NFLX", "COST", "JNJ", "HD", "ABBV", "BAC", "PG", "UNH", "AMD", "KO",
    "GE", "CVX", "CSCO", "IBM", "CRM", "WFC", "MS", "GS", "MRK", "PEP", "TMO", "ABT", "MCD", "DIS",
    "CAT", "QCOM", "TXN", "AMAT", "ADBE", "INTC", "PFE", "COP", "BA", "HON", "CRWD",
];

/// The watchlists of the settings; on the first start the ticker sets of `tickers/` and the
/// automatic lists. The automatic lists are always there, after the user's own.
pub(super) fn lists_of(prefs: &Prefs) -> Vec<WatchList> {
    let mut lists: Vec<WatchList> = prefs.watchlists.iter().filter(|l| !l.auto).cloned().collect();
    for l in &mut lists {
        let before = l.symbols.len();
        l.symbols.retain(|s| is_ticker(s));
        l.live = l.live.saturating_sub(before - l.symbols.len()).min(l.symbols.len());
    }
    if lists.is_empty() {
        lists.push(WatchList {
            name: "Core".into(),
            auto: false,
            rule: String::new(),
            symbols: CORE.iter().map(|s| s.to_string()).collect(),
            intent: Vec::new(),
            live: MAX_REALTIME,
        });
        for (name, symbols) in ticker_sets(&nt_data::paths::tickers()) {
            let live = symbols.len().min(MAX_REALTIME);
            lists.push(WatchList {
                name,
                auto: false,
                rule: String::new(),
                symbols,
                intent: Vec::new(),
                live,
            });
        }
    }
    for (name, rule) in AUTO_LISTS {
        lists.push(WatchList {
            name: name.into(),
            auto: true,
            rule: rule.into(),
            symbols: Vec::new(),
            intent: Vec::new(),
            live: 0,
        });
    }
    lists
}

impl Hub {
    pub fn list_symbols(&self) -> Vec<String> {
        self.world.lists.get(self.list).map(|l| l.symbols.clone()).unwrap_or_default()
    }

    /// Next or previous symbol in the open list.
    pub fn step_symbol(&mut self, d: isize, cx: &mut Context<Self>) {
        let syms = self.list_symbols();
        if syms.is_empty() {
            return;
        }
        let i = syms
            .iter()
            .position(|s| *s == self.symbol)
            .map_or(0, |i| (i as isize + d).rem_euclid(syms.len() as isize) as usize);
        let s = syms[i].clone();
        self.set_symbol(&s, cx);
    }

    pub fn step_list(&mut self, d: isize, cx: &mut Context<Self>) {
        let n = self.world.lists.len() as isize;
        if n == 0 {
            return;
        }
        let i = (self.list as isize + d).rem_euclid(n) as usize;
        self.set_list(i, cx);
    }

    /// Open list `i`: its top goes on the stream.
    pub fn set_list(&mut self, i: usize, cx: &mut Context<Self>) {
        if i >= self.world.lists.len() {
            return;
        }
        self.list = i;
        self.prefs.list = i;
        self.snap_at = 0;
        self.log_cmd(&format!("list {}", self.world.lists[i].name));
        self.save();
        cx.notify();
    }

    /// Keeps the user's lists in the settings.
    pub(super) fn save_lists(&mut self) {
        self.prefs.watchlists = self.world.lists.iter().filter(|l| !l.auto).cloned().collect();
        self.save();
    }

    /// Add `s` to list `i` (a list of the user's own): to its realtime top while there is
    /// room, else below.
    pub fn add_to(&mut self, s: &str, i: usize, cx: &mut Context<Self>) -> Option<String> {
        let s = s.trim().to_uppercase();
        self.world.ensure_symbol(&s, "");
        let l = self.world.lists.get_mut(i).filter(|l| !l.auto)?;
        if !l.symbols.contains(&s) {
            if l.live < MAX_REALTIME {
                l.symbols.insert(l.live, s.clone());
                l.live += 1;
            } else {
                l.symbols.push(s.clone());
            }
        }
        let n = l.name.clone();
        self.log_cmd(&format!("watch add {s} \"{n}\""));
        self.save_lists();
        self.snap_at = 0;
        cx.notify();
        Some(n)
    }

    /// Remove `s` from list `i`.
    pub fn remove_from(&mut self, s: &str, i: usize, cx: &mut Context<Self>) -> Option<String> {
        let l = self.world.lists.get_mut(i).filter(|l| !l.auto)?;
        if let Some(k) = l.symbols.iter().position(|x| x == s) {
            l.symbols.remove(k);
            if k < l.live {
                l.live -= 1;
            }
        }
        l.intent.retain(|(x, _)| x != s);
        let n = l.name.clone();
        self.log_cmd(&format!("watch remove {s} \"{n}\""));
        self.save_lists();
        cx.notify();
        Some(n)
    }

    /// Moves `s` between the realtime top and the rest of the open list; `false` when the
    /// top is full (30).
    pub fn move_realtime(&mut self, s: &str, up: bool, cx: &mut Context<Self>) -> bool {
        let i = self.list;
        let Some(l) = self.world.lists.get_mut(i).filter(|l| !l.auto) else { return false };
        let Some(k) = l.symbols.iter().position(|x| x == s) else { return false };
        if up && k >= l.live {
            if l.live >= MAX_REALTIME {
                return false;
            }
            let x = l.symbols.remove(k);
            l.symbols.insert(l.live, x);
            l.live += 1;
        } else if !up && k < l.live {
            let x = l.symbols.remove(k);
            l.live -= 1;
            l.symbols.insert(l.live, x);
        }
        self.log_cmd(&format!("watch {} {s}", if up { "realtime" } else { "rest" }));
        self.save_lists();
        cx.notify();
        true
    }

    /// A new list, opened at once.
    pub fn create_list(&mut self, name: &str, symbols: Vec<String>, cx: &mut Context<Self>) {
        for s in &symbols {
            self.world.ensure_symbol(s, "");
        }
        let at = self.world.lists.iter().position(|l| l.auto).unwrap_or(self.world.lists.len());
        let live = symbols.len().min(MAX_REALTIME);
        self.world.lists.insert(
            at,
            WatchList {
                name: name.to_string(),
                auto: false,
                rule: String::new(),
                symbols,
                intent: Vec::new(),
                live,
            },
        );
        self.log_cmd(&format!("list new \"{name}\""));
        self.save_lists();
        self.set_list(at, cx);
    }

    pub fn rename_list(&mut self, i: usize, name: &str, cx: &mut Context<Self>) {
        if let Some(l) = self.world.lists.get_mut(i).filter(|l| !l.auto) {
            l.name = name.to_string();
        }
        self.log_cmd(&format!("list rename \"{name}\""));
        self.save_lists();
        cx.notify();
    }

    /// Delete list `i` (one of the user's own, never the last of them).
    pub fn delete_list(&mut self, i: usize, cx: &mut Context<Self>) -> Option<String> {
        let own = self.world.lists.iter().filter(|l| !l.auto).count();
        if own <= 1 || self.world.lists.get(i).is_none_or(|l| l.auto) {
            return None;
        }
        let l = self.world.lists.remove(i);
        self.log_cmd(&format!("list delete \"{}\"", l.name));
        self.save_lists();
        self.set_list(i.saturating_sub(1), cx);
        Some(l.name)
    }

    pub fn toggle_watch(&mut self, cx: &mut Context<Self>) {
        let s = self.symbol.clone();
        let i = self.list;
        if self.world.lists.get(i).is_some_and(|l| l.symbols.contains(&s)) {
            self.remove_from(&s, i, cx);
        } else {
            self.add_to(&s, i, cx);
        }
    }
}
