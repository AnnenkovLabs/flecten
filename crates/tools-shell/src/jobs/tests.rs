//! Jobs on another machine, played by a program that runs the command here.

use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::sync::{Arc, Mutex};

use fl_base::testing::{TempDir, temp_dir};
use fl_base::{BoxFuture, env};
use fl_events::ToolResult;
use fl_ports::testing::tool_context;
use fl_ports::{ExecutionBoundary, NestedTools, OsSandbox, Tool, ToolContext};
use serde_json::{Value, json};

use super::record::RemoteTarget;
use super::ssh::{SshHost, prepare_ssh};
use super::{JobsArgs, remote};

/// Runs `bash` for real, and can lose its answers.
#[derive(Default)]
struct Line {
    lost: Mutex<Option<&'static str>>,
    asked: Mutex<Vec<Value>>,
}

impl NestedTools for Line {
    fn resolve(&self, _name: &str) -> Option<Arc<dyn Tool>> {
        None
    }

    fn names(&self) -> Vec<String> {
        Vec::new()
    }

    fn invoke(
        &self,
        tool: Arc<dyn Tool>,
        args: Value,
        context: ToolContext,
    ) -> BoxFuture<'static, ToolResult> {
        self.asked.lock().unwrap().push(args.clone());
        let lost = *self.lost.lock().unwrap();
        Box::pin(async move {
            let mut answer = tool.execute(args, context).await.expect("an answer");
            if let Some(error) = lost {
                return crate::support::failed(error);
            }
            // The model gets less than the whole output; the tool has to cope with that.
            answer.output.truncate(20);
            answer
        })
    }
}

struct Machine {
    dir: TempDir,
    context: ToolContext,
    host: SshHost,
    line: Arc<Line>,
    _agent: UnixListener,
}

fn program(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, PermissionsExt::from_mode(0o700)).unwrap();
}

fn machine() -> Machine {
    let dir = temp_dir();
    let agent = UnixListener::bind(dir.join("agent.sock")).unwrap();
    std::os::unix::fs::symlink("agent.sock", dir.join("agent.link")).unwrap();
    program(&dir.join("ssh-add"), "#!/bin/sh\nexit 0\n");
    // The last argument is the command of the other machine, whose processes are no longer ours.
    program(
        &dir.join("ssh"),
        "#!/bin/bash\n[ -S \"$SSH_AUTH_SOCK\" ] || exit 9\nexec env -u FLECTEN_PROCESS_SCOPE bash -c \"${@: -1}\"\n",
    );
    let hosts = "fixture ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIPUBLIC\nunrelated ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOTHER\n";
    std::fs::write(dir.join("known_hosts"), hosts).unwrap();
    let line = Arc::new(Line::default());
    let mut context = tool_context(&dir);
    context.tools = Some(line.clone());
    let path = format!("{}:{}", dir.display(), env::text("PATH").unwrap());
    // The login shell of macOS puts the folders of the system first again.
    let profile = format!("PATH=\"{}:$PATH\"\n", dir.display());
    for name in [".bash_profile", ".zprofile", ".profile"] {
        std::fs::write(dir.join(name), &profile).unwrap();
    }
    let home = dir.to_string_lossy().into_owned();
    context.env = Arc::new([("PATH".to_owned(), path), ("HOME".to_owned(), home)].into());
    let host = SshHost {
        agent_socket: Some(dir.join("agent.link")),
        known_hosts: dir.join("known_hosts"),
        ssh_add: Some(dir.join("ssh-add")),
        ssh_keygen: env::which("ssh-keygen"),
    };
    Machine {
        dir,
        context,
        host,
        line,
        _agent: agent,
    }
}

fn target(host: &str, cwd: &Path) -> RemoteTarget {
    serde_json::from_value(json!({ "host": host, "cwd": cwd })).unwrap()
}

impl Machine {
    async fn call(&self, args: Value) -> ToolResult {
        let args: JobsArgs = serde_json::from_value(args).unwrap();
        remote::run(&args, &self.context, &self.host).await.unwrap()
    }

    fn submit(&self, id: &str, script: &str) -> Value {
        let argv = ["python3", "-c", script];
        json!({ "op": "submit", "id": id, "remote": target("fixture", &self.dir), "argv": argv })
    }
}

fn ready() -> bool {
    // The runner on the other machine reads `/proc`.
    let ready = cfg!(target_os = "linux")
        && env::which("ssh-keygen").is_some()
        && env::which("python3").is_some();
    if !ready {
        eprintln!("skipped: no Linux, or ssh-keygen or python3 is missing");
    }
    ready
}

