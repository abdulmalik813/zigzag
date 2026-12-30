//! Freebuff CLI connection: writes the workspace Freebuff reads (its MCP
//! server and brief) and opens Freebuff in a terminal of its own.
//!
//! Freebuff's CLI is an interactive TUI with no print or headless mode, so it
//! can't be run like the Agent panel's one-shot agents. It does read
//! `.agents/mcp.json` from the working folder, and `--trust-agents` loads it
//! without asking, so ZigZag connects it to the live design through its MCP
//! server instead.

use std::path::{Path, PathBuf};
use zigzag::tr;

/// Freebuff's product name (not translated).
pub const NAME: &str = "Freebuff";
/// How to install Freebuff's CLI.
pub const INSTALL: &str = "npm install -g freebuff";

/// Standing instructions in Freebuff's workspace.
const BRIEF: &str = "\
# ZigZag design agent

You are connected to ZigZag's MCP server `zigzag`. The design open in front in ZigZag is the one to change.

- Start with `get_design`: it shows the open document, its objects, hoop and selection. What the person calls \"this\" is `selected`.
- Make the changes they ask for with ZigZag's MCP tools (for example `add_svg`, `set_object`, `add_text`, `transform_objects`, `add_from_library`). Each call changes the live design in ZigZag at once and is one undo step.
- Use `render_preview` and `check_design` to check your work. Do not edit files on disk as a substitute for the ZigZag tools.
- Keep coordinates in millimetres from the hoop centre (+x right, +y down).
";

/// Where Freebuff's workspace is kept: a folder of ZigZag's own.
pub fn workspace_dir() -> PathBuf {
    std::env::temp_dir().join("zigzag-freebuff")
}

/// Freebuff's `.agents/mcp.json` for `mcp_url`, pretty-printed for reading
/// and copying.
pub fn config_json(mcp_url: &str) -> String {
    let config = serde_json::json!({
        "mcpServers": { "zigzag": { "type": "http", "url": mcp_url } }
    });
    format!(
        "{}\n",
        serde_json::to_string_pretty(&config).unwrap_or_default()
    )
}

/// Set up Freebuff's workspace in `dir`: its HTTP MCP server in
/// `.agents/mcp.json` and the brief as `AGENTS.md`.
pub fn write_workspace(dir: &Path, mcp_url: &str) -> Result<(), String> {
    let agents = dir.join(".agents");
    std::fs::create_dir_all(&agents).map_err(|e| e.to_string())?;
    zigzag::safe_write::write(&agents.join("mcp.json"), config_json(mcp_url).as_bytes())
        .map_err(|e| e.to_string())?;
    zigzag::safe_write::write(&dir.join("AGENTS.md"), BRIEF.as_bytes())
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// The names a Freebuff program can have beside the PATH directories.
fn program_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &["freebuff.cmd", "freebuff.exe", "freebuff.bat"]
    } else {
        &["freebuff"]
    }
}

/// The usual places npm puts Freebuff's command.
#[cfg_attr(test, allow(dead_code))]
fn extra_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if cfg!(windows) {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("npm"));
        }
    } else {
        dirs.extend(
            ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"]
                .into_iter()
                .map(PathBuf::from),
        );
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            dirs.push(home.join(".local/bin"));
            dirs.push(home.join(".npm-global/bin"));
        }
    }
    dirs
}

fn find_in(dirs: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    let names = program_names();
    for dir in dirs {
        for name in names {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// PATH from the login shell, so a Mac app opened from Finder finds commands
/// installed by nvm, Volta or a custom npm prefix.
#[cfg(not(windows))]
fn login_path() -> Option<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let out = std::process::Command::new(&shell)
        .args(["-ilc", "printf '__TL__%s__TL__' \"$PATH\""])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout).to_string();
    let a = s.find("__TL__")? + 6;
    let b = s[a..].find("__TL__")? + a;
    Some(s[a..b].to_string())
}

/// Freebuff's program: on PATH, in the usual npm folders, and on Mac or
/// Linux in the login shell's PATH too.
#[cfg_attr(test, allow(dead_code))]
pub fn find_program() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    dirs.extend(extra_dirs());
    if let Some(p) = find_in(dirs) {
        return Some(p);
    }
    #[cfg(not(windows))]
    if let Some(path) = login_path() {
        if let Some(p) = find_in(std::env::split_paths(&path)) {
            return Some(p);
        }
    }
    None
}

