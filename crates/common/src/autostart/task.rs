//! The elevated scheduled task of `docs/installation.md` ("Running elevated"): a task that
//! starts Tessera with the highest privileges when the user signs in. Next to it, the login entry
//! of the Run key would start a second, unelevated Tessera; whichever starts first stays, so
//! Tessera might run without administrator rights. [`find_elevated_task`] lets the settings
//! application point that out.
//!
//! The Task Scheduler is only read, never changed. Only the root folder is looked at (where the
//! documented `schtasks /Create /TN "Tessera" …` puts the task), and only the tasks this user may
//! read.

use std::io;

/// A scheduled task, as far as it matters here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScheduledTask {
    /// Its path in the Task Scheduler (`\Tessera`).
    pub path: String,
    /// Whether it is enabled.
    pub enabled: bool,
    /// Whether it runs with the highest privileges ("Run with highest privileges", `/RL HIGHEST`).
    pub highest: bool,
    /// Whether it has an enabled logon trigger (`/SC ONLOGON`).
    pub at_logon: bool,
    /// The programs its actions start.
    pub programs: Vec<String>,
}

impl ScheduledTask {
    /// Whether it starts Tessera elevated when the user signs in: it is enabled, runs with the
    /// highest privileges, has a logon trigger, and is named `Tessera` or starts a
    /// `tessera.exe`.
    #[must_use]
    pub fn starts_tessera_elevated(&self) -> bool {
        let name = self.path.rsplit('\\').next().unwrap_or(&self.path);
        let starts_tessera = self.programs.iter().any(|program| {
            let program = program.trim().trim_matches('"');
            program.rsplit(['\\', '/']).next().is_some_and(|file| file.eq_ignore_ascii_case("tessera.exe"))
        });
        self.enabled && self.highest && self.at_logon && (name.eq_ignore_ascii_case("Tessera") || starts_tessera)
    }
}

/// What [`find_elevated_task`] found in the root folder of the Task Scheduler.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskSearch {
    /// The task that starts Tessera elevated when the user signs in, if there is one.
    pub elevated: Option<ScheduledTask>,
    /// The tasks this user may not read (their path, or their place in the folder when even that
    /// is hidden): any of them might start Tessera elevated. A task that another administrator
    /// account created can be such a task.
    pub unreadable: Vec<String>,
}

impl TaskSearch {
    /// The tasks that may start Tessera elevated without this user knowing: only when no readable
    /// task does.
    #[must_use]
    pub fn unknown(&self) -> &[String] {
        if self.elevated.is_some() { &[] } else { &self.unreadable }
    }
}

/// Looks for the scheduled task that starts Tessera elevated when the user signs in (see
/// [`ScheduledTask::starts_tessera_elevated`]) and lists the tasks that cannot be read. It asks
/// the Task Scheduler service, which takes some milliseconds: call it on a background thread. Off
/// Windows there are no tasks.
pub fn find_elevated_task() -> io::Result<TaskSearch> {
    let (tasks, unreadable) = imp::root_tasks()?;
    Ok(TaskSearch { elevated: tasks.into_iter().find(ScheduledTask::starts_tessera_elevated), unreadable })
}

#[cfg(windows)]
mod imp {
    use std::io;

