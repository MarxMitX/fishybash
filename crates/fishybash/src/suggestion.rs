//! The grey suggestion: where it comes from and when it is recomputed.
//!
//! Sources, in this order:
//! 1. History: Bash's own (immediately, on every redisplay) or atuin if it
//!    records this shell (when idle, because it runs a program),
//! 2. Bash's completion (when idle; commands that are too slow are skipped).
//!
//! The last answer is carried over as long as the user types exactly the
//! suggestion. This is exact, not an approximation: the newest match for "ab"
//! is also the newest for "abc" if it continues with "c". That holds for
//! Bash's history, for atuin (directory first, then global) and for the
//! completion (common prefix of all candidates).

use std::time::{Duration, Instant};

use fishybash_core::{cmdline, suggest};

use crate::state::{State, Suggestions, with};
use crate::{atuin, complete, rl};

/// From this duration on, a completion counts as too slow for suggestions.
const SLOW_COMPLETION: Duration = Duration::from_millis(250);

/// On every redisplay: determine the suggestion for the current line or
/// schedule it for the idle time.
pub fn update(s: &mut State) {
    // Only schedule what the latest redisplay needs, not e.g. the line from
    // before Ctrl-U or before the list was opened.
    s.suggest.current = None;
    s.suggest.pending = false;
    let (line, point, end) = (rl::line(), rl::point(), rl::end());
    if s.menu.is_some() || point != end || line.is_empty() || rl::searching() {
        return;
    }
    if let Some((old_line, old)) = &s.suggest.last {
        if old_line.as_slice() == line {
            s.suggest.current = old.clone();
            return;
        }
        if let Some(rest) = old.as_deref().and_then(|o| suggest::carry_over(old_line, o, line)) {
            s.suggest.current = Some(rest.to_vec());
            return;
        }
    }
    if s.atuin().is_none() {
        let found = history_match(&mut s.suggest, line);
        if found.is_some() || !wants_completion(s, line) {
            s.suggest.current = found.clone();
            s.suggest.last = Some((line.to_vec(), found));
            return;
        }
    }
    s.suggest.pending = true;
}

/// The newest entry in Bash's history that starts with `line` (missing rest).
fn history_match(sug: &mut Suggestions, line: &[u8]) -> Option<Vec<u8>> {
    if sug.history_miss.as_deref().is_some_and(|miss| line.starts_with(miss)) {
        return None;
    }
    let found = suggest::from_history(rl::history_newest_first(), line).map(<[u8]>::to_vec);
    if found.is_none() {
        sug.history_miss = Some(line.to_vec());
    }
    found
}

fn wants_completion(s: &State, line: &[u8]) -> bool {
    s.opts.complete_suggestions && !line.last().is_some_and(u8::is_ascii_whitespace)
}

/// When idle: compute a scheduled suggestion. `true` if a new suggestion
/// should be drawn.
pub fn compute_pending() -> bool {
    let pending = with(|s| std::mem::take(&mut s.suggest.pending) && s.active);
    if !pending || !rl::at_prompt() || rl::point() != rl::end() || rl::searching() {
        return false;
    }
    let line = rl::line().to_vec();
    let found = compute(&line);
    let show = found.is_some();
    with(|s| s.suggest.last = Some((line, found)));
    show
}

/// atuin (or Bash's history if atuin fails), otherwise Bash's completion.
fn compute(line: &[u8]) -> Option<Vec<u8>> {
    if let Some(bin) = with(State::atuin) {
        match atuin::suggestion(&bin, line) {
            atuin::Answer::Found(rest) => {
                with(|s| s.suggest.atuin_failures = 0);
                return Some(rest);
            }
            atuin::Answer::Nothing => with(|s| s.suggest.atuin_failures = 0),
            atuin::Answer::Failed => {
                // Bash's history this time; atuin is only given up for the
                // session after several consecutive failures
                with(|s| s.suggest.atuin_failures = s.suggest.atuin_failures.saturating_add(1));
                if let Some(rest) = with(|s| history_match(&mut s.suggest, line)) {
                    return Some(rest);
                }
            }
        }
    }
    if !with(|s| wants_completion(s, line)) {
        return None;
    }
    // skip commands with slow completion so typing never stalls
    let command = completing_command(line);
    if with(|s| s.suggest.slow_commands.contains(&command)) {
        return None;
    }
    let started = Instant::now();
    let found = complete::suggestion();
    if started.elapsed() > SLOW_COMPLETION {
        with(|s| s.suggest.slow_commands.insert(command));
    }
    found
}

/// The command whose argument would be completed ("" = command name).
fn completing_command(line: &[u8]) -> String {
    let text = String::from_utf8_lossy(&line[..rl::point().min(line.len())]).into_owned();
    match cmdline::context(cmdline::split_word(&text).0) {
        cmdline::Context::Argument { command, .. } => command,
        cmdline::Context::CommandName => String::new(),
    }
}