#[cfg(unix)]
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// The shell script a terminal opens: go to the workspace and run Freebuff
/// there with the repo's `.agents/mcp.json` trusted.
#[cfg(unix)]
fn script_body(dir: &Path, program: &Path) -> String {
    format!(
        "#!/bin/sh\ncd {} || exit 1\nexec {} --cwd {} --trust-agents\n",
        shell_quote(&dir.to_string_lossy()),
        shell_quote(&program.to_string_lossy()),
        shell_quote(&dir.to_string_lossy()),
    )
}

#[cfg(unix)]
fn write_script(dir: &Path, program: &Path) -> Result<PathBuf, String> {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join(if cfg!(target_os = "macos") {
        "open-freebuff.command"
    } else {
        "open-freebuff.sh"
    });
    zigzag::safe_write::write(&script, script_body(dir, program).as_bytes())
        .map_err(|e| e.to_string())?;
    let mut perms = std::fs::metadata(&script)
        .map_err(|e| e.to_string())?
        .permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&script, perms).map_err(|e| e.to_string())?;
    Ok(script)
}

/// Open Freebuff's CLI in a terminal window in `dir`, with the workspace's
/// `.agents/mcp.json` trusted.
#[cfg(not(test))]
fn launch_terminal(program: &Path, dir: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        std::process::Command::new(program)
            .arg("--cwd")
            .arg(dir)
            .arg("--trust-agents")
            .current_dir(dir)
            .creation_flags(CREATE_NEW_CONSOLE)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        let script = write_script(dir, program)?;
        std::process::Command::new("open")
            .arg("-a")
            .arg("Terminal")
            .arg(&script)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let script = write_script(dir, program)?;
        // (Terminals differ in how they take a script; try the usual ones.)
        let script_arg = script.into_os_string();
        let tries: [(&str, Vec<std::ffi::OsString>); 6] = [
            ("x-terminal-emulator", vec!["-e".into(), script_arg.clone()]),
            ("gnome-terminal", vec!["--".into(), script_arg.clone()]),
            ("konsole", vec!["-e".into(), script_arg.clone()]),
            ("kitty", vec![script_arg.clone()]),
            ("alacritty", vec!["-e".into(), script_arg.clone()]),
            ("xterm", vec!["-e".into(), script_arg]),
        ];
        for (term, args) in tries {
            let Ok(mut child) = std::process::Command::new(term)
                .args(&args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
            else {
                continue;
            };
            // Some terminals keep running; others fork and exit with the
            // terminal's status. A quick failure means the next one may work.
            std::thread::sleep(std::time::Duration::from_millis(80));
            match child.try_wait() {
                Ok(Some(status)) if !status.success() => continue,
                _ => return Ok(()),
            }
        }
        Err("no terminal found".to_string())
    }
}

/// Write the workspace for `url` at `dir`, then find and open Freebuff with
/// `find` and `launch`. Returns the panel message and whether it failed.
fn open_in(
    url: &str,
    dir: &Path,
    find: &dyn Fn() -> Option<PathBuf>,
    launch: &dyn Fn(&Path, &Path) -> Result<(), String>,
) -> (String, bool) {
    if let Err(e) = write_workspace(dir, url) {
        return (
            tr!("Couldn't set up Freebuff: {error}", error = e).to_string(),
            true,
        );
    }
    let Some(program) = find() else {
        return (
            tr!(
                "Freebuff is not installed. Install it with npm install -g freebuff, then try again."
            )
            .to_string(),
            true,
        );
    };
    if let Err(e) = launch(&program, dir) {
        return (
            tr!("Couldn't open a terminal: {error}", error = e).to_string(),
            true,
        );
    }
    (tr!("Freebuff is open in a terminal.").to_string(), false)
}

