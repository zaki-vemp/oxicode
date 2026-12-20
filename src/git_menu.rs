//! Git commands beyond stage and commit: the Source Control "…" menu, the
//! commit button's options, the sync bar, the graph's commit menu, the
//! dialogs they need and the matching command-palette entries.
//!
//! Every command becomes a [`GitOp`] of plain arguments. Names typed by the
//! user are checked with git's own ref-name rules first, so a value can
//! never turn into an option.

use crate::app::OxideApp;
use crate::git::{GitOp, GitSnapshot, RepoState};
use crate::icons::{self, ci};
use crate::theme::{mix, Theme};
use crate::ui_menu;
use eframe::egui::{self, vec2, FontId, Sense, Ui};

const GIT_FETCH: char = '\u{f101}';
const REPO_PULL: char = '\u{eb40}';
const REPO_PUSH: char = '\u{eb41}';
const CLOUD_UPLOAD: char = '\u{eac3}';
const TAG_GLYPH: char = '\u{ea66}';
const STASH_GLYPH: char = '\u{ec26}';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Fetch,
    FetchPrune,
    FetchAll,
    Pull,
    PullRebase,
    PullFrom,
    Push,
    PushTo,
    ForcePush,
    Sync,
    Publish,
    CommitStaged,
    CommitAll,
    CommitAmend,
    CommitPush,
    CommitSync,
    UndoCommit,
    StageAll,
    UnstageAll,
    DiscardAll,
    Checkout,
    CreateBranch,
    CreateBranchFrom,
    RenameBranch,
    DeleteBranch,
    Merge,
    Rebase,
    AddRemote,
    RemoveRemote,
    Stash,
    StashUntracked,
    StashStaged,
    StashMessage,
    ApplyLatest,
    ApplyStash,
    PopLatest,
    PopStash,
    DropStash,
    DropAll,
    CreateTag,
    DeleteTag,
    PushTags,
    CreatePr,
    ViewPrs,
    OpenOnWeb,
    Continue,
    Abort,
    Skip,
    ShowOutput,
}

impl Cmd {
    pub fn title(self) -> &'static str {
        match self {
            Cmd::Fetch => "Fetch",
            Cmd::FetchPrune => "Fetch (Prune)",
            Cmd::FetchAll => "Fetch From All Remotes",
            Cmd::Pull => "Pull",
            Cmd::PullRebase => "Pull (Rebase)",
            Cmd::PullFrom => "Pull from…",
            Cmd::Push => "Push",
            Cmd::PushTo => "Push to…",
            Cmd::ForcePush => "Push (Force with Lease)…",
            Cmd::Sync => "Sync",
            Cmd::Publish => "Publish Branch…",
            Cmd::CommitStaged => "Commit Staged",
            Cmd::CommitAll => "Commit All",
            Cmd::CommitAmend => "Commit (Amend)",
            Cmd::CommitPush => "Commit & Push",
            Cmd::CommitSync => "Commit & Sync",
            Cmd::UndoCommit => "Undo Last Commit",
            Cmd::StageAll => "Stage All Changes",
            Cmd::UnstageAll => "Unstage All Changes",
            Cmd::DiscardAll => "Discard All Changes…",
            Cmd::Checkout => "Checkout to…",
            Cmd::CreateBranch => "Create Branch…",
            Cmd::CreateBranchFrom => "Create Branch From…",
            Cmd::RenameBranch => "Rename Branch…",
            Cmd::DeleteBranch => "Delete Branch…",
            Cmd::Merge => "Merge Branch…",
            Cmd::Rebase => "Rebase Branch…",
            Cmd::AddRemote => "Add Remote…",
            Cmd::RemoveRemote => "Remove Remote…",
            Cmd::Stash => "Stash",
            Cmd::StashUntracked => "Stash (Include Untracked)",
            Cmd::StashStaged => "Stash Staged",
            Cmd::StashMessage => "Stash with Message…",
            Cmd::ApplyLatest => "Apply Latest Stash",
            Cmd::ApplyStash => "Apply Stash…",
            Cmd::PopLatest => "Pop Latest Stash",
            Cmd::PopStash => "Pop Stash…",
            Cmd::DropStash => "Drop Stash…",
            Cmd::DropAll => "Drop All Stashes…",
            Cmd::CreateTag => "Create Tag…",
            Cmd::DeleteTag => "Delete Tag…",
            Cmd::PushTags => "Push Tags",
            Cmd::CreatePr => "Create Pull Request",
            Cmd::ViewPrs => "View Pull Requests",
            Cmd::OpenOnWeb => "Open Repository on the Web",
            Cmd::Continue => "Continue",
            Cmd::Abort => "Abort",
            Cmd::Skip => "Skip Commit",
            Cmd::ShowOutput => "Show Git Output",
        }
    }
}

/// Command palette entries, shown as "Git: <title>".
pub const PALETTE: &[Cmd] = &[
    Cmd::Fetch,
    Cmd::FetchPrune,
    Cmd::FetchAll,
    Cmd::Pull,
    Cmd::PullRebase,
    Cmd::PullFrom,
    Cmd::Push,
    Cmd::PushTo,
    Cmd::ForcePush,
    Cmd::Sync,
    Cmd::Publish,
    Cmd::CommitStaged,
    Cmd::CommitAll,
    Cmd::CommitAmend,
    Cmd::CommitPush,
    Cmd::CommitSync,
    Cmd::UndoCommit,
    Cmd::StageAll,
    Cmd::UnstageAll,
    Cmd::DiscardAll,
    Cmd::Checkout,
    Cmd::CreateBranch,
    Cmd::CreateBranchFrom,
    Cmd::RenameBranch,
    Cmd::DeleteBranch,
    Cmd::Merge,
    Cmd::Rebase,
    Cmd::AddRemote,
    Cmd::RemoveRemote,
    Cmd::Stash,
    Cmd::StashUntracked,
    Cmd::StashStaged,
    Cmd::StashMessage,
    Cmd::ApplyLatest,
    Cmd::ApplyStash,
    Cmd::PopLatest,
    Cmd::PopStash,
    Cmd::DropStash,
    Cmd::DropAll,
    Cmd::CreateTag,
    Cmd::DeleteTag,
    Cmd::PushTags,
    Cmd::CreatePr,
    Cmd::ViewPrs,
    Cmd::OpenOnWeb,
    Cmd::ShowOutput,
];

pub fn palette_cmd(title: &str) -> Option<Cmd> {
    PALETTE.iter().copied().find(|c| c.title() == title)
}

// ---------- Dialogs ----------

/// What a text field feeds into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    /// Create and switch to a branch, optionally starting at a ref.
    Branch(Option<String>),
    Rename,
    /// Tag HEAD, or the given commit.
    Tag(Option<String>),
    RemoteName,
    RemoteUrl(String),
    StashMessage,
}

/// What picking a ref does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Checkout,
    Merge,
    Rebase,
    DeleteBranch,
    BranchFrom,
    PullFrom,
    PushTo,
    Publish,
    Apply,
    Pop,
    Drop,
    DeleteTag,
    RemoveRemote,
    CreatePr,
    ViewPrs,
    OpenOnWeb,
}

pub enum Prompt {
    Input {
        input: Input,
        value: String,
        error: Option<String>,
    },
    Pick {
        pick: Pick,
        filter: String,
    },
    Confirm {
        title: String,
        body: String,
        button: &'static str,
        op: Box<GitOp>,
        /// A second, stronger choice (force delete).
        alt: Option<Box<(&'static str, GitOp)>>,
    },
}

impl Input {
    fn title(&self) -> &'static str {
        match self {
            Input::Branch(None) => "Create Branch",
            Input::Branch(Some(_)) => "Create Branch From",
            Input::Rename => "Rename Branch",
            Input::Tag(_) => "Create Tag",
            Input::RemoteName => "Add Remote",
            Input::RemoteUrl(_) => "Add Remote",
            Input::StashMessage => "Stash",
        }
    }
    fn hint(&self) -> String {
        match self {
            Input::Branch(None) => "New branch name".into(),
            Input::Branch(Some(from)) => format!("New branch name (starting at {from})"),
            Input::Rename => "New name for the current branch".into(),
            Input::Tag(None) => "Tag name (at HEAD)".into(),
            Input::Tag(Some(at)) => format!("Tag name (at {})", short(at)),
            Input::RemoteName => "Remote name, e.g. origin".into(),
            Input::RemoteUrl(name) => format!("URL for remote '{name}'"),
            Input::StashMessage => "Stash message (optional)".into(),
        }
    }
}

