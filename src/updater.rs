use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const REPO_URL: &str = "https://github.com/CratusGod/AI-CliPick.git";
pub const ONE_LINE_INSTALL_CMD: &str =
    "curl -fsSL https://raw.githubusercontent.com/CratusGod/AI-CliPick/main/install.sh | bash";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheck {
    UpToDate {
        sha: String,
    },
    UpdateAvailable {
        local_sha: String,
        remote_sha: String,
    },
    UnknownLocal {
        remote_sha: String,
    },
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn current_sha() -> &'static str {
    env!("AI_CLIPICK_GIT_SHA")
}

pub fn current_short_sha() -> &'static str {
    env!("AI_CLIPICK_GIT_SHORT")
}

pub fn short_sha(sha: &str) -> &str {
    if sha.len() >= 7 { &sha[..7] } else { sha }
}

pub fn parse_ls_remote_sha(stdout: &str) -> Option<String> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((sha, _refname)) = trimmed.split_once(char::is_whitespace) {
            let clean = sha.trim();
            if clean.len() == 40 && clean.chars().all(|c| c.is_ascii_hexdigit()) {
                return Some(clean.to_string());
            }
        }
    }
    None
}

pub fn compare_shas(local_sha: &str, remote_sha: String) -> UpdateCheck {
    if local_sha == "unknown" || local_sha.is_empty() {
        UpdateCheck::UnknownLocal { remote_sha }
    } else if local_sha == remote_sha {
        UpdateCheck::UpToDate { sha: remote_sha }
    } else {
        UpdateCheck::UpdateAvailable {
            local_sha: local_sha.to_string(),
            remote_sha,
        }
    }
}

pub fn check_for_updates() -> Result<UpdateCheck, String> {
    let output = Command::new("git")
        .args(["ls-remote", REPO_URL, "refs/heads/main"])
        .output()
        .map_err(|e| format!("Failed to run git ls-remote: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "Could not reach GitHub to check for updates".to_string()
        } else {
            format!("Update check failed: {stderr}")
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let remote_sha = parse_ls_remote_sha(&stdout)
        .ok_or_else(|| "Unexpected response from git ls-remote".to_string())?;

    Ok(compare_shas(current_sha(), remote_sha))
}

pub fn run_one_line_installer() -> Result<String, String> {
    let output = Command::new("bash")
        .args(["-c", ONE_LINE_INSTALL_CMD])
        .output()
        .map_err(|e| format!("Failed to launch updater command: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    if !output.status.success() {
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(format!("Update failed: {detail}"));
    }

    Ok(stdout)
}

pub fn installed_binary_path() -> PathBuf {
    if let Some(home) = dirs::home_dir() {
        let p = home.join(".local").join("bin").join("ai-clipick");
        if p.is_file() {
            return p;
        }
    }
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("ai-clipick"))
}

pub fn spawn_self_restart(from_desktop: bool, dir: Option<&Path>) -> Result<(), String> {
    let exe = installed_binary_path();
    let mut cmd = Command::new(&exe);
    if from_desktop {
        cmd.arg("--desktop");
    }
    if let Some(d) = dir {
        cmd.arg("--dir").arg(d);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    cmd.spawn()
        .map_err(|e| format!("Failed to restart {}: {e}", exe.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_git_ls_remote_output_and_compares_shas() {
        let sample = "b9cc7bf1234567890abcdef1234567890abcdef1\trefs/heads/main\n";
        let parsed = parse_ls_remote_sha(sample).unwrap();
        assert_eq!(parsed, "b9cc7bf1234567890abcdef1234567890abcdef1");
        assert_eq!(short_sha(&parsed), "b9cc7bf");

        assert_eq!(
            compare_shas(&parsed, parsed.clone()),
            UpdateCheck::UpToDate {
                sha: parsed.clone()
            }
        );
        assert_eq!(
            compare_shas("0000000000000000000000000000000000000000", parsed.clone()),
            UpdateCheck::UpdateAvailable {
                local_sha: "0000000000000000000000000000000000000000".to_string(),
                remote_sha: parsed.clone(),
            }
        );
        assert_eq!(
            compare_shas("unknown", parsed.clone()),
            UpdateCheck::UnknownLocal { remote_sha: parsed }
        );
    }
}
