//! Git commands beyond stage and commit: the Source Control "…" menu, the
//! commit button's options, the sync bar, the graph's commit menu, the
//! dialogs they need and the matching command-palette entries.
//!
//! Every command becomes a [`GitOp`] of plain arguments. Names typed by the
//! user are checked with git's own ref-name rules first, so a value can
//! never turn into an option.

use crate::app::{menu_style_accent, OxideApp};
use crate::git::{GitOp, GitSnapshot, RepoState};
use crate::icons::{self, ci};
use crate::theme::{mix, Theme};
use eframe::egui::{self, vec2, Color32, FontId, Sense, Ui};

const GIT_FETCH: char = '\u{f101}';
const REPO_PULL: char = '\u{eb40}';
const REPO_PUSH: char = '\u{eb41}';
const CLOUD_UPLOAD: char = '\u{eac3}';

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

/// Open an https page in the system browser.
pub fn open_url(url: &str) {
    if url.starts_with("https://") && !url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        let _ = crate::preview::open_external(std::path::Path::new(url));
    }
}

// ---------- Menus ----------

fn entry(ui: &mut Ui, app: &mut OxideApp, cmd: Cmd, enabled: bool) {
    if ui
        .add_enabled(enabled, egui::Button::new(cmd.title()))
        .clicked()
    {
        run(app, cmd);
    }
}

/// The full Source Control "…" menu.
pub fn more_menu(app: &mut OxideApp, ui: &mut Ui, snap: &GitSnapshot, theme: &Theme) {
    menu_style_accent(ui, theme);
    ui.set_min_width(190.0);
    let idle = !app.git.action_pending();
    let remote = snap.has_remote;
    if snap.state != RepoState::Clean {
        entry(ui, app, Cmd::Continue, idle);
        entry(ui, app, Cmd::Abort, idle);
        if snap.state == RepoState::Rebasing {
            entry(ui, app, Cmd::Skip, idle);
        }
        ui.separator();
    }
    entry(ui, app, Cmd::Pull, idle && remote);
    entry(ui, app, Cmd::Push, idle && remote);
    entry(ui, app, Cmd::Fetch, idle && remote);
    entry(ui, app, Cmd::Checkout, idle);
    ui.separator();
    ui.menu_button("Commit", |ui| {
        menu_style_accent(ui, theme);
        commit_entries(app, ui, snap);
    });
    ui.menu_button("Changes", |ui| {
        menu_style_accent(ui, theme);
        let any = !snap.entries.is_empty();
        entry(ui, app, Cmd::StageAll, idle && any);
        entry(
            ui,
            app,
            Cmd::UnstageAll,
            idle && snap.staged().next().is_some(),
        );
        entry(
            ui,
            app,
            Cmd::DiscardAll,
            idle && snap.changed().next().is_some(),
        );
    });
    ui.menu_button("Pull, Push", |ui| {
        menu_style_accent(ui, theme);
        for c in [Cmd::Sync, Cmd::Pull, Cmd::PullRebase, Cmd::PullFrom] {
            entry(ui, app, c, idle && remote);
        }
        ui.separator();
        for c in [Cmd::Push, Cmd::PushTo, Cmd::ForcePush] {
            entry(ui, app, c, idle && remote);
        }
        ui.separator();
        for c in [Cmd::Fetch, Cmd::FetchPrune, Cmd::FetchAll] {
            entry(ui, app, c, idle && remote);
        }
    });
    ui.menu_button("Branch", |ui| {
        menu_style_accent(ui, theme);
        entry(ui, app, Cmd::Merge, idle);
        entry(ui, app, Cmd::Rebase, idle);
        ui.separator();
        entry(ui, app, Cmd::CreateBranch, idle);
        entry(ui, app, Cmd::CreateBranchFrom, idle);
        entry(ui, app, Cmd::RenameBranch, idle && snap.head.is_some());
        entry(ui, app, Cmd::DeleteBranch, idle);
        ui.separator();
        entry(
            ui,
            app,
            Cmd::Publish,
            idle && remote && snap.upstream.is_none(),
        );
    });
    ui.menu_button("Remote", |ui| {
        menu_style_accent(ui, theme);
        entry(ui, app, Cmd::AddRemote, idle);
        entry(ui, app, Cmd::RemoveRemote, idle && remote);
    });
    ui.menu_button("Stash", |ui| {
        menu_style_accent(ui, theme);
        let dirty = !snap.entries.is_empty();
        entry(ui, app, Cmd::Stash, idle && dirty);
        entry(ui, app, Cmd::StashUntracked, idle && dirty);
        entry(
            ui,
            app,
            Cmd::StashStaged,
            idle && snap.staged().next().is_some(),
        );
        entry(ui, app, Cmd::StashMessage, idle && dirty);
        ui.separator();
        for c in [
            Cmd::ApplyLatest,
            Cmd::ApplyStash,
            Cmd::PopLatest,
            Cmd::PopStash,
        ] {
            entry(ui, app, c, idle);
        }
        ui.separator();
        entry(ui, app, Cmd::DropStash, idle);
        entry(ui, app, Cmd::DropAll, idle);
    });
    ui.menu_button("Tags", |ui| {
        menu_style_accent(ui, theme);
        entry(ui, app, Cmd::CreateTag, idle && snap.head.is_some());
        entry(ui, app, Cmd::DeleteTag, idle);
        entry(ui, app, Cmd::PushTags, idle && remote);
    });
    ui.menu_button("Pull Request", |ui| {
        menu_style_accent(ui, theme);
        entry(
            ui,
            app,
            Cmd::CreatePr,
            idle && remote && snap.head.is_some(),
        );
        entry(ui, app, Cmd::ViewPrs, remote);
        entry(ui, app, Cmd::OpenOnWeb, remote);
    });
    ui.separator();
    entry(ui, app, Cmd::ShowOutput, true);
}