impl Pick {
    fn title(self) -> &'static str {
        match self {
            Pick::Checkout => "Checkout to",
            Pick::Merge => "Merge into the current branch",
            Pick::Rebase => "Rebase the current branch onto",
            Pick::DeleteBranch => "Delete branch",
            Pick::BranchFrom => "Create a branch starting at",
            Pick::PullFrom => "Pull from remote",
            Pick::PushTo => "Push to remote",
            Pick::Publish => "Publish branch to",
            Pick::Apply => "Apply stash",
            Pick::Pop => "Pop stash",
            Pick::Drop => "Drop stash",
            Pick::DeleteTag => "Delete tag",
            Pick::RemoveRemote => "Remove remote",
            Pick::CreatePr => "Create a pull request on",
            Pick::ViewPrs => "View pull requests on",
            Pick::OpenOnWeb => "Open on the web",
        }
    }
    /// With exactly one candidate there is nothing to ask.
    fn auto(self) -> bool {
        matches!(
            self,
            Pick::Publish
                | Pick::PushTo
                | Pick::PullFrom
                | Pick::CreatePr
                | Pick::ViewPrs
                | Pick::OpenOnWeb
        )
    }
}

struct Item {
    label: String,
    detail: String,
    value: String,
    remote: bool,
}

fn items(app: &OxideApp, snap: &GitSnapshot, pick: Pick) -> Option<Vec<Item>> {
    let refs = app.git.refs.as_ref()?;
    let local = |skip_current: bool| {
        refs.branches
            .iter()
            .filter(move |b| !skip_current || **b != snap.branch)
            .map(|b| Item {
                label: b.clone(),
                detail: if *b == snap.branch {
                    "current".into()
                } else {
                    String::new()
                },
                value: b.clone(),
                remote: false,
            })
    };
    let remote_branches = || {
        refs.remote_branches.iter().map(|b| Item {
            label: b.clone(),
            detail: "remote branch".into(),
            value: b.clone(),
            remote: true,
        })
    };
    let remotes = || {
        refs.remotes.iter().map(|(n, u)| Item {
            label: n.clone(),
            detail: u.clone(),
            value: n.clone(),
            remote: true,
        })
    };
    let stashes = || {
        refs.stashes.iter().enumerate().map(|(i, s)| Item {
            label: format!("stash@{{{i}}}"),
            detail: s.clone(),
            value: format!("stash@{{{i}}}"),
            remote: false,
        })
    };
    Some(match pick {
        Pick::Checkout | Pick::Merge | Pick::Rebase => {
            local(true).chain(remote_branches()).collect()
        }
        Pick::DeleteBranch => local(true).collect(),
        Pick::BranchFrom => local(false)
            .chain(remote_branches())
            .chain(refs.tags.iter().map(|t| Item {
                label: t.clone(),
                detail: "tag".into(),
                value: t.clone(),
                remote: false,
            }))
            .collect(),
        Pick::PullFrom
        | Pick::PushTo
        | Pick::Publish
        | Pick::RemoveRemote
        | Pick::CreatePr
        | Pick::ViewPrs
        | Pick::OpenOnWeb => remotes().collect(),
        Pick::Apply | Pick::Pop | Pick::Drop => stashes().collect(),
        Pick::DeleteTag => refs
            .tags
            .iter()
            .map(|t| Item {
                label: t.clone(),
                detail: String::new(),
                value: t.clone(),
                remote: false,
            })
            .collect(),
    })
}

fn short(id: &str) -> &str {
    &id[..id.len().min(8)]
}

/// git's ref-name rules (check-ref-format), plus no leading dash so a name
/// can never be read as an option.
pub fn valid_ref_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err("Enter a name.");
    }
    if name.starts_with('-') {
        return Err("A name cannot start with '-'.");
    }
    if name == "@" || name.contains("@{") {
        return Err("A name cannot be '@' or contain '@{'.");
    }
    if name.contains("..") || name.contains("//") {
        return Err("A name cannot contain '..' or '//'.");
    }
    if name.starts_with('/') || name.ends_with('/') || name.ends_with('.') {
        return Err("A name cannot start or end with '/', or end with '.'.");
    }
    if name.ends_with(".lock")
        || name
            .split('/')
            .any(|p| p.starts_with('.') || p.ends_with(".lock"))
    {
        return Err("No part of a name can start with '.' or end with '.lock'.");
    }
    if name
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || "~^:?*[\\".contains(c))
    {
        return Err("A name cannot contain spaces or any of ~ ^ : ? * [ \\.");
    }
    Ok(())
}

// ---------- Running commands ----------

fn snapshot(app: &mut OxideApp) -> Option<std::sync::Arc<GitSnapshot>> {
    let snap = app.git.snapshot.clone();
    if snap.is_none() {
        app.status("Open a folder with a Git repository first.".into());
    }
    snap
}

fn exec(app: &mut OxideApp, snap: &GitSnapshot, op: GitOp) {
    app.git.run(&snap.root, op);
}

fn ask(app: &mut OxideApp, snap: &GitSnapshot, prompt: Prompt) {
    if matches!(prompt, Prompt::Pick { .. }) {
        app.git.request_refs(&snap.root);
    }
    app.git_prompt = Some(prompt);
}

fn pick(app: &mut OxideApp, snap: &GitSnapshot, pick: Pick) {
    ask(
        app,
        snap,
        Prompt::Pick {
            pick,
            filter: String::new(),
        },
    );
}

fn input(app: &mut OxideApp, snap: &GitSnapshot, input: Input) {
    ask(
        app,
        snap,
        Prompt::Input {
            input,
            value: String::new(),
            error: None,
        },
    );
}

/// The typed commit message, or a nudge when it is empty.
fn message(app: &mut OxideApp) -> Option<String> {
    let m = app.scm_msg.trim().to_owned();
    if m.is_empty() {
        app.status("Type a commit message first.".into());
        None
    } else {
        Some(m)
    }
}

fn push_op(snap: &GitSnapshot) -> Option<GitOp> {
    snap.upstream
        .as_ref()
        .map(|_| GitOp::new("Push", &["push"]).net())
}

