//! Two computers, each with a project, a profile and sandboxes of its own.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use fl_base::paths::session_paths;
use fl_base::testing::{TempDir, temp_dir};
use fl_base::{Abort, BoxFuture, Result, hash, time};
use fl_exec::sandbox::{SandboxManager, SandboxManagerOptions};
use fl_move::{
    LandHost, Mark, MarkKept, PackInput, SettleHost, SettleInput, SettleOutcome, build_package,
    land_package, moves_dir, settle_move, write_mark,
};
use fl_ports::MoveHost;
use fl_proto_services::moves::{MoveLanded, MoveManifest, MoveMark, MoveMarkState, MovePeer};

pub const SESSION: &str = "s_moving";

pub fn git(cwd: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(cwd)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// What a person sees of the work in a repository.
pub fn state(folder: &Path) -> (String, String, String) {
    let paths = ["--", ".", ":(exclude).flecten", ":(exclude).liquid"];
    let with = |args: &[&str]| git(folder, &[args, &paths].concat());
    (
        with(&["status", "--porcelain", "-uall"]),
        with(&["diff"]),
        with(&["diff", "--cached"]),
    )
}

struct Host {
    cwd: PathBuf,
}

impl MoveHost for Host {
    fn cwd(&self) -> PathBuf {
        self.cwd.clone()
    }
    fn trusted(&self) -> bool {
        false
    }
    fn is_lines_home(&self) -> bool {
        false
    }
    fn is_working(&self, _: &str) -> bool {
        false
    }
    fn release(&self, _: &str) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn delete_session(&self, session_id: &str) -> BoxFuture<'static, Result<()>> {
        let folder = session_paths(&self.cwd, session_id).unwrap().session;
        Box::pin(async move { Ok(fs::remove_dir_all(folder)?) })
    }
    fn repository_of(&self, _: PathBuf) -> BoxFuture<'static, Option<String>> {
        Box::pin(async { None })
    }
}

pub struct Computer {
    pub project: PathBuf,
    pub profile: PathBuf,
    pub host: Arc<dyn MoveHost>,
    pub sandboxes: SandboxManager,
    _root: TempDir,
}

/// A computer with an empty project folder. The broken `.git` beside it keeps git from walking up
/// into the repository the tests run in.
pub fn computer() -> Computer {
    let root = temp_dir();
    fs::write(root.join(".git"), "no repository").unwrap();
    let project = root.join("project");
    let profile = root.join("profile");
    fs::create_dir_all(&project).unwrap();
    fs::create_dir_all(&profile).unwrap();
    Computer {
        host: host(&project),
        sandboxes: sandboxes(&project, &root),
        project,
        profile,
        _root: root,
    }
}

fn host(project: &Path) -> Arc<dyn MoveHost> {
    let cwd = project.to_owned();
    Arc::new(Host { cwd })
}

fn sandboxes(project: &Path, root: &Path) -> SandboxManager {
    SandboxManager::new(SandboxManagerOptions {
        project: project.to_owned(),
        root: Some(root.join("trees")),
        ports: Some(root.join("ports")),
        trusted: None,
    })
}

impl Computer {
    /// Works in another folder of this computer from now on.
    pub fn set_project(&mut self, project: &Path) {
        fs::create_dir_all(project).unwrap();
        self.project = project.to_owned();
        self.host = host(project);
        self.sandboxes = sandboxes(project, &self._root);
    }
}

/// Two clones of one repository with work in the first.
pub fn clones() -> (Computer, Computer) {
    let (a, b) = (computer(), computer());
    git(&a.project, &["init", "-q", "-b", "main"]);
    fs::write(a.project.join("one"), "1\n").unwrap();
    fs::write(a.project.join("two"), "2\n").unwrap();
    git(&a.project, &["add", "-A"]);
    git(&a.project, &["commit", "-qm", "first"]);
    git(
        &b.project,
        &["clone", "-q", a.project.to_str().unwrap(), "."],
    );
    fs::write(a.project.join("one"), "1 changed\n").unwrap();
    fs::write(a.project.join("staged"), "staged\n").unwrap();
    git(&a.project, &["add", "staged"]);
    fs::write(a.project.join("new"), "new\n").unwrap();
    (a, b)
}

