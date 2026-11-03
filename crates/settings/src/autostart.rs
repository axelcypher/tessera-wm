//! The "Start Tessera when I sign in" switch of the Daemon page.
//!
//! It manages the same login entry as `tesserac autostart` (shared code:
//! [`tessera_common::autostart`]). That entry is a Windows setting, not a key of tessera.toml:
//! a change takes effect at once and never marks the document as changed. The entry is read
//! when the application starts, when the Daemon page is shown and after every change; each is
//! a single registry call that takes microseconds, so it runs on the UI thread.
//!
//! When the Daemon page is shown, the worker thread also looks for the elevated scheduled task
//! of "Running elevated" ([`tessera_common::autostart::find_elevated_task`], which asks the Task
//! Scheduler and is too slow for the UI thread); [`Autostart::task_text`] then advises leaving the
//! switch off.

use std::path::{Path, PathBuf};

use tessera_common::autostart::{self as shared, Mismatch, RunKey, Status, Target};

use crate::strings as s;

/// What the user asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Write the entry.
    Enable,
    /// Remove the entry.
    Disable,
    /// Rewrite an entry that starts something else for this installation and file.
    Fix,
}

/// The entry as last read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// This system has no login entries (only Windows has).
    Unavailable,
    /// The entry could not be read.
    Unreadable(String),
    /// There is no entry.
    Off,
    /// The entry starts this installation with the edited file.
    On(String),
    /// The entry starts another program or another configuration file.
    Different {
        /// The stored command line.
        command_line: String,
        /// How it differs.
        mismatches: Vec<Mismatch>,
    },
}

impl State {
    /// Whether an entry exists (the switch is on).
    #[must_use]
    pub fn is_on(&self) -> bool {
        matches!(self, Self::On(_) | Self::Different { .. })
    }
}

/// The result of a request, shown as a notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// It worked.
    pub ok: bool,
    /// The message.
    pub text: String,
}

/// The switch: where the entry lives, what it should start and what it starts now.
pub struct Autostart {
    key: Box<dyn RunKey + Send>,
    target: Target,
    state: State,
    /// The path of the scheduled task that starts Tessera elevated at sign-in (as last found).
    elevated_task: Option<String>,
    /// Scheduled tasks this user may not read, when no readable one starts Tessera elevated (as
    /// last found).
    unreadable_tasks: Vec<String>,
}

impl std::fmt::Debug for Autostart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Autostart")
            .field("target", &self.target)
            .field("state", &self.state)
            .field("elevated_task", &self.elevated_task)
            .field("unreadable_tasks", &self.unreadable_tasks)
            .finish_non_exhaustive()
    }
}

impl Autostart {
    /// The switch for `target`, read from `key`.
    #[must_use]
    pub fn new(key: Box<dyn RunKey + Send>, target: Target) -> Self {
        let mut autostart = Self { key, target, state: State::Off, elevated_task: None, unreadable_tasks: Vec::new() };
        autostart.refresh();
        autostart
    }

    /// The switch of this installation (`tessera.exe` next to the settings application) for the
    /// edited file, in the registry: `--config` only when the file is not the default one.
    #[must_use]
    pub fn for_file(edited: &Path) -> Self {
        let target = Target::this_installation(Some(edited)).without_default_config();
        Self::new(Box::new(shared::RegistryRunKey::run()), target)
    }

    /// The entry as last read.
    #[must_use]
    pub fn state(&self) -> &State {
        &self.state
    }

    /// The path of the scheduled task that starts Tessera elevated at sign-in, if one was found.
    #[must_use]
    pub fn elevated_task(&self) -> Option<&str> {
        self.elevated_task.as_deref()
    }

    /// Remembers what the search found in the Task Scheduler (see
    /// [`shared::TaskSearch::unknown`] for the tasks that cannot be read).
    pub fn set_task_search(&mut self, search: &shared::TaskSearch) {
        self.elevated_task = search.elevated.as_ref().map(|t| t.path.clone());
        self.unreadable_tasks = search.unknown().to_vec();
    }

    /// The advice shown when a scheduled task starts Tessera elevated at sign-in, or might
    /// (`None`: no task does). With the switch on as well, two instances start; whichever is
    /// first stays, so Tessera may run without administrator rights.
    #[must_use]
    pub fn task_text(&self) -> Option<String> {
        let Some(task) = self.elevated_task.as_deref() else {
            if self.unreadable_tasks.is_empty() {
                return None;
            }
            return Some(s::AUTOSTART_TASK_UNREADABLE.replace("{tasks}", &self.unreadable_tasks.join(", ")));
        };
        let text = if self.state.is_on() { s::AUTOSTART_TASK_AND_SWITCH } else { s::AUTOSTART_TASK };
        Some(text.replace("{task}", task))
    }