pub fn run(app: &mut OxideApp, cmd: Cmd) {
    let Some(snap) = snapshot(app) else {
        return;
    };
    let snap = &*snap;
    let staged = snap.staged().next().is_some();
    match cmd {
        Cmd::Fetch => exec(app, snap, GitOp::new("Fetch", &["fetch"]).net()),
        Cmd::FetchPrune => exec(app, snap, GitOp::new("Fetch", &["fetch", "--prune"]).net()),
        Cmd::FetchAll => exec(
            app,
            snap,
            GitOp::new("Fetch", &["fetch", "--all", "--prune"]).net(),
        ),
        Cmd::Pull => exec(app, snap, GitOp::new("Pull", &["pull"]).net()),
        Cmd::PullRebase => exec(app, snap, GitOp::new("Pull", &["pull", "--rebase"]).net()),
        Cmd::PullFrom => pick(app, snap, Pick::PullFrom),
        Cmd::Push => match push_op(snap) {
            Some(op) => exec(app, snap, op),
            None => pick(app, snap, Pick::Publish),
        },
        Cmd::PushTo => pick(app, snap, Pick::PushTo),
        Cmd::ForcePush => {
            app.git_prompt = Some(Prompt::Confirm {
                title: "Force Push".into(),
                body: format!(
                    "Force push '{}' to its remote? Commits on the remote that you do not have \
                     will be replaced. --force-with-lease refuses if someone else pushed since \
                     your last fetch.",
                    snap.branch
                ),
                button: "Force Push",
                op: Box::new(GitOp::new("Force Push", &["push", "--force-with-lease"]).net()),
                alt: None,
            });
        }
        Cmd::Sync => match push_op(snap) {
            Some(_) => exec(
                app,
                snap,
                GitOp::new("Sync", &["pull"]).then(&["push"]).net(),
            ),
            None => pick(app, snap, Pick::Publish),
        },
        Cmd::Publish => pick(app, snap, Pick::Publish),
        Cmd::CommitStaged => {
            if !staged {
                app.status("Stage changes before committing.".into());
            } else if let Some(m) = message(app) {
                exec(app, snap, commit("Commit", &m));
            }
        }
        Cmd::CommitAll => {
            if let Some(m) = message(app) {
                exec(
                    app,
                    snap,
                    GitOp::new("Commit All", &["add", "-A", "--", "."])
                        .then_args(vec!["commit".into(), "-m".into(), m.clone()])
                        .records(&m),
                );
            }
        }
        Cmd::CommitAmend => {
            let m = app.scm_msg.trim().to_owned();
            let op = if m.is_empty() {
                GitOp::new("Amend", &["commit", "--amend", "--no-edit"])
            } else {
                GitOp::args(
                    "Amend",
                    vec!["commit".into(), "--amend".into(), "-m".into(), m.clone()],
                )
                .records(&m)
            };
            exec(app, snap, op);
        }
        Cmd::CommitPush | Cmd::CommitSync => {
            if !staged {
                app.status("Stage changes before committing.".into());
                return;
            }
            let Some(m) = message(app) else {
                return;
            };
            let mut op = commit("Commit & Push", &m).net();
            if cmd == Cmd::CommitSync {
                op.title = "Commit & Sync".into();
                op = op.then(&["pull"]);
            }
            op = if snap.upstream.is_some() {
                op.then(&["push"])
            } else {
                op.then(&["push", "-u", "origin", "HEAD"])
            };
            exec(app, snap, op);
        }
        Cmd::UndoCommit => {
            if snap.head.is_none() {
                app.status("There is no commit to undo.".into());
            } else {
                exec(app, snap, GitOp::undo_last_commit());
            }
        }
        Cmd::StageAll => exec(
            app,
            snap,
            GitOp::new("Stage All", &["add", "-A", "--", "."]),
        ),
        Cmd::UnstageAll => {
            let op = if snap.head.is_some() {
                GitOp::new("Unstage All", &["reset", "-q", "--", "."])
            } else {
                GitOp::new("Unstage All", &["rm", "-q", "-r", "--cached", "--", "."])
            };
            exec(app, snap, op);
        }
        Cmd::DiscardAll => {
            let tracked = snap
                .entries
                .iter()
                .filter(|e| e.is_unstaged() && !e.is_untracked())
                .count();
            let untracked = snap.entries.iter().filter(|e| e.is_untracked()).count();
            if tracked + untracked == 0 {
                app.status("No changes to discard.".into());
                return;
            }
            let mut op = GitOp::new("Discard All Changes", &[]);
            op.steps.clear();
            if tracked > 0 {
                op = op.then(&["restore", "--worktree", "--", "."]);
            }
            if untracked > 0 {
                op = op.then(&["clean", "-f", "-d", "--", "."]);
            }
            let mut body = format!(
                "Discard unstaged changes in {tracked} tracked file{}",
                plural(tracked)
            );
            if untracked > 0 {
                body.push_str(&format!(
                    " and DELETE {untracked} untracked file{}",
                    plural(untracked)
                ));
            }
            body.push_str("? This cannot be undone. Staged changes are kept.");
            app.git_prompt = Some(Prompt::Confirm {
                title: "Discard All Changes".into(),
                body,
                button: "Discard All",
                op: Box::new(op),
                alt: None,
            });
        }
        Cmd::Checkout => pick(app, snap, Pick::Checkout),
        Cmd::CreateBranch => input(app, snap, Input::Branch(None)),
        Cmd::CreateBranchFrom => pick(app, snap, Pick::BranchFrom),
        Cmd::RenameBranch => input(app, snap, Input::Rename),
        Cmd::DeleteBranch => pick(app, snap, Pick::DeleteBranch),
        Cmd::Merge => pick(app, snap, Pick::Merge),
        Cmd::Rebase => pick(app, snap, Pick::Rebase),
        Cmd::AddRemote => input(app, snap, Input::RemoteName),
        Cmd::RemoveRemote => pick(app, snap, Pick::RemoveRemote),
        Cmd::Stash => exec(app, snap, GitOp::new("Stash", &["stash", "push"])),
        Cmd::StashUntracked => exec(
            app,
            snap,
            GitOp::new("Stash", &["stash", "push", "--include-untracked"]),
        ),
        Cmd::StashStaged => exec(
            app,
            snap,
            GitOp::new("Stash Staged", &["stash", "push", "--staged"]),
        ),
        Cmd::StashMessage => input(app, snap, Input::StashMessage),
        Cmd::ApplyLatest => exec(app, snap, GitOp::new("Apply Stash", &["stash", "apply"])),
        Cmd::ApplyStash => pick(app, snap, Pick::Apply),
        Cmd::PopLatest => exec(app, snap, GitOp::new("Pop Stash", &["stash", "pop"])),
        Cmd::PopStash => pick(app, snap, Pick::Pop),
        Cmd::DropStash => pick(app, snap, Pick::Drop),
        Cmd::DropAll => {
            app.git_prompt = Some(Prompt::Confirm {
                title: "Drop All Stashes".into(),
                body: "Delete every stash in this repository? This cannot be undone.".into(),
                button: "Drop All",
                op: Box::new(GitOp::new("Drop All Stashes", &["stash", "clear"])),
                alt: None,
            });
        }
        Cmd::CreateTag => input(app, snap, Input::Tag(None)),
        Cmd::DeleteTag => pick(app, snap, Pick::DeleteTag),
        Cmd::PushTags => exec(
            app,
            snap,
            GitOp::new("Push Tags", &["push", "--tags"]).net(),
        ),
        Cmd::CreatePr => pick(app, snap, Pick::CreatePr),
        Cmd::ViewPrs => pick(app, snap, Pick::ViewPrs),
        Cmd::OpenOnWeb => pick(app, snap, Pick::OpenOnWeb),
        Cmd::Continue | Cmd::Abort | Cmd::Skip => {
            let Some(sub) = snap.state.command() else {
                app.status("No merge, rebase, cherry-pick or revert in progress.".into());
                return;
            };
            let flag = match cmd {
                Cmd::Continue => "--continue",
                Cmd::Abort => "--abort",
                _ => "--skip",
            };
            let title = format!("{} {}", snap.state.label().unwrap_or("Git"), &flag[2..]);
            exec(app, snap, GitOp::args(title, vec![sub.into(), flag.into()]));
        }
        Cmd::ShowOutput => app.show_panel(crate::app::BottomTab::Output),
    }
}