#[tokio::test]
async fn a_job_survives_a_lost_answer_and_never_starts_twice() {
    if !ready() {
        return;
    }
    let machine = machine();
    let id = format!("remote-{}", fl_base::hash::uuid());
    let script = "import pathlib\np = pathlib.Path('count')\np.write_text(p.read_text() + 'x' if p.exists() else 'x')\nprint('ready ' + 'long ' * 200)";
    let submit = machine.submit(&id, script);
    *machine.line.lost.lock().unwrap() = Some("connection lost after submit");
    let lost = machine.call(submit.clone()).await;
    assert_eq!(lost.error.as_deref(), Some("connection lost after submit"));
    let advice = format!(
        "Remote operation is unconfirmed. Reconcile {id} with jobs status; do not repeat the workload."
    );
    assert!(lost.output.starts_with(&advice), "{}", lost.output);
    *machine.line.lost.lock().unwrap() = None;

    let again = machine.call(submit).await;
    assert!(again.ok, "{again:?}");
    let done = machine
        .call(json!({ "op": "wait", "id": id, "timeoutMs": 10_000 }))
        .await;
    assert!(
        done.ok && done.output.starts_with(&format!("{id} exited, exit 0")),
        "{done:?}"
    );
    assert_eq!(
        std::fs::read_to_string(machine.dir.join("count")).unwrap(),
        "x"
    );
    let output = machine.call(json!({ "op": "output", "id": id })).await;
    assert!(
        output.output.contains("stdout:\nready long"),
        "{}",
        output.output
    );

    let other = machine.call(machine.submit(&id, "print('other')")).await;
    let taken = "Job id already belongs to another operation";
    assert_eq!(other.error.as_deref(), Some(taken));
    let saved = super::record::saved_jobs(&machine.context).await.unwrap();
    assert_eq!(saved.len(), 1);
    let listed = super::run_jobs(JobsArgs::default(), &machine.context)
        .await
        .unwrap();
    // This session has no terminals, so only the saved jobs could be told.
    assert!(!listed.ok);
}

#[tokio::test]
async fn a_failed_job_tells_its_code() {
    if !ready() {
        return;
    }
    let machine = machine();
    let id = format!("remote-{}", fl_base::hash::uuid());
    machine
        .call(machine.submit(&id, "import sys; sys.exit(7)"))
        .await;
    let failed = machine
        .call(json!({ "op": "wait", "id": id, "timeoutMs": 10_000 }))
        .await;
    assert!(!failed.ok);
    assert!(
        failed.output.contains("failed, exit 7"),
        "{}",
        failed.output
    );
}

#[tokio::test]
async fn an_id_that_is_no_job_reaches_no_file() {
    let machine = machine();
    for (id, error) in [
        ("remote-../../etc", "Invalid remote job id"),
        (
            "remote-00000000-0000-0000-0000-000000000000",
            "Remote job not found in this session",
        ),
    ] {
        let refused = machine.call(json!({ "op": "status", "id": id })).await;
        assert_eq!(refused.error.as_deref(), Some(error));
    }
    assert!(machine.line.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn only_the_agent_and_the_key_of_the_host_are_opened() {
    if !ready() {
        return;
    }
    let mut machine = machine();
    let policy = |allow_network| ExecutionBoundary {
        sandbox: None,
        os_sandbox: Some(Arc::new(OsSandbox {
            enabled: true,
            workspace_root: machine.dir.to_path_buf(),
            allow_network,
            env_allowlist: vec!["PATH".to_owned()],
            ..OsSandbox::default()
        })),
    };
    machine.context.boundary = policy(true);
    let revoked = policy(false);
    machine.context.security = Some(Arc::new(move || revoked.clone()));
    let (context, host) = (&machine.context, &machine.host);
    let fixture = target("fixture", &machine.dir);
    let Ok(access) = prepare_ssh(&fixture, context, host).await.unwrap() else {
        panic!("the machine is reachable");
    };
    let socket = machine.dir.join("agent.sock");
    let path = access.context.env.get("SSH_AUTH_SOCK").map(Path::new);
    assert_eq!(path, Some(socket.as_path()));
    let now = access.context.current_boundary().os_sandbox.unwrap();
    assert!(
        !now.allow_network,
        "a later change of the rules still counts"
    );
    assert!(now.read_only_paths.contains(&socket));
    assert!(now.env_allowlist.iter().any(|name| name == "SSH_AUTH_SOCK"));
    for option in [
        "StrictHostKeyChecking=yes",
        "ForwardAgent=no",
        "IdentityFile=none",
    ] {
        assert!(
            access.arguments.iter().any(|argument| argument == option),
            "{option}"
        );
    }
    let hosts = access
        .arguments
        .iter()
        .find_map(|argument| argument.strip_prefix("UserKnownHostsFile="));
    let hosts = std::fs::read_to_string(hosts.expect("a file of hosts")).unwrap();
    assert!(hosts.contains("fixture ssh-ed25519") && !hosts.contains("unrelated"));

    let refusal = |target: RemoteTarget, host: SshHost| async move {
        let refused = prepare_ssh(&target, context, &host).await.unwrap();
        let Err(refused) = refused else {
            panic!("the machine is out of reach");
        };
        refused.data.unwrap()
    };
    let unknown = refusal(target("unknown", &machine.dir), copy(host)).await;
    let expected = json!({
        "kind": "remote_capability", "code": "host_key_unavailable", "host": "unknown", "port": 22,
    });
    assert_eq!(unknown, expected);
    let gone = SshHost {
        agent_socket: Some(machine.dir.join("missing")),
        ..copy(host)
    };
    assert_eq!(refusal(fixture, gone).await["code"], "auth_unavailable");
}

fn copy(host: &SshHost) -> SshHost {
    SshHost {
        agent_socket: host.agent_socket.clone(),
        known_hosts: host.known_hosts.clone(),
        ssh_add: host.ssh_add.clone(),
        ssh_keygen: host.ssh_keygen.clone(),
    }
}