/// Write Freebuff's workspace for `url` and open its CLI in a terminal.
/// Returns the message to show in the panel and whether it failed.
pub fn open(url: &str, dir_override: Option<PathBuf>) -> (String, bool) {
    let dir = dir_override.unwrap_or_else(workspace_dir);
    #[cfg(not(test))]
    {
        open_in(url, &dir, &find_program, &launch_terminal)
    }
    #[cfg(test)]
    {
        // (The panel test doesn't open a real terminal window; the finder,
        // launch and error paths are checked with open_in below.)
        open_in(url, &dir, &|| Some(PathBuf::from("freebuff")), &|_, _| Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "zigzag-freebuff-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn workspace_has_mcp_config_and_brief() {
        let dir = test_dir("workspace");
        write_workspace(&dir, "http://127.0.0.1:4711/mcp").unwrap();
        let text = std::fs::read_to_string(dir.join(".agents/mcp.json")).unwrap();
        let config: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(config["mcpServers"]["zigzag"]["type"], "http");
        assert_eq!(
            config["mcpServers"]["zigzag"]["url"],
            "http://127.0.0.1:4711/mcp"
        );
        assert_eq!(text, config_json("http://127.0.0.1:4711/mcp"));
        let brief = std::fs::read_to_string(dir.join("AGENTS.md")).unwrap();
        assert!(brief.contains("get_design"));
        assert!(brief.contains("ZigZag"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_in_reports_missing_program_and_launch_errors() {
        let dir = test_dir("open");
        let (note, failed) = open_in("http://127.0.0.1:4711/mcp", &dir, &|| None, &|_, _| Ok(()));
        assert!(failed && note.contains("not installed"), "{note}");
        assert!(
            dir.join(".agents/mcp.json").is_file(),
            "the workspace is still set up"
        );

        let program = dir.join("freebuff");
        let called = std::cell::RefCell::new(Vec::new());
        let (note, failed) = open_in(
            "http://127.0.0.1:4711/mcp",
            &dir,
            &|| Some(program.clone()),
            &|p, d| {
                called.borrow_mut().push((p.to_path_buf(), d.to_path_buf()));
                Err("no display".into())
            },
        );
        assert!(failed);
        assert!(
            note.contains("Couldn't open a terminal") && note.contains("no display"),
            "{note}"
        );
        assert_eq!(called.borrow()[0], (program.clone(), dir.clone()));

        let (note, failed) = open_in(
            "http://127.0.0.1:4711/mcp",
            &dir,
            &|| Some(program.clone()),
            &|p, d| {
                called.borrow_mut().push((p.to_path_buf(), d.to_path_buf()));
                Ok(())
            },
        );
        assert!(!failed, "{note}");
        assert!(note.contains("open in a terminal"), "{note}");
        assert_eq!(called.borrow().len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn program_is_found_in_a_folder() {
        let dir = test_dir("program");
        std::fs::create_dir_all(&dir).unwrap();
        let name = program_names()[0];
        let exe = dir.join(name);
        zigzag::safe_write::write(&exe, b"#!/bin/sh\n").unwrap();
        assert_eq!(find_in([dir.clone()]), Some(exe));
        let empty = test_dir("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert_eq!(find_in([empty.clone()]), None);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&empty);
    }

    #[cfg(unix)]
    #[test]
    fn launcher_script_quotes_paths_and_trusts_agents() {
        let body = script_body(
            Path::new("/tmp/my folder"),
            Path::new("/usr/local/bin/freebuff"),
        );
        assert!(body.contains("cd '/tmp/my folder' || exit 1"));
        assert!(
            body.contains("exec '/usr/local/bin/freebuff' --cwd '/tmp/my folder' --trust-agents")
        );
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }
}