fn commit(title: &str, message: &str) -> GitOp {
    GitOp::args(title, vec!["commit".into(), "-m".into(), message.into()]).records(message)
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

/// Act on a picked item.
fn picked(app: &mut OxideApp, snap: &GitSnapshot, pick: Pick, item: &Item) {
    let v = item.value.clone();
    let branch = snap.branch.clone();
    let op = match pick {
        Pick::Checkout if item.remote => {
            GitOp::args("Checkout", vec!["switch".into(), "--track".into(), v])
        }
        Pick::Checkout => GitOp::args("Checkout", vec!["switch".into(), v]),
        Pick::Merge => GitOp::args("Merge", vec!["merge".into(), "--no-edit".into(), v]),
        Pick::Rebase => GitOp::args("Rebase", vec!["rebase".into(), v]),
        Pick::DeleteBranch => {
            app.git_prompt = Some(Prompt::Confirm {
                title: "Delete Branch".into(),
                body: format!(
                    "Delete branch '{v}'? Git refuses if it has commits not merged anywhere; \
                     Force Delete removes it anyway."
                ),
                button: "Delete",
                op: Box::new(GitOp::args(
                    "Delete Branch",
                    vec!["branch".into(), "-d".into(), v.clone()],
                )),
                alt: Some(Box::new((
                    "Force Delete",
                    GitOp::args("Delete Branch", vec!["branch".into(), "-D".into(), v]),
                ))),
            });
            return;
        }
        Pick::BranchFrom => {
            app.git_prompt = Some(Prompt::Input {
                input: Input::Branch(Some(v)),
                value: String::new(),
                error: None,
            });
            return;
        }
        Pick::PullFrom => GitOp::args("Pull", vec!["pull".into(), v, branch]).net(),
        Pick::PushTo => GitOp::args("Push", vec!["push".into(), v, "HEAD".into()]).net(),
        Pick::Publish => GitOp::args(
            "Publish Branch",
            vec!["push".into(), "-u".into(), v, "HEAD".into()],
        )
        .net(),
        Pick::Apply => GitOp::args("Apply Stash", vec!["stash".into(), "apply".into(), v]),
        Pick::Pop => GitOp::args("Pop Stash", vec!["stash".into(), "pop".into(), v]),
        Pick::Drop => {
            app.git_prompt = Some(Prompt::Confirm {
                title: "Drop Stash".into(),
                body: format!("Delete {v} ({})? This cannot be undone.", item.detail),
                button: "Drop",
                op: Box::new(GitOp::args(
                    "Drop Stash",
                    vec!["stash".into(), "drop".into(), v],
                )),
                alt: None,
            });
            return;
        }
        Pick::DeleteTag => {
            app.git_prompt = Some(Prompt::Confirm {
                title: "Delete Tag".into(),
                body: format!("Delete the local tag '{v}'?"),
                button: "Delete",
                op: Box::new(GitOp::args(
                    "Delete Tag",
                    vec!["tag".into(), "-d".into(), v],
                )),
                alt: None,
            });
            return;
        }
        Pick::RemoveRemote => {
            app.git_prompt = Some(Prompt::Confirm {
                title: "Remove Remote".into(),
                body: format!(
                    "Remove remote '{v}' ({}) and its remote-tracking branches?",
                    item.detail
                ),
                button: "Remove",
                op: Box::new(GitOp::args(
                    "Remove Remote",
                    vec!["remote".into(), "remove".into(), v],
                )),
                alt: None,
            });
            return;
        }
        Pick::CreatePr | Pick::ViewPrs | Pick::OpenOnWeb => {
            let Some(web) = web_url(&item.detail) else {
                app.status(format!(
                    "'{v}' is not a GitHub, GitLab or Bitbucket style URL."
                ));
                return;
            };
            match pick {
                Pick::ViewPrs => open_url(&pulls_url(&web)),
                Pick::OpenOnWeb => open_url(&web),
                _ => {
                    let url = compare_url(&web, &branch);
                    // A branch the remote has never seen is published first.
                    if snap.upstream.is_none() {
                        let mut op = GitOp::args(
                            "Publish Branch",
                            vec!["push".into(), "-u".into(), v, "HEAD".into()],
                        )
                        .net();
                        op.open_url = Some(url);
                        exec(app, snap, op);
                    } else {
                        open_url(&url);
                    }
                }
            }
            return;
        }
    };
    exec(app, snap, op);
}

fn submit_input(
    app: &mut OxideApp,
    snap: &GitSnapshot,
    input: &Input,
    value: &str,
) -> Result<(), String> {
    let v = value.trim().to_owned();
    let op = match input {
        Input::StashMessage => {
            if v.is_empty() {
                GitOp::new("Stash", &["stash", "push"])
            } else {
                GitOp::args("Stash", vec!["stash".into(), "push".into(), "-m".into(), v])
            }
        }
        Input::RemoteUrl(name) => {
            if v.is_empty() || v.starts_with('-') || v.chars().any(char::is_whitespace) {
                return Err("Enter a URL such as https://github.com/owner/repo.git".into());
            }
            GitOp::args(
                "Add Remote",
                vec!["remote".into(), "add".into(), name.clone(), v],
            )
        }
        _ => {
            valid_ref_name(&v).map_err(str::to_owned)?;
            match input {
                Input::Branch(None) => {
                    GitOp::args("Create Branch", vec!["switch".into(), "-c".into(), v])
                }
                Input::Branch(Some(from)) => GitOp::args(
                    "Create Branch",
                    vec!["switch".into(), "-c".into(), v, from.clone()],
                ),
                Input::Rename => {
                    GitOp::args("Rename Branch", vec!["branch".into(), "-m".into(), v])
                }
                Input::Tag(None) => GitOp::args("Create Tag", vec!["tag".into(), v]),
                Input::Tag(Some(at)) => {
                    GitOp::args("Create Tag", vec!["tag".into(), v, at.clone()])
                }
                Input::RemoteName => {
                    app.git_prompt = Some(Prompt::Input {
                        input: Input::RemoteUrl(v),
                        value: String::new(),
                        error: None,
                    });
                    return Ok(());
                }
                _ => unreachable!(),
            }
        }
    };
    exec(app, snap, op);
    Ok(())
}

// ---------- Web links ----------

/// `https://host/owner/repo` for an https or ssh remote URL. Credentials in
/// the URL are dropped, and anything unusual yields None.
pub fn web_url(remote: &str) -> Option<String> {
    let r = remote.trim().trim_end_matches('/');
    let r = r.strip_suffix(".git").unwrap_or(r);
    let (host, path) = if let Some(rest) = r
        .strip_prefix("https://")
        .or_else(|| r.strip_prefix("http://"))
        .or_else(|| r.strip_prefix("ssh://"))
        .or_else(|| r.strip_prefix("git://"))
    {
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit('@').next()?;
        let host = if r.starts_with("ssh://") || r.starts_with("git://") {
            host.split(':').next()?
        } else {
            host
        };
        (host, path)
    } else {
        // scp-like: git@host:owner/repo
        let (user_host, path) = r.split_once(':')?;
        (user_host.rsplit('@').next()?, path)
    };
    let ok = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-._~/".contains(c))
    };
    let host_ok = ok(host) && !host.contains('/');
    let path = path.trim_matches('/');
    if !host_ok || !ok(path) || path.contains("..") {
        return None;
    }
    Some(format!("https://{host}/{path}"))
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn compare_url(web: &str, branch: &str) -> String {
    let b = encode(branch);
    if web.contains("gitlab") {
        format!("{web}/-/merge_requests/new?merge_request%5Bsource_branch%5D={b}")
    } else if web.contains("bitbucket.org") {
        format!("{web}/pull-requests/new?source={b}")
    } else {
        format!("{web}/compare/{b}?expand=1")
    }
}

pub fn pulls_url(web: &str) -> String {
    if web.contains("gitlab") {
        format!("{web}/-/merge_requests")
    } else if web.contains("bitbucket.org") {
        format!("{web}/pull-requests")
    } else {
        format!("{web}/pulls")
    }
}

pub fn commit_url(web: &str, commit_id: &str) -> String {
    let sha = encode(commit_id);
    if web.contains("gitlab") {
        format!("{web}/-/commit/{sha}")
    } else if web.contains("bitbucket.org") {
        format!("{web}/commits/{sha}")
    } else {
        format!("{web}/commit/{sha}")
    }
}

pub fn pr_url(web: &str, number: u64) -> String {
    if web.contains("gitlab") {
        format!("{web}/-/merge_requests/{number}")
    } else if web.contains("bitbucket.org") {
        format!("{web}/pull-requests/{number}")
    } else {
        format!("{web}/pull/{number}")
    }
}

/// Extract a pull/merge request number from commit subject/body conventions
/// used by GitHub, GitLab, and Bitbucket.
pub fn extract_pr_number(subject: &str, body: &str) -> Option<u64> {
    fn first_digits(s: &str) -> Option<u64> {
        let len = s.bytes().take_while(|b| b.is_ascii_digit()).count();
        if len == 0 {
            return None;
        }
        s[..len].parse().ok().filter(|&n| n > 0)
    }
    fn scan(text: &str) -> Option<u64> {
        let lower = text.to_ascii_lowercase();
        for pat in [
            "merge pull request #",
            "pull request #",
            "merge request !",
            "(pr #",
            "pr #",
            "(#",
        ] {
            if let Some(pos) = lower.find(pat) {
                let rest = &text[pos + pat.len()..];
                if let Some(n) = first_digits(rest) {
                    return Some(n);
                }
            }
        }
        // GitLab: "See merge request group/proj!123"
        if let Some(pos) = lower.find("merge request ") {
            let rest = &text[pos + "merge request ".len()..];
            if let Some(bang) = rest.find('!') {
                if let Some(n) = first_digits(&rest[bang + 1..]) {
                    return Some(n);
                }
            }
        }
        None
    }
    scan(subject).or_else(|| scan(body))
}

/// Resolve the repository web base URL (`https://host/owner/repo`) from the
/// snapshot's primary remote URL, falling back to loaded refs.
pub fn repo_web_url(app: &OxideApp) -> Option<String> {
    if let Some(url) = app
        .git
        .snapshot
        .as_ref()
        .and_then(|s| s.remote_url.as_deref())
    {
        if let Some(w) = web_url(url) {
            return Some(w);
        }
    }
    app.git
        .refs
        .as_ref()
        .and_then(|r| r.remotes.first())
        .and_then(|(_, u)| web_url(u))
}

/// Open an https page in the system browser.
pub fn open_url(url: &str) {
    if url.starts_with("https://") && !url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        let _ = crate::preview::open_external(std::path::Path::new(url));
    }
}