    /// The configuration file passed with `--config` (`None`: the default file).
    #[must_use]
    pub fn config(&self) -> Option<&Path> {
        self.target.config.as_deref()
    }

    /// The program the entry should start.
    #[must_use]
    pub fn exe(&self) -> &Path {
        &self.target.exe
    }

    /// Reads the entry again.
    pub fn refresh(&mut self) {
        self.state = if self.key.available() {
            match shared::status(self.key.as_ref(), &self.target) {
                Ok(Status::Disabled) => State::Off,
                Ok(Status::Enabled(entry)) => State::On(entry.command_line),
                Ok(Status::Different(entry, mismatches)) => {
                    State::Different { command_line: entry.command_line, mismatches }
                }
                Err(e) => State::Unreadable(e.to_string()),
            }
        } else {
            State::Unavailable
        };
    }

    /// Carries out `request` and reads the entry again.
    pub fn apply(&mut self, request: Request) -> Outcome {
        let result = match request {
            Request::Enable | Request::Fix => shared::enable(self.key.as_ref(), &self.target).map(drop),
            Request::Disable => shared::disable(self.key.as_ref()),
        };
        self.refresh();
        match (request, result) {
            (Request::Enable, Ok(())) => {
                Outcome { ok: true, text: self.started_with("Tessera starts when you sign in") }
            }
            (Request::Fix, Ok(())) => {
                Outcome { ok: true, text: self.started_with("The sign-in entry now starts this installation") }
            }
            (Request::Disable, Ok(())) => {
                Outcome { ok: true, text: "Tessera no longer starts when you sign in.".to_owned() }
            }
            (Request::Enable | Request::Fix, Err(e)) => {
                Outcome { ok: false, text: format!("Cannot write the sign-in entry: {e}") }
            }
            (Request::Disable, Err(e)) => Outcome { ok: false, text: format!("Cannot remove the sign-in entry: {e}") },
        }
    }

    fn started_with(&self, text: &str) -> String {
        match self.config() {
            Some(c) => format!("{text}, with {}.", c.display()),
            None => format!("{text}."),
        }
    }

    /// The line under the switch: what the entry does, or why it needs fixing.
    #[must_use]
    pub fn status_text(&self) -> String {
        match &self.state {
            State::Unavailable => "Only on Windows.".to_owned(),
            State::Unreadable(e) => format!("Cannot read the sign-in entry: {e}"),
            State::Off => "Off. Start Tessera yourself, or turn this on.".to_owned(),
            State::On(line) => format!("On: {line}"),
            State::Different { mismatches, .. } => {
                let mut parts = Vec::new();
                for m in mismatches {
                    parts.push(match m {
                        Mismatch::Program(p) => format!(
                            "The entry starts another program: {p} (an old install location?). This installation is \
                             {}.",
                            self.exe().display()
                        ),
                        Mismatch::Config(registered) => format!(
                            "The entry starts Tessera with {}, but these settings edit {}.",
                            describe(registered.as_deref().map(PathBuf::from).as_deref()),
                            describe(self.config())
                        ),
                    });
                }
                parts.join(" ")
            }
        }
    }
}

fn describe(config: Option<&Path>) -> String {
    config.map_or_else(|| "the default configuration file".to_owned(), |c| c.display().to_string())
}

#[cfg(test)]
mod tests {
    use tessera_common::autostart::{MemoryRunKey, VALUE_NAME};

    use super::*;

    fn elevated(path: &str) -> shared::TaskSearch {
        let task = shared::ScheduledTask { path: path.into(), ..shared::ScheduledTask::default() };
        shared::TaskSearch { elevated: Some(task), unreadable: Vec::new() }
    }

    fn target(config: Option<&str>) -> Target {
        Target {
            exe: PathBuf::from(r"C:\Program Files\Tessera\tessera.exe"),
            config: config.map(PathBuf::from),
            default_config: PathBuf::from(r"C:\Users\me\.config\tessera\tessera.toml"),
        }
    }

    #[test]
    fn the_switch_writes_and_removes_the_entry() {
        let key = MemoryRunKey::default();
        let mut a = Autostart::new(Box::new(key.clone()), target(Some(r"D:\dotfiles\tessera.toml")));
        assert_eq!(a.state(), &State::Off);
        let outcome = a.apply(Request::Enable);
        assert!(outcome.ok);
        assert_eq!(outcome.text, r"Tessera starts when you sign in, with D:\dotfiles\tessera.toml.");
        let line = r#""C:\Program Files\Tessera\tessera.exe" --config D:\dotfiles\tessera.toml"#;
        assert_eq!(key.value(VALUE_NAME).as_deref(), Some(line));
        assert_eq!(a.state(), &State::On(line.to_owned()));
        assert_eq!(a.status_text(), format!("On: {line}"));
        let outcome = a.apply(Request::Disable);
        assert_eq!(outcome, Outcome { ok: true, text: "Tessera no longer starts when you sign in.".into() });
        assert_eq!(key.value(VALUE_NAME), None);
        assert_eq!(a.state(), &State::Off);
    }