pub fn chat(computer: &Computer) {
    let paths = session_paths(&computer.project, SESSION).unwrap();
    fs::create_dir_all(&paths.session).unwrap();
    let line = format!(
        r#"{{"seq":1,"ts":"2026-01-01T00:00:00.000Z","schemaVersion":1,"sessionId":"{SESSION}","event":{{"type":"session.started","sessionId":"{SESSION}","provider":"p","model":"m","prompt":"hi"}}}}"#
    );
    fs::write(paths.events, format!("{line}\n")).unwrap();
}

pub fn move_id() -> String {
    format!("mv_{}", hash::hex(&hash::random_bytes::<8>()))
}

pub fn land_host(computer: &Computer) -> LandHost {
    LandHost {
        cwd: computer.project.clone(),
        profile: computer.profile.clone(),
        sandboxes: computer.sandboxes.clone(),
        host: computer.host.clone(),
    }
}

/// Packs the chat on `from` and brings the package to `to`.
pub async fn carry(from: &Computer, to: &Computer, id: &str) -> Result<MoveManifest> {
    let folder = from
        .sandboxes
        .for_session(SESSION)
        .map_or_else(|| from.project.clone(), |record| record.path.into());
    let previous = fl_move::read_mark(&from.project, SESSION)?;
    let leaving = Mark {
        kept: MarkKept {
            mark: MoveMark {
                id: id.to_owned(),
                state: MoveMarkState::Leaving,
                peer: MovePeer {
                    location: None,
                    name: "there".into(),
                    cwd: String::new(),
                },
                at: time::now_iso(),
                left: None,
            },
            submodules: None,
            renamed: previous.as_ref().and_then(|mark| mark.kept.renamed.clone()),
            carried: None,
        },
        previous: None,
    };
    write_mark(&from.project, SESSION, Some(leaving.clone())).await?;
    let dir = moves_dir(&from.profile, id)?;
    let packed = build_package(&PackInput {
        cwd: from.project.clone(),
        folder,
        dir: dir.clone(),
        session_id: SESSION.into(),
        move_id: id.into(),
        title: "A chat".into(),
        known: Vec::new(),
        include: Vec::new(),
        arrived: previous.map(|mark| mark.kept.renamed),
        abort: Abort::new(),
    })
    .await?;
    let mut leaving = leaving;
    leaving.kept.mark.left = packed.left;
    write_mark(&from.project, SESSION, Some(leaving)).await?;
    let target = moves_dir(&to.profile, id)?;
    fs::create_dir_all(&target)?;
    for file in &packed.manifest.files {
        fs::copy(
            dir.join(file.name.as_str()),
            target.join(file.name.as_str()),
        )?;
    }
    Ok(packed.manifest)
}

pub async fn settle(computer: &Computer, id: &str, outcome: SettleOutcome) -> Result<()> {
    let host = SettleHost {
        cwd: computer.project.clone(),
        profile: computer.profile.clone(),
        sandboxes: computer.sandboxes.clone(),
        host: computer.host.clone(),
    };
    let input = SettleInput {
        session_id: SESSION.into(),
        move_id: id.into(),
        outcome,
        to: None,
    };
    settle_move(host, input).await
}

pub async fn move_chat(from: &Computer, to: &Computer) -> Result<MoveLanded> {
    let id = move_id();
    let manifest = carry(from, to, &id).await?;
    let landed = land_package(land_host(to), manifest, Abort::new(), None).await?;
    settle(from, &id, SettleOutcome::Left).await?;
    Ok(landed)
}