// ---------- Menus ----------

fn cmd_icon(cmd: Cmd) -> Option<char> {
    Some(match cmd {
        Cmd::Fetch | Cmd::FetchPrune | Cmd::FetchAll => GIT_FETCH,
        Cmd::Pull | Cmd::PullRebase | Cmd::PullFrom => REPO_PULL,
        Cmd::Push | Cmd::PushTo | Cmd::ForcePush | Cmd::PushTags => REPO_PUSH,
        Cmd::Sync | Cmd::CommitSync => ci::SYNC,
        Cmd::Publish => CLOUD_UPLOAD,
        Cmd::CommitStaged | Cmd::CommitAll | Cmd::CommitAmend | Cmd::CommitPush => ci::GIT_COMMIT,
        Cmd::UndoCommit => ci::DISCARD,
        Cmd::StageAll => ci::ADD,
        Cmd::UnstageAll => ci::REMOVE,
        Cmd::DiscardAll
        | Cmd::DeleteBranch
        | Cmd::DropStash
        | Cmd::DropAll
        | Cmd::DeleteTag
        | Cmd::RemoveRemote => ci::TRASH,
        Cmd::Checkout | Cmd::CreateBranch | Cmd::CreateBranchFrom | Cmd::Merge | Cmd::Rebase => {
            ci::GIT_BRANCH
        }
        Cmd::RenameBranch => ci::EDIT,
        Cmd::AddRemote => ci::ADD,
        Cmd::Stash
        | Cmd::StashUntracked
        | Cmd::StashStaged
        | Cmd::StashMessage
        | Cmd::ApplyLatest
        | Cmd::ApplyStash
        | Cmd::PopLatest
        | Cmd::PopStash => STASH_GLYPH,
        Cmd::CreateTag => TAG_GLYPH,
        Cmd::CreatePr | Cmd::ViewPrs | Cmd::OpenOnWeb => ci::SOURCE_CONTROL,
        Cmd::Continue => ci::CHECK,
        Cmd::Abort => ci::CLOSE,
        Cmd::Skip => ci::ARROW_RIGHT,
        Cmd::ShowOutput => ci::TERMINAL,
    })
}

fn entry(ui: &mut Ui, app: &mut OxideApp, theme: &Theme, cmd: Cmd, enabled: bool) {
    let icon = cmd_icon(cmd);
    let danger = matches!(
        cmd,
        Cmd::DiscardAll
            | Cmd::ForcePush
            | Cmd::DeleteBranch
            | Cmd::RemoveRemote
            | Cmd::DropStash
            | Cmd::DropAll
            | Cmd::DeleteTag
    );
    let resp = if danger {
        ui_menu::danger_item(ui, theme, icon.unwrap_or(ci::TRASH), cmd.title(), enabled)
    } else {
        ui_menu::item(ui, theme, icon, cmd.title(), "", enabled)
    };
    if resp.clicked() {
        ui.close();
        run(app, cmd);
    }
}

/// The full Source Control "…" menu.
pub fn more_menu(app: &mut OxideApp, ui: &mut Ui, snap: &GitSnapshot, theme: &Theme) {
    ui_menu::apply_style(ui, theme);
    ui.set_min_width(214.0);
    let idle = !app.git.action_pending();
    let remote = snap.has_remote;
    if snap.state != RepoState::Clean {
        entry(ui, app, theme, Cmd::Continue, idle);
        entry(ui, app, theme, Cmd::Abort, idle);
        if snap.state == RepoState::Rebasing {
            entry(ui, app, theme, Cmd::Skip, idle);
        }
        ui_menu::separator(ui, theme);
    }
    entry(ui, app, theme, Cmd::Pull, idle && remote);
    entry(ui, app, theme, Cmd::Push, idle && remote);
    entry(ui, app, theme, Cmd::Fetch, idle && remote);
    entry(ui, app, theme, Cmd::Checkout, idle);
    ui_menu::separator(ui, theme);
    ui_menu::submenu(ui, theme, Some(ci::GIT_COMMIT), "Commit", |ui| {
        ui.set_min_width(206.0);
        commit_entries(app, ui, snap, theme);
    });
    ui_menu::submenu(ui, theme, Some(ci::DIFF), "Changes", |ui| {
        ui.set_min_width(206.0);
        let any = !snap.entries.is_empty();
        entry(ui, app, theme, Cmd::StageAll, idle && any);
        entry(
            ui,
            app,
            theme,
            Cmd::UnstageAll,
            idle && snap.staged().next().is_some(),
        );
        ui_menu::separator(ui, theme);
        entry(
            ui,
            app,
            theme,
            Cmd::DiscardAll,
            idle && snap.changed().next().is_some(),
        );
    });
    ui_menu::submenu(ui, theme, Some(ci::SYNC), "Pull, Push", |ui| {
        ui.set_min_width(236.0);
        for c in [Cmd::Sync, Cmd::Pull, Cmd::PullRebase, Cmd::PullFrom] {
            entry(ui, app, theme, c, idle && remote);
        }
        ui_menu::separator(ui, theme);
        for c in [Cmd::Push, Cmd::PushTo, Cmd::ForcePush] {
            entry(ui, app, theme, c, idle && remote);
        }
        ui_menu::separator(ui, theme);
        for c in [Cmd::Fetch, Cmd::FetchPrune, Cmd::FetchAll] {
            entry(ui, app, theme, c, idle && remote);
        }
    });
    ui_menu::submenu(ui, theme, Some(ci::GIT_BRANCH), "Branch", |ui| {
        ui.set_min_width(214.0);
        entry(ui, app, theme, Cmd::Merge, idle);
        entry(ui, app, theme, Cmd::Rebase, idle);
        ui_menu::separator(ui, theme);
        entry(ui, app, theme, Cmd::CreateBranch, idle);
        entry(ui, app, theme, Cmd::CreateBranchFrom, idle);
        entry(
            ui,
            app,
            theme,
            Cmd::RenameBranch,
            idle && snap.head.is_some(),
        );
        entry(ui, app, theme, Cmd::DeleteBranch, idle);
        ui_menu::separator(ui, theme);
        entry(
            ui,
            app,
            theme,
            Cmd::Publish,
            idle && remote && snap.upstream.is_none(),
        );
    });
    ui_menu::submenu(ui, theme, Some(CLOUD_UPLOAD), "Remote", |ui| {
        ui.set_min_width(196.0);
        entry(ui, app, theme, Cmd::AddRemote, idle);
        entry(ui, app, theme, Cmd::RemoveRemote, idle && remote);
    });
    ui_menu::submenu(ui, theme, Some(STASH_GLYPH), "Stash", |ui| {
        ui.set_min_width(236.0);
        let dirty = !snap.entries.is_empty();
        entry(ui, app, theme, Cmd::Stash, idle && dirty);
        entry(ui, app, theme, Cmd::StashUntracked, idle && dirty);
        entry(
            ui,
            app,
            theme,
            Cmd::StashStaged,
            idle && snap.staged().next().is_some(),
        );
        entry(ui, app, theme, Cmd::StashMessage, idle && dirty);
        ui_menu::separator(ui, theme);
        for c in [
            Cmd::ApplyLatest,
            Cmd::ApplyStash,
            Cmd::PopLatest,
            Cmd::PopStash,
        ] {
            entry(ui, app, theme, c, idle);
        }
        ui_menu::separator(ui, theme);
        entry(ui, app, theme, Cmd::DropStash, idle);
        entry(ui, app, theme, Cmd::DropAll, idle);
    });
    ui_menu::submenu(ui, theme, Some(TAG_GLYPH), "Tags", |ui| {
        ui.set_min_width(188.0);
        entry(ui, app, theme, Cmd::CreateTag, idle && snap.head.is_some());
        entry(ui, app, theme, Cmd::DeleteTag, idle);
        entry(ui, app, theme, Cmd::PushTags, idle && remote);
    });
    ui_menu::submenu(ui, theme, Some(ci::SOURCE_CONTROL), "Pull Request", |ui| {
        ui.set_min_width(228.0);
        entry(
            ui,
            app,
            theme,
            Cmd::CreatePr,
            idle && remote && snap.head.is_some(),
        );
        entry(ui, app, theme, Cmd::ViewPrs, remote);
        entry(ui, app, theme, Cmd::OpenOnWeb, remote);
    });
    ui_menu::separator(ui, theme);
    entry(ui, app, theme, Cmd::ShowOutput, true);
}

