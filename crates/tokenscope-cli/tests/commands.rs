use serde_json::Value;
use std::{env, fs, path::PathBuf, process::Command, time::SystemTime};

struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = env::temp_dir().join(format!("tokenscope-cli-{}-{stamp}", std::process::id()));
        fs::create_dir(&root).unwrap();
        #[cfg(unix)]
        let root = root.canonicalize().unwrap();
        Self(root)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_tokenscope-cli"));
        cmd.env_clear()
            .current_dir(&self.0)
            .arg("--json")
            .args(args);
        if let Some(root) = env::var_os("SystemRoot") {
            cmd.env("SystemRoot", root);
        }
        for key in [
            "HOME",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "TOKENSCOPE_HOME",
            "PATH",
        ] {
            cmd.env(key, &self.0);
        }
        cmd
    }

    fn run(&self, args: &[&str], code: i32) -> Value {
        let out = self.command(args).output().unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?}: {out:?}");
        let response: Value =
            serde_json::from_slice(if code == 0 { &out.stdout } else { &out.stderr }).unwrap();
        assert_eq!(response["ok"], code == 0);
        response
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn mcp_targets_and_arguments_are_preserved() {
    let sandbox = Sandbox::new();
    let upsert = [
        "mcp",
        "upsert",
        "demo",
        "--transport",
        "stdio",
        "--command",
        "central",
        "--arg",
        "--version",
    ];
    let result = sandbox.run(&upsert, 0);
    assert_eq!(result["data"]["canonical"]["args"][0], "--version");
    let providers = sandbox.run(&["mcp", "list"], 0);
    let any_ready = providers["data"]["providers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|provider| provider["ready"] == true && provider["installed"] == true);
    sandbox.run(&["mcp", "enable", "demo", "--all"], i32::from(!any_ready));
    assert!(!sandbox.0.join(".codex").exists());
    sandbox.run(&["mcp", "import", "-", "--no-central"], 2);
    sandbox.run(
        &[
            "mcp",
            "upsert",
            "demo",
            "--no-central",
            "--agent",
            "claude",
            "--transport",
            "stdio",
            "--command",
            "local",
        ],
        0,
    );
    let result = sandbox.run(&["mcp", "show", "demo"], 0);
    assert_eq!(result["data"]["canonical"]["command"], "central");
    let claude = sandbox.run(&["mcp", "show", "demo", "--provider", "claude"], 0);
    assert_eq!(claude["data"]["entry"]["command"], "local");
    sandbox.run(
        &["mcp", "remove", "mcp:demo", "--delete-central", "--yes"],
        0,
    );
    sandbox.run(&["mcp", "show", "demo"], 1);
}

#[test]
fn local_skills_are_skipped_only_for_automatic_selection() {
    let sandbox = Sandbox::new();
    for name in ["first", "second"] {
        let dir = sandbox.0.join("skills").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("SKILL.md"), "# local").unwrap();
    }
    assert_eq!(
        sandbox.run(&["skills", "update", "--all"], 0)["data"],
        serde_json::json!([])
    );
    let result = sandbox.run(&["skills", "update", "first", "second"], 1);
    assert_eq!(result["details"]["results"].as_array().unwrap().len(), 2);
}