/// Options under the Commit button's arrow (and the Commit submenu).
pub fn commit_entries(app: &mut OxideApp, ui: &mut Ui, snap: &GitSnapshot) {
    let idle = !app.git.action_pending();
    let staged = snap.staged().next().is_some();
    let any = !snap.entries.is_empty();
    entry(ui, app, Cmd::CommitStaged, idle && staged);
    entry(ui, app, Cmd::CommitAll, idle && any);
    entry(ui, app, Cmd::CommitAmend, idle && snap.head.is_some());
    ui.separator();
    entry(ui, app, Cmd::CommitPush, idle && staged && snap.has_remote);
    entry(
        ui,
        app,
        Cmd::CommitSync,
        idle && staged && snap.upstream.is_some(),
    );
    ui.separator();
    entry(ui, app, Cmd::UndoCommit, idle && snap.head.is_some());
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

/// Commit actions for one commit in the graph.
pub fn commit_menu(ui: &mut Ui, id: &str, idle: bool) -> Option<CommitAct> {
    let id = id.to_owned();
    let mut out = None;
    let mut button = |ui: &mut Ui, label: &str, act: CommitAct| {
        if ui.add_enabled(idle, egui::Button::new(label)).clicked() {
            out = Some(act);
        }
    };
    button(ui, "Checkout (Detached)", CommitAct::Detach(id.clone()));
    button(ui, "Create Branch Here…", CommitAct::Branch(id.clone()));
    button(ui, "Create Tag Here…", CommitAct::Tag(id.clone()));
    ui.separator();
    button(ui, "Cherry-Pick Commit", CommitAct::CherryPick(id.clone()));
    button(ui, "Revert Commit", CommitAct::Revert(id.clone()));
    ui.menu_button("Reset Current Branch to Here", |ui| {
        button(
            ui,
            "Soft (keep changes staged)",
            CommitAct::Reset(id.clone(), "--soft"),
        );
        button(
            ui,
            "Mixed (keep changes unstaged)",
            CommitAct::Reset(id.clone(), "--mixed"),
        );
        button(
            ui,
            "Hard (discard changes)…",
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
    let mut keep = true;
    let mut next: Option<Prompt> = None;
    let title = match &prompt {
        Prompt::Input { input, .. } => input.title().to_owned(),
        Prompt::Pick { pick, .. } => pick.title().to_owned(),
        Prompt::Confirm { title, .. } => title.clone(),
    };
    let mut prompt = prompt;
    egui::Window::new(egui::RichText::new(title).size(13.0).strong())
        .id(egui::Id::new("git-prompt"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, vec2(0.0, 90.0))
        .fixed_size(vec2(440.0, 0.0))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            match &mut prompt {
                Prompt::Input {
                    input,
                    value,
                    error,
                } => {
                    let edit = ui.add(
                        egui::TextEdit::singleline(value)
                            .hint_text(input.hint())
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(8, 6)),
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
                    let (ok, cancel) = buttons(ui, &theme, "OK", None);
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
                            .hint_text("Type to filter")
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(8, 6)),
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
                                && ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("+ Create new branch…")
                                                .color(theme.accent),
                                        )
                                        .frame(false),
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
                                ui.label(egui::RichText::new("Nothing to pick.").color(theme.dim));
                            }
                            egui::ScrollArea::vertical()
                                .max_height(300.0)
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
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
                    let (_, cancel) = buttons(ui, &theme, "", None);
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
                    let (ok, cancel) = buttons(ui, &theme, button, alt.as_ref().map(|a| a.0));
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
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 4.0, theme.list_active);
    }
    let glyph = if item.label.starts_with("stash@") {
        '\u{ec26}'
    } else if item.detail == "tag" || item.detail.is_empty() && !item.remote {
        if item.detail == "tag" {
            '\u{ea66}'
        } else {
            ci::GIT_BRANCH
        }
    } else if item.remote && item.detail != "remote branch" {
        ci::FOLDER
    } else {
        ci::GIT_BRANCH
    };
    icons::codicon(
        p,
        egui::pos2(rect.left() + 14.0, rect.center().y),
        glyph,
        14.0,
        theme.dim,
    );
    let g = p.layout_no_wrap(item.label.clone(), FontId::proportional(13.0), theme.text);
    let w = g.size().x;
    p.galley(
        egui::pos2(rect.left() + 30.0, rect.center().y - g.size().y / 2.0),
        g,
        theme.text,
    );
    if !item.detail.is_empty() {
        let mut job = egui::text::LayoutJob::simple_singleline(
            item.detail.clone(),
            FontId::proportional(11.5),
            theme.dim,
        );
        let x = rect.left() + 30.0 + w + 10.0;
        job.wrap = egui::text::TextWrapping::truncate_at_width((rect.right() - x - 8.0).max(10.0));
        let g = p.layout_job(job);
        p.galley(
            egui::pos2(x, rect.center().y - g.size().y / 2.0),
            g,
            theme.dim,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// OK (and an optional second choice) plus Cancel, right-aligned.
fn buttons(ui: &mut Ui, theme: &Theme, ok: &str, alt: Option<&str>) -> ((bool, bool), bool) {
    let mut out = ((false, false), false);
    ui.add_space(2.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if !ok.is_empty() {
            let fg = if theme.accent.r() as u16 * 3
                + theme.accent.g() as u16 * 6
                + theme.accent.b() as u16
                > 1600
            {
                Color32::BLACK
            } else {
                Color32::WHITE
            };
            out.0 .0 = ui
                .add(
                    egui::Button::new(egui::RichText::new(ok).color(fg).size(13.0))
                        .fill(theme.accent)
                        .corner_radius(4.0)
                        .min_size(vec2(72.0, 26.0)),
                )
                .clicked();
        }
        if let Some(alt) = alt {
            out.0 .1 = ui
                .add(
                    egui::Button::new(egui::RichText::new(alt).color(theme.error).size(13.0))
                        .corner_radius(4.0)
                        .min_size(vec2(72.0, 26.0)),
                )
                .clicked();
        }
        out.1 = ui
            .add(
                egui::Button::new(egui::RichText::new("Cancel").size(13.0))
                    .corner_radius(4.0)
                    .min_size(vec2(72.0, 26.0)),
            )
            .clicked();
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
    }

    #[test]
    fn palette_titles_round_trip() {
        for c in PALETTE {
            assert_eq!(palette_cmd(c.title()), Some(*c));
        }
    }
}