/// Options under the Commit button's arrow (and the Commit submenu).
pub fn commit_entries(app: &mut OxideApp, ui: &mut Ui, snap: &GitSnapshot, theme: &Theme) {
    let idle = !app.git.action_pending();
    let staged = snap.staged().next().is_some();
    let any = !snap.entries.is_empty();
    entry(ui, app, theme, Cmd::CommitStaged, idle && staged);
    entry(ui, app, theme, Cmd::CommitAll, idle && any);
    entry(
        ui,
        app,
        theme,
        Cmd::CommitAmend,
        idle && snap.head.is_some(),
    );
    ui_menu::separator(ui, theme);
    entry(
        ui,
        app,
        theme,
        Cmd::CommitPush,
        idle && staged && snap.has_remote,
    );
    entry(
        ui,
        app,
        theme,
        Cmd::CommitSync,
        idle && staged && snap.upstream.is_some(),
    );
    ui_menu::separator(ui, theme);
    entry(ui, app, theme, Cmd::UndoCommit, idle && snap.head.is_some());
}

/// What the graph's commit menu asked for; applied once drawing is done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommitAct {
    Detach(String),
    Branch(String),
    Tag(String),
    CherryPick(String),
    Revert(String),
    /// `--soft`, `--mixed` or `--hard`.
    Reset(String, &'static str),
}

/// Open a read-only diff for a file changed in `commit` (`to_head = false`
/// compares against the commit's first parent; `true` compares `commit` to `HEAD`).
pub fn open_commit_file_diff(
    app: &mut OxideApp,
    snap: &GitSnapshot,
    commit: &crate::git::Commit,
    file: &crate::git::CommitFile,
    to_head: bool,
) {
    let short_id = short(&commit.id).to_owned();
    let (old_rev, new_rev, labels) = if to_head {
        (
            Some(commit.id.clone()),
            Some("HEAD".to_owned()),
            (short_id, "HEAD".to_owned()),
        )
    } else {
        let parent = commit.parents.first().cloned();
        let left = match &parent {
            Some(p) => short(p).to_owned(),
            None => "(empty)".to_owned(),
        };
        (parent, Some(commit.id.clone()), (left, short_id))
    };
    app.commit_diff_meta = Some(crate::app::CommitDiffMeta {
        commit: commit.clone(),
    });
    app.git
        .request_commit_diff(&snap.root, file, old_rev, new_rev, labels);
}

/// Commit actions for one commit in the graph.
pub fn commit_menu(ui: &mut Ui, theme: &Theme, id: &str, idle: bool) -> Option<CommitAct> {
    let id = id.to_owned();
    let mut out = None;
    let mut button = |ui: &mut Ui, icon: char, label: &str, danger: bool, act: CommitAct| {
        let resp = if danger {
            ui_menu::danger_item(ui, theme, icon, label, idle)
        } else {
            ui_menu::item(ui, theme, Some(icon), label, "", idle)
        };
        if resp.clicked() {
            ui.close();
            out = Some(act);
        }
    };
    button(
        ui,
        ci::TARGET,
        "Checkout (Detached)",
        false,
        CommitAct::Detach(id.clone()),
    );
    button(
        ui,
        ci::GIT_BRANCH,
        "Create Branch Here…",
        false,
        CommitAct::Branch(id.clone()),
    );
    button(
        ui,
        TAG_GLYPH,
        "Create Tag Here…",
        false,
        CommitAct::Tag(id.clone()),
    );
    ui_menu::separator(ui, theme);
    button(
        ui,
        ci::GIT_COMMIT,
        "Cherry-Pick Commit",
        false,
        CommitAct::CherryPick(id.clone()),
    );
    button(
        ui,
        ci::DISCARD,
        "Revert Commit",
        false,
        CommitAct::Revert(id.clone()),
    );
    ui_menu::submenu(ui, theme, Some(ci::REFRESH), "Reset Branch to Here", |ui| {
        ui.set_min_width(236.0);
        button(
            ui,
            ci::CHECK,
            "Soft (keep changes staged)",
            false,
            CommitAct::Reset(id.clone(), "--soft"),
        );
        button(
            ui,
            ci::DIFF,
            "Mixed (keep changes unstaged)",
            false,
            CommitAct::Reset(id.clone(), "--mixed"),
        );
        button(
            ui,
            ci::TRASH,
            "Hard (discard changes)…",
            true,
            CommitAct::Reset(id.clone(), "--hard"),
        );
    });
    out
}

pub fn apply_commit_act(app: &mut OxideApp, act: CommitAct) {
    let Some(snap) = snapshot(app) else {
        return;
    };
    let snap = &*snap;
    let op = match act {
        CommitAct::Detach(id) => {
            GitOp::args("Checkout", vec!["switch".into(), "--detach".into(), id])
        }
        CommitAct::Branch(id) => {
            app.git_prompt = Some(Prompt::Input {
                input: Input::Branch(Some(id)),
                value: String::new(),
                error: None,
            });
            return;
        }
        CommitAct::Tag(id) => {
            app.git_prompt = Some(Prompt::Input {
                input: Input::Tag(Some(id)),
                value: String::new(),
                error: None,
            });
            return;
        }
        CommitAct::CherryPick(id) => GitOp::args("Cherry-Pick", vec!["cherry-pick".into(), id]),
        CommitAct::Revert(id) => {
            GitOp::args("Revert", vec!["revert".into(), "--no-edit".into(), id])
        }
        CommitAct::Reset(id, "--hard") => {
            app.git_prompt = Some(Prompt::Confirm {
                title: "Hard Reset".into(),
                body: format!(
                    "Reset '{}' to {} and DISCARD every uncommitted change? This cannot be \
                     undone.",
                    snap.branch,
                    short(&id)
                ),
                button: "Reset Hard",
                op: Box::new(GitOp::args(
                    "Reset",
                    vec!["reset".into(), "--hard".into(), id],
                )),
                alt: None,
            });
            return;
        }
        CommitAct::Reset(id, mode) => GitOp::args("Reset", vec!["reset".into(), mode.into(), id]),
    };
    exec(app, snap, op);
}