    #[test]
    fn stale_entries_are_fixed() {
        let key = MemoryRunKey::with(VALUE_NAME, r#""C:\Old Place\tessera.exe" --config E:\old.toml"#);
        let mut a = Autostart::new(Box::new(key.clone()), target(None));
        assert!(a.state().is_on());
        assert_eq!(
            a.status_text(),
            r"The entry starts another program: C:\Old Place\tessera.exe (an old install location?). This installation is C:\Program Files\Tessera\tessera.exe. The entry starts Tessera with E:\old.toml, but these settings edit the default configuration file."
        );
        let outcome = a.apply(Request::Fix);
        assert_eq!(outcome.text, "The sign-in entry now starts this installation.");
        assert_eq!(key.value(VALUE_NAME).as_deref(), Some(r#""C:\Program Files\Tessera\tessera.exe""#));
        assert!(matches!(a.state(), State::On(_)));
    }

    #[test]
    fn failures_and_other_systems() {
        let key = MemoryRunKey::default();
        let mut a = Autostart::new(Box::new(key.clone()), target(None));
        key.fail(Some("Access is denied."));
        let outcome = a.apply(Request::Enable);
        assert!(!outcome.ok);
        assert_eq!(outcome.text, "Cannot write the sign-in entry: Access is denied.");
        assert_eq!(a.state(), &State::Unreadable("Access is denied.".into()));
        assert!(!a.apply(Request::Disable).ok);
        let a = Autostart::new(Box::new(MemoryRunKey::unavailable()), target(None));
        assert_eq!(a.state(), &State::Unavailable);
        assert_eq!(a.status_text(), "Only on Windows.");
    }

    /// P6v5-N2: with an elevated scheduled task, the switch advises staying off, and warns when
    /// it is on.
    #[test]
    fn an_elevated_task_is_pointed_out() {
        let key = MemoryRunKey::default();
        let mut a = Autostart::new(Box::new(key.clone()), target(None));
        assert_eq!(a.task_text(), None);
        a.set_task_search(&elevated(r"\Tessera"));
        assert_eq!(a.elevated_task(), Some(r"\Tessera"));
        assert_eq!(
            a.task_text().as_deref(),
            Some(r"The scheduled task \Tessera starts Tessera elevated when you sign in. Leave this switch off.")
        );
        assert!(a.apply(Request::Enable).ok, "the switch still works");
        assert!(a.task_text().is_some_and(|t| t.contains("also starts Tessera") && t.contains("turn this switch off")));
        // The task is kept when the entry is read again; the search sets it.
        a.refresh();
        assert!(a.task_text().is_some());
        a.set_task_search(&shared::TaskSearch::default());
        assert_eq!(a.task_text(), None);
    }

    /// P6v6-N2: a scheduled task this user may not read could start Tessera elevated; the switch
    /// says so instead of only the debug log. A readable elevated task takes precedence.
    #[test]
    fn unreadable_tasks_are_pointed_out() {
        let mut a = Autostart::new(Box::new(MemoryRunKey::default()), target(None));
        let unreadable = vec![r"\Tessera".to_owned(), r"\Other".to_owned()];
        a.set_task_search(&shared::TaskSearch { elevated: None, unreadable: unreadable.clone() });
        assert_eq!(
            a.task_text().as_deref(),
            Some(
                "Scheduled tasks that cannot be read: \\Tessera, \\Other. If one of them starts Tessera elevated \
                 when you sign in, leave this switch off."
            )
        );
        let elevated = shared::ScheduledTask { path: r"\Admin".into(), ..shared::ScheduledTask::default() };
        a.set_task_search(&shared::TaskSearch { elevated: Some(elevated), unreadable });
        assert_eq!(a.elevated_task(), Some(r"\Admin"));
        assert!(a.task_text().is_some_and(|t| t.starts_with(r"The scheduled task \Admin starts Tessera")));
        a.set_task_search(&shared::TaskSearch::default());
        assert_eq!(a.task_text(), None);
    }

    /// P6v5-N3: a configuration file whose path Windows would change at sign-in is not written.
    #[test]
    fn a_path_with_a_variable_is_refused() {
        let key = MemoryRunKey::default();
        key.set_variable("USERNAME", "me");
        let mut a = Autostart::new(Box::new(key.clone()), target(Some(r"D:\%USERNAME%\tessera.toml")));
        let outcome = a.apply(Request::Enable);
        assert!(!outcome.ok);
        assert!(
            outcome.text.starts_with("Cannot write the sign-in entry: Windows would replace %USERNAME%"),
            "{outcome:?}"
        );
        assert_eq!(key.value(VALUE_NAME), None);
        assert_eq!(a.state(), &State::Off);
    }
}