    use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, VARIANT_BOOL};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::System::TaskScheduler::{
        IExecAction, IRegisteredTask, ITaskService, TASK_ACTION_EXEC, TASK_ACTION_TYPE, TASK_ENUM_HIDDEN,
        TASK_RUNLEVEL_HIGHEST, TASK_RUNLEVEL_TYPE, TASK_TRIGGER_LOGON, TASK_TRIGGER_TYPE2, TaskScheduler,
    };
    use windows::Win32::System::Variant::{VARIANT, VT_I4};
    use windows::core::{BSTR, Interface};

    use super::ScheduledTask;

    /// Balances a successful `CoInitializeEx` on this thread.
    struct Com(bool);

    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: matches the successful `CoInitializeEx` of this thread; every COM
                // object of `root_tasks` is released before (declared after the guard).
                unsafe { CoUninitialize() };
            }
        }
    }

    fn error(e: &windows::core::Error) -> io::Error {
        io::Error::other(format!("Task Scheduler: {}", e.message()))
    }

    /// A VARIANT holding the 32 bit integer `value` (the index of a collection item).
    fn int(value: i32) -> VARIANT {
        let mut v = VARIANT::default();
        // SAFETY: a zeroed VARIANT made a VT_I4: the type tag and the matching union member,
        // a plain integer that owns nothing.
        unsafe {
            let inner = &mut *v.Anonymous.Anonymous;
            inner.vt = VT_I4;
            inner.Anonymous.lVal = value;
        }
        v
    }

    /// The tasks of the root folder, and the ones this user may not read.
    pub(super) fn root_tasks() -> io::Result<(Vec<ScheduledTask>, Vec<String>)> {
        // SAFETY: no reserved pointer; balanced by `Com` when it succeeds.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // A thread in a single threaded apartment already (RPC_E_CHANGED_MODE) can use COM too.
        if hr.is_err() && hr != RPC_E_CHANGED_MODE {
            return Err(error(&hr.into()));
        }
        let _com = Com(hr.is_ok());
        // SAFETY: COM is initialised on this thread; the class and interface IDs match.
        let service: ITaskService =
            unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }.map_err(|e| error(&e))?;
        let local = VARIANT::default();
        // SAFETY: empty VARIANTs: this computer, as the current user.
        unsafe { service.Connect(&local, &local, &local, &local) }.map_err(|e| error(&e))?;
        // SAFETY: plain COM calls on live interfaces.
        let tasks =
            unsafe { service.GetFolder(&BSTR::from("\\")).and_then(|folder| folder.GetTasks(TASK_ENUM_HIDDEN.0)) }
                .map_err(|e| error(&e))?;
        // SAFETY: as above.
        let count = unsafe { tasks.Count() }.map_err(|e| error(&e))?;
        let (mut out, mut unreadable) = (Vec::new(), Vec::new());
        for i in 1..=count {
            // SAFETY: as above; the collection counts from 1.
            let task = unsafe { tasks.get_Item(&int(i)) };
            match task.as_ref().map_err(Clone::clone).and_then(describe) {
                Ok(task) => out.push(task),
                Err(e) => {
                    // Most likely a task of another account this user may not read. It might
                    // still start Tessera elevated: it is reported, not only logged.
                    // SAFETY: a plain COM call on a live interface.
                    let path = task.ok().and_then(|t| unsafe { t.Path() }.ok()).map(|p| p.to_string());
                    let name = path.unwrap_or_else(|| format!("number {i} of the root folder"));
                    tracing::warn!("cannot read the scheduled task {name}: {}", e.message());
                    unreadable.push(name);
                }
            }
        }
        Ok((out, unreadable))
    }

    fn describe(task: &IRegisteredTask) -> windows::core::Result<ScheduledTask> {
        // SAFETY: plain COM calls on live interfaces; every out pointer is a local of the
        // matching type, and the collections count from 1.
        unsafe {
            let definition = task.Definition()?;
            let mut level = TASK_RUNLEVEL_TYPE::default();
            definition.Principal()?.RunLevel(&raw mut level)?;
            let triggers = definition.Triggers()?;
            let mut count = 0;
            triggers.Count(&raw mut count)?;
            let mut at_logon = false;
            for i in 1..=count {
                let trigger = triggers.get_Item(i)?;
                let mut kind = TASK_TRIGGER_TYPE2::default();
                trigger.Type(&raw mut kind)?;
                let mut enabled = VARIANT_BOOL::default();
                trigger.Enabled(&raw mut enabled)?;
                at_logon |= kind == TASK_TRIGGER_LOGON && enabled.0 != 0;
            }
            let actions = definition.Actions()?;
            let mut count = 0;
            actions.Count(&raw mut count)?;
            let mut programs = Vec::new();
            for i in 1..=count {
                let action = actions.get_Item(i)?;
                let mut kind = TASK_ACTION_TYPE::default();
                action.Type(&raw mut kind)?;
                if kind == TASK_ACTION_EXEC {
                    let mut path = BSTR::new();
                    action.cast::<IExecAction>()?.Path(&raw mut path)?;
                    programs.push(path.to_string());
                }
            }
            Ok(ScheduledTask {
                path: task.Path()?.to_string(),
                enabled: task.Enabled()?.0 != 0,
                highest: level == TASK_RUNLEVEL_HIGHEST,
                at_logon,
                programs,
            })
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io;

    use super::ScheduledTask;

    pub(super) fn root_tasks() -> io::Result<(Vec<ScheduledTask>, Vec<String>)> {
        Ok((Vec::new(), Vec::new()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn documented() -> ScheduledTask {
        // What `schtasks /Create /TN "Tessera" /TR "\"$exe\"" /SC ONLOGON /RL HIGHEST` creates.
        ScheduledTask {
            path: r"\Tessera".into(),
            enabled: true,
            highest: true,
            at_logon: true,
            programs: vec![r#""C:\Program Files\Tessera\tessera.exe""#.into()],
        }
    }

    /// P6v5-N2: the task of "Running elevated" is recognised, also under another name or
    /// starting another `tessera.exe`; tasks that do not start Tessera elevated at sign-in are not.
    #[test]
    fn the_elevated_task_is_recognised() {
        assert!(documented().starts_tessera_elevated());
        let renamed = ScheduledTask { path: r"\Window manager".into(), ..documented() };
        assert!(renamed.starts_tessera_elevated());
        let elsewhere = ScheduledTask {
            path: r"\WM".into(),
            programs: vec![r"%LOCALAPPDATA%\Programs\Tessera\TESSERA.EXE".into(), "cmd.exe".into()],
            ..documented()
        };
        assert!(elsewhere.starts_tessera_elevated());
        let by_name = ScheduledTask { programs: vec![r"C:\tools\start-wm.cmd".into()], ..documented() };
        assert!(by_name.starts_tessera_elevated(), "named Tessera");

        for not in [
            ScheduledTask { enabled: false, ..documented() },
            ScheduledTask { highest: false, ..documented() },
            ScheduledTask { at_logon: false, ..documented() },
            ScheduledTask { path: r"\Other".into(), programs: vec![r"C:\x\tesserac.exe".into()], ..documented() },
            ScheduledTask { path: r"\Other".into(), programs: Vec::new(), ..documented() },
            ScheduledTask { path: r"\Other".into(), programs: vec![r"C:\x\not-tessera.exe".into()], ..documented() },
        ] {
            assert!(!not.starts_tessera_elevated(), "{not:?}");
        }
    }

    /// Reading the Task Scheduler works without administrator rights (it only reads; on Windows
    /// it asks the real service, elsewhere there are no tasks).
    #[test]
    fn the_task_scheduler_can_be_read() {
        let found = find_elevated_task();
        assert!(found.is_ok(), "{found:?}");
        if !cfg!(windows) {
            assert_eq!(found.ok(), Some(TaskSearch::default()));
        }
    }

    /// P6v6-N2: tasks that cannot be read are reported, unless a readable task already starts
    /// Tessera elevated.
    #[test]
    fn unreadable_tasks_matter_only_without_a_known_task() {
        let unreadable = vec![r"\Tessera".to_owned()];
        let search = TaskSearch { elevated: None, unreadable: unreadable.clone() };
        assert_eq!(search.unknown(), unreadable.as_slice());
        let search = TaskSearch { elevated: Some(documented()), unreadable };
        assert!(search.unknown().is_empty());
        assert!(TaskSearch::default().unknown().is_empty());
    }
}