/// "Sync Changes" / "Publish Branch" / progress row under the commit button,
/// and the banner for a paused merge or rebase. Returns the height used.
pub fn sync_bar(app: &mut OxideApp, ui: &mut Ui, snap: &GitSnapshot, theme: &Theme) {
    if let Some(label) = snap.state.label() {
        banner(app, ui, snap, theme, label);
    }
    let running = app.git.running.first().cloned();
    let (glyph, text, cmd) = if let Some(t) = &running {
        (ci::SYNC, format!("{t}…"), None)
    } else if snap.upstream.is_some() && (snap.ahead > 0 || snap.behind > 0) {
        (
            ci::SYNC,
            {
                let mut t = "Sync Changes ".to_owned();
                if snap.behind > 0 {
                    t.push_str(&format!(" {}↓", snap.behind));
                }
                if snap.ahead > 0 {
                    t.push_str(&format!(" {}↑", snap.ahead));
                }
                t
            },
            Some(Cmd::Sync),
        )
    } else if snap.upstream.is_none() && snap.has_remote && snap.head.is_some() {
        (
            CLOUD_UPLOAD,
            "Publish Branch".to_owned(),
            Some(Cmd::Publish),
        )
    } else {
        return;
    };
    ui.add_space(6.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    let resp = resp.on_hover_cursor(if cmd.is_some() {
        egui::CursorIcon::PointingHand
    } else {
        egui::CursorIcon::Progress
    });
    let p = ui.painter();
    let fill = if resp.hovered() && cmd.is_some() {
        mix(theme.input_bg, theme.text, 0.08)
    } else {
        theme.input_bg
    };
    p.rect_filled(rect, 4.0, fill);
    p.rect_stroke(
        rect,
        4.0,
        egui::Stroke::new(1.0_f32, theme.border),
        egui::StrokeKind::Inside,
    );
    let g = p.layout_no_wrap(text, FontId::proportional(12.5), theme.text);
    let total = g.size().x + 22.0;
    let x = rect.center().x - total / 2.0;
    if running.is_some() {
        let t = ui.input(|i| i.time) as f32;
        let c = egui::pos2(x + 7.0, rect.center().y);
        p.circle_stroke(
            c,
            5.5,
            egui::Stroke::new(1.5_f32, mix(theme.input_bg, theme.text, 0.2)),
        );
        let a0 = t * 5.0;
        let pts: Vec<_> = (0..12)
            .map(|k| {
                let a = a0 + k as f32 * 0.13;
                c + vec2(a.cos(), a.sin()) * 5.5
            })
            .collect();
        p.add(egui::Shape::line(
            pts,
            egui::Stroke::new(1.5_f32, theme.accent),
        ));
        ui.ctx().request_repaint();
    } else {
        icons::codicon(
            p,
            egui::pos2(x + 7.0, rect.center().y),
            glyph,
            15.0,
            theme.text,
        );
    }
    p.galley(
        egui::pos2(x + 22.0, rect.center().y - g.size().y / 2.0),
        g,
        theme.text,
    );
    if let (true, Some(cmd)) = (resp.clicked(), cmd) {
        run(app, cmd);
    }
}

fn banner(app: &mut OxideApp, ui: &mut Ui, snap: &GitSnapshot, theme: &Theme, label: &str) {
    ui.add_space(6.0);
    let conflicts = snap.entries.iter().filter(|e| e.is_conflicted()).count();
    egui::Frame::NONE
        .fill(mix(theme.input_bg, theme.git_modified, 0.14))
        .stroke(egui::Stroke::new(
            1.0_f32,
            mix(theme.border, theme.git_modified, 0.5),
        ))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new(format!("{label} in progress"))
                    .color(theme.text)
                    .size(12.5)
                    .strong(),
            );
            let hint = if conflicts > 0 {
                format!(
                    "{conflicts} conflicted file{} — resolve, stage, then Continue.",
                    plural(conflicts)
                )
            } else {
                "No conflicts left — Continue to finish.".into()
            };
            ui.label(egui::RichText::new(hint).color(theme.dim).size(11.5));
            ui.horizontal(|ui| {
                let idle = !app.git.action_pending();
                if ui
                    .add_enabled(idle && conflicts == 0, egui::Button::new("Continue"))
                    .clicked()
                {
                    run(app, Cmd::Continue);
                }
                if ui.add_enabled(idle, egui::Button::new("Abort")).clicked() {
                    run(app, Cmd::Abort);
                }
                if snap.state == RepoState::Rebasing
                    && ui.add_enabled(idle, egui::Button::new("Skip")).clicked()
                {
                    run(app, Cmd::Skip);
                }
            });
        });
}

/// Compact toolbar glyphs for headers: fetch, pull, push.
pub fn header_glyphs() -> [(char, &'static str, Cmd); 3] {
    [
        (GIT_FETCH, "Fetch", Cmd::Fetch),
        (REPO_PULL, "Pull", Cmd::Pull),
        (REPO_PUSH, "Push", Cmd::Push),
    ]
}

// ---------- Dialog window ----------

pub fn show_prompt(app: &mut OxideApp, ctx: &egui::Context) {
    let Some(prompt) = app.git_prompt.take() else {
        return;
    };
    let Some(snap) = app.git.snapshot.clone() else {
        return;
    };
    let theme = app.theme.clone();
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        return;
    }
    let backdrop_clicked = ui_menu::dialog_backdrop(ctx, "git-prompt-backdrop", &theme);
    let mut keep = !backdrop_clicked;
    let mut next: Option<Prompt> = None;
    let (title, icon, danger) = match &prompt {
        Prompt::Input { input, .. } => {
            let icon = match input {
                Input::Branch(_) | Input::Rename => ci::GIT_BRANCH,
                Input::Tag(_) => TAG_GLYPH,
                Input::RemoteName | Input::RemoteUrl(_) => CLOUD_UPLOAD,
                Input::StashMessage => STASH_GLYPH,
            };
            (input.title().to_owned(), icon, false)
        }
        Prompt::Pick { pick, .. } => {
            let (icon, danger) = match pick {
                Pick::DeleteBranch | Pick::DeleteTag | Pick::RemoveRemote | Pick::Drop => {
                    (ci::TRASH, true)
                }
                Pick::Apply | Pick::Pop => (STASH_GLYPH, false),
                Pick::PullFrom => (REPO_PULL, false),
                Pick::PushTo | Pick::Publish => (REPO_PUSH, false),
                _ => (ci::GIT_BRANCH, false),
            };
            (pick.title().to_owned(), icon, danger)
        }
        Prompt::Confirm { title, .. } => (title.clone(), ci::WARNING, true),
    };
    let mut prompt = prompt;
    ui_menu::dialog_window("git-prompt", &theme, ctx)
        .anchor(egui::Align2::CENTER_TOP, vec2(0.0, 88.0))
        .fixed_size(vec2(452.0, 0.0))
        .show(ctx, |ui| {
            ui_menu::dialog_input_style(ui, &theme);
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            if ui_menu::dialog_header(ui, &theme, Some(icon), &title, danger) {
                keep = false;
                return;
            }
            match &mut prompt {
                Prompt::Input {
                    input,
                    value,
                    error,
                } => {
                    let edit = ui.add(
                        egui::TextEdit::singleline(value)
                            .hint_text(input.hint())
                            .font(FontId::proportional(13.0))
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(10, 8)),
                    );
                    edit.request_focus();
                    if let Some(e) = error {
                        ui.label(
                            egui::RichText::new(e.as_str())
                                .color(theme.error)
                                .size(11.5),
                        );
                    }
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let (ok, cancel) = buttons(ui, &theme, "OK", None, false);
                    if ok.0 || enter {
                        let input = input.clone();
                        let v = value.clone();
                        match submit_input(app, &snap, &input, &v) {
                            Ok(()) => {
                                keep = false;
                                next = app.git_prompt.take();
                            }
                            Err(e) => *error = Some(e),
                        }
                    }
                    if cancel {
                        keep = false;
                    }
                }
                Prompt::Pick { pick, filter } => {
                    let pick = *pick;
                    let edit = ui.add(
                        egui::TextEdit::singleline(filter)
                            .hint_text("Type to filter…")
                            .font(FontId::proportional(13.0))
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(10, 8)),
                    );
                    edit.request_focus();
                    match items(app, &snap, pick) {
                        None => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(egui::RichText::new("Loading…").color(theme.dim));
                            });
                        }
                        Some(list) => {
                            let f = filter.to_lowercase();
                            let shown: Vec<&Item> = list
                                .iter()
                                .filter(|i| {
                                    f.is_empty()
                                        || i.label.to_lowercase().contains(&f)
                                        || i.detail.to_lowercase().contains(&f)
                                })
                                .collect();
                            if pick.auto() && list.len() == 1 {
                                picked(app, &snap, pick, &list[0]);
                                keep = false;
                                next = app.git_prompt.take();
                                return;
                            }
                            let mut chosen: Option<&Item> = None;
                            if pick == Pick::Checkout
                                && ui_menu::item(
                                    ui,
                                    &theme,
                                    Some(ci::ADD),
                                    "Create new branch…",
                                    "",
                                    true,
                                )
                                .clicked()
                            {
                                next = Some(Prompt::Input {
                                    input: Input::Branch(None),
                                    value: filter.clone(),
                                    error: None,
                                });
                                keep = false;
                            }
                            if shown.is_empty() {
                                ui.label(
                                    egui::RichText::new("Nothing to pick.")
                                        .color(theme.dim)
                                        .size(12.5),
                                );
                            }
                            egui::ScrollArea::vertical()
                                .max_height(300.0)
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    for item in &shown {
                                        if pick_row(ui, &theme, item).clicked() {
                                            chosen = Some(item);
                                        }
                                    }
                                });
                            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                chosen = chosen.or(shown.first().copied());
                            }
                            if let Some(item) = chosen {
                                picked(app, &snap, pick, item);
                                keep = false;
                                next = next.take().or_else(|| app.git_prompt.take());
                            }
                        }
                    }
                    if !keep {
                        return;
                    }
                    let (_, cancel) = buttons(ui, &theme, "", None, false);
                    if cancel {
                        keep = false;
                    }
                }
                Prompt::Confirm {
                    body,
                    button,
                    op,
                    alt,
                    ..
                } => {
                    ui.label(
                        egui::RichText::new(body.as_str())
                            .color(theme.text)
                            .size(12.5),
                    );
                    let (ok, cancel) = buttons(ui, &theme, button, alt.as_ref().map(|a| a.0), true);
                    if ok.0 {
                        exec(app, &snap, (**op).clone());
                        keep = false;
                    } else if ok.1 {
                        if let Some(a) = alt {
                            exec(app, &snap, a.1.clone());
                        }
                        keep = false;
                    }
                    if cancel {
                        keep = false;
                    }
                }
            }
        });
    if keep {
        app.git_prompt = Some(prompt);
    } else if let Some(n) = next {
        app.git_prompt = Some(n);
    }
}

fn pick_row(ui: &mut Ui, theme: &Theme, item: &Item) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 7.0, ui_menu::hover_fill(theme));
        p.rect_filled(
            egui::Rect::from_min_size(
                egui::pos2(rect.left() + 2.0, rect.top() + 7.0),
                vec2(2.5, rect.height() - 14.0),
            ),
            1.5,
            theme.accent,
        );
    }
    let glyph = if item.label.starts_with("stash@") {
        STASH_GLYPH
    } else if item.detail == "tag" {
        TAG_GLYPH
    } else if item.remote && item.detail != "remote branch" {
        ci::FOLDER
    } else {
        ci::GIT_BRANCH
    };
    icons::codicon(
        p,
        egui::pos2(rect.left() + 16.0, rect.center().y),
        glyph,
        14.0,
        if resp.hovered() {
            theme.accent
        } else {
            theme.dim
        },
    );
    let g = p.layout_no_wrap(item.label.clone(), FontId::proportional(12.5), theme.text);
    let w = g.size().x;
    p.galley(
        egui::pos2(rect.left() + 32.0, rect.center().y - g.size().y / 2.0),
        g,
        theme.text,
    );
    if !item.detail.is_empty() {
        let mut job = egui::text::LayoutJob::simple_singleline(
            item.detail.clone(),
            FontId::proportional(11.5),
            theme.dim,
        );
        let x = rect.left() + 32.0 + w + 10.0;
        job.wrap = egui::text::TextWrapping::truncate_at_width((rect.right() - x - 10.0).max(10.0));
        let g = p.layout_job(job);
        p.galley(
            egui::pos2(x, rect.center().y - g.size().y / 2.0),
            g,
            theme.dim,
        );
    }
    resp
}

/// OK (and an optional second choice) plus Cancel, right-aligned.
fn buttons(
    ui: &mut Ui,
    theme: &Theme,
    ok: &str,
    alt: Option<&str>,
    danger: bool,
) -> ((bool, bool), bool) {
    let mut out = ((false, false), false);
    ui_menu::dialog_footer_space(ui, theme);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if !ok.is_empty() {
            let kind = if danger && alt.is_none() {
                ui_menu::BtnKind::Danger
            } else {
                ui_menu::BtnKind::Primary
            };
            out.0 .0 = ui_menu::dialog_button(ui, theme, ok, kind).clicked();
        }
        if let Some(alt) = alt {
            out.0 .1 =
                ui_menu::dialog_button(ui, theme, alt, ui_menu::BtnKind::DangerOutline).clicked();
        }
        out.1 = ui_menu::dialog_button(ui, theme, "Cancel", ui_menu::BtnKind::Secondary).clicked();
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ref_names_follow_git_rules() {
        assert!(valid_ref_name("feature/login").is_ok());
        assert!(valid_ref_name("fix-1.2").is_ok());
        for bad in [
            "", "-D", "--force", "a..b", "a b", "a~1", "x.lock", ".hidden", "a/.b", "end/", "@",
            "a@{1}", "a:b", "a\\b", "a//b",
        ] {
            assert!(valid_ref_name(bad).is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn web_urls_from_remotes_drop_credentials() {
        assert_eq!(
            web_url("git@github.com:zaki-vemp/oxicode.git").as_deref(),
            Some("https://github.com/zaki-vemp/oxicode")
        );
        assert_eq!(
            web_url("https://user:secret@github.com/a/b.git").as_deref(),
            Some("https://github.com/a/b")
        );
        assert_eq!(
            web_url("ssh://git@gitlab.com:22/group/sub/proj.git").as_deref(),
            Some("https://gitlab.com/group/sub/proj")
        );
        assert_eq!(web_url("/local/path/repo"), None);
        assert_eq!(web_url("https://evil.com/a b"), None);
    }

    #[test]
    fn pull_request_links_per_host() {
        assert_eq!(
            compare_url("https://github.com/a/b", "feat/x y"),
            "https://github.com/a/b/compare/feat/x%20y?expand=1"
        );
        assert!(compare_url("https://gitlab.com/a/b", "f").contains("merge_requests/new"));
        assert_eq!(
            pulls_url("https://bitbucket.org/a/b"),
            "https://bitbucket.org/a/b/pull-requests"
        );
        assert_eq!(
            commit_url("https://github.com/a/b", "deadbeef"),
            "https://github.com/a/b/commit/deadbeef"
        );
        assert_eq!(
            commit_url("https://gitlab.com/a/b", "deadbeef"),
            "https://gitlab.com/a/b/-/commit/deadbeef"
        );
        assert_eq!(
            commit_url("https://bitbucket.org/a/b", "deadbeef"),
            "https://bitbucket.org/a/b/commits/deadbeef"
        );
        assert_eq!(
            pr_url("https://github.com/a/b", 72),
            "https://github.com/a/b/pull/72"
        );
        assert_eq!(
            pr_url("https://gitlab.com/a/b", 19),
            "https://gitlab.com/a/b/-/merge_requests/19"
        );
        assert_eq!(
            pr_url("https://bitbucket.org/a/b", 8),
            "https://bitbucket.org/a/b/pull-requests/8"
        );
    }

    #[test]
    fn extracts_pr_numbers_from_common_merge_formats() {
        assert_eq!(
            extract_pr_number("Merge pull request #72 from org/feat", ""),
            Some(72)
        );
        assert_eq!(
            extract_pr_number("feat: add blame card (#104)", ""),
            Some(104)
        );
        assert_eq!(
            extract_pr_number("Merge branch 'x'", "See merge request team/app!55"),
            Some(55)
        );
        assert_eq!(
            extract_pr_number("Merged in feat (pull request #12)", ""),
            Some(12)
        );
        assert_eq!(extract_pr_number("chore: bump deps", "no pr here"), None);
    }

    #[test]
    fn palette_titles_round_trip() {
        for c in PALETTE {
            assert_eq!(palette_cmd(c.title()), Some(*c));
        }
    }
}
