// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Unified Linux POSIX + PowerShell + MS-DOS terminal shell parser & normalizer.
extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellDialect {
    Auto,
    LinuxPosix,
    PowerShell,
    MsDos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedirectMode {
    Overwrite,
    Append,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redirect {
    pub mode: RedirectMode,
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellCommand {
    ListDir(Vec<String>),
    ChangeDir(Option<String>),
    PrintWorkingDir,
    Copy { src: String, dst: String },
    Move { src: String, dst: String },
    Remove(Vec<String>),
    MakeDir(Vec<String>),
    RemoveDir(Vec<String>),
    ReadFile(Vec<String>),
    SearchText { pattern: String, targets: Vec<String> },
    ListProcesses,
    KillProcess(Vec<String>),
    DiskUsage(Vec<String>),
    ClearScreen,
    Version,
    Volume(Option<String>),
    PackageManager(Vec<String>),
    FileManager(Vec<String>),
    External { program: String, args: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineStage {
    pub command: ShellCommand,
    pub redirect: Option<Redirect>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedLine {
    pub dialect: ShellDialect,
    pub stages: Vec<PipelineStage>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellError {
    EmptyInput,
    EmptyPipeStage,
    MissingRedirectTarget,
    MissingArgument,
}

pub struct UnifiedShell {
    dialect: ShellDialect,
    env: BTreeMap<String, String>,
    history: Vec<String>,
    max_history: usize,
}

impl UnifiedShell {
    pub const DEFAULT_MAX_HISTORY: usize = 128;

    pub fn new(dialect: ShellDialect, max_history: usize) -> Self {
        Self {
            dialect,
            env: BTreeMap::new(),
            history: Vec::new(),
            max_history,
        }
    }

    pub fn set_dialect(&mut self, dialect: ShellDialect) {
        self.dialect = dialect;
    }

    pub fn dialect(&self) -> ShellDialect {
        self.dialect
    }

    pub fn set_env(&mut self, key: &str, val: &str) {
        self.env.insert(String::from(key), String::from(val));
    }

    pub fn history(&self) -> &[String] {
        &self.history
    }

    pub fn record_history(&mut self, line: &str) {
        let trimmed = line.trim();
        if trimmed.is_empty() || self.max_history == 0 {
            return;
        }
        if self.history.len() >= self.max_history {
            let overflow = self.history.len().saturating_sub(self.max_history).saturating_add(1);
            self.history.drain(0..overflow);
        }
        self.history.push(String::from(trimmed));
    }

    /// Expand `$VAR`, `${VAR}`, and `%VAR%` using the shell environment.
    pub fn expand_env(&self, input: &str) -> String {
        let bytes = input.as_bytes();
        let mut out = String::with_capacity(input.len());
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'$' {
                if let Some(next) = i.checked_add(1) {
                    if next < bytes.len() && bytes[next] == b'{' {
                        if let Some(rel) = input[next + 1..].find('}') {
                            let name = &input[next + 1..next + 1 + rel];
                            if let Some(v) = self.env.get(name) {
                                out.push_str(v);
                            }
                            i = next + 1 + rel + 1;
                            continue;
                        }
                    } else if next < bytes.len() && is_var_char(bytes[next]) {
                        let mut end = next;
                        while end < bytes.len() && is_var_char(bytes[end]) {
                            end = end.saturating_add(1);
                        }
                        let name = &input[next..end];
                        if let Some(v) = self.env.get(name) {
                            out.push_str(v);
                        }
                        i = end;
                        continue;
                    }
                }
            } else if bytes[i] == b'%' {
                if let Some(next) = i.checked_add(1) {
                    if let Some(rel) = input[next..].find('%') {
                        if rel > 0 && input[next..next + rel].bytes().all(is_var_char) {
                            let name = &input[next..next + rel];
                            if let Some(v) = self.env.get(name) {
                                out.push_str(v);
                            }
                            i = next + rel + 1;
                            continue;
                        }
                    }
                }
            }
            if let Some(ch) = input[i..].chars().next() {
                out.push(ch);
                i = i.saturating_add(ch.len_utf8());
            } else {
                break;
            }
        }
        out
    }

    /// Parse and normalize a full command line, recording it in bounded history.
    pub fn parse_and_record(&mut self, line: &str) -> Result<ParsedLine, ShellError> {
        self.record_history(line);
        self.parse(line)
    }

    pub fn parse(&self, line: &str) -> Result<ParsedLine, ShellError> {
        let expanded = self.expand_env(line);
        let trimmed = expanded.trim();
        if trimmed.is_empty() {
            return Err(ShellError::EmptyInput);
        }

        let mut stages = Vec::new();
        let mut detected = self.dialect;
        for raw_stage in trimmed.split('|') {
            let stage_str = raw_stage.trim();
            if stage_str.is_empty() {
                return Err(ShellError::EmptyPipeStage);
            }
            let (cmd_part, redirect) = split_redirect(stage_str)?;
            let tokens: Vec<String> = cmd_part.split_whitespace().map(String::from).collect();
            if tokens.is_empty() {
                return Err(ShellError::EmptyPipeStage);
            }
            let (stage_dialect, command) = normalize_command(&tokens[0], &tokens[1..], self.dialect)?;
            if detected == ShellDialect::Auto {
                detected = stage_dialect;
            }
            stages.push(PipelineStage { command, redirect });
        }

        Ok(ParsedLine { dialect: detected, stages })
    }
}

fn is_var_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn split_redirect(stage: &str) -> Result<(&str, Option<Redirect>), ShellError> {
    if let Some(pos) = stage.find(">>") {
        let target = stage[pos + 2..].trim();
        if target.is_empty() {
            return Err(ShellError::MissingRedirectTarget);
        }
        return Ok((
            stage[..pos].trim(),
            Some(Redirect { mode: RedirectMode::Append, target: String::from(target) }),
        ));
    }
    if let Some(pos) = stage.find('>') {
        let target = stage[pos + 1..].trim();
        if target.is_empty() {
            return Err(ShellError::MissingRedirectTarget);
        }
        return Ok((
            stage[..pos].trim(),
            Some(Redirect { mode: RedirectMode::Overwrite, target: String::from(target) }),
        ));
    }
    Ok((stage, None))
}

fn require_pair(args: &[String]) -> Result<(String, String), ShellError> {
    if args.len() < 2 {
        return Err(ShellError::MissingArgument);
    }
    Ok((args[0].clone(), args[1].clone()))
}

fn normalize_command(
    head: &str,
    args: &[String],
    mode: ShellDialect,
) -> Result<(ShellDialect, ShellCommand), ShellError> {
    let lower = head.to_ascii_lowercase();
    let allow_ps = matches!(mode, ShellDialect::Auto | ShellDialect::PowerShell);
    let allow_dos = matches!(mode, ShellDialect::Auto | ShellDialect::MsDos);
    let allow_posix = matches!(mode, ShellDialect::Auto | ShellDialect::LinuxPosix);

    if allow_ps {
        let cmd = match lower.as_str() {
            "get-childitem" => Some(ShellCommand::ListDir(args.to_vec())),
            "set-location" => Some(ShellCommand::ChangeDir(args.first().cloned())),
            "get-location" => Some(ShellCommand::PrintWorkingDir),
            "copy-item" => {
                let (src, dst) = require_pair(args)?;
                Some(ShellCommand::Copy { src, dst })
            }
            "move-item" => {
                let (src, dst) = require_pair(args)?;
                Some(ShellCommand::Move { src, dst })
            }
            "remove-item" => Some(ShellCommand::Remove(args.to_vec())),
            "new-item" => Some(ShellCommand::MakeDir(args.to_vec())),
            "get-content" => Some(ShellCommand::ReadFile(args.to_vec())),
            "select-string" => {
                let pat = args.first().ok_or(ShellError::MissingArgument)?.clone();
                Some(ShellCommand::SearchText { pattern: pat, targets: args[1..].to_vec() })
            }
            "get-process" => Some(ShellCommand::ListProcesses),
            "stop-process" => Some(ShellCommand::KillProcess(args.to_vec())),
            "get-disk" => Some(ShellCommand::DiskUsage(args.to_vec())),
            "clear-host" => Some(ShellCommand::ClearScreen),
            _ => None,
        };
        if let Some(c) = cmd {
            return Ok((ShellDialect::PowerShell, c));
        }
    }

    if allow_dos {
        let cmd = match lower.as_str() {
            "dir" => Some(ShellCommand::ListDir(args.to_vec())),
            "copy" => {
                let (src, dst) = require_pair(args)?;
                Some(ShellCommand::Copy { src, dst })
            }
            "move" => {
                let (src, dst) = require_pair(args)?;
                Some(ShellCommand::Move { src, dst })
            }
            "del" => Some(ShellCommand::Remove(args.to_vec())),
            "md" => Some(ShellCommand::MakeDir(args.to_vec())),
            "rd" => Some(ShellCommand::RemoveDir(args.to_vec())),
            "type" => Some(ShellCommand::ReadFile(args.to_vec())),
            "findstr" => {
                let pat = args.first().ok_or(ShellError::MissingArgument)?.clone();
                Some(ShellCommand::SearchText { pattern: pat, targets: args[1..].to_vec() })
            }
            "tasklist" => Some(ShellCommand::ListProcesses),
            "taskkill" => Some(ShellCommand::KillProcess(args.to_vec())),
            "cls" => Some(ShellCommand::ClearScreen),
            "ver" => Some(ShellCommand::Version),
            "vol" => Some(ShellCommand::Volume(args.first().cloned())),
            "cd" if mode == ShellDialect::MsDos => Some(ShellCommand::ChangeDir(args.first().cloned())),
            _ => None,
        };
        if let Some(c) = cmd {
            return Ok((ShellDialect::MsDos, c));
        }
    }

    if allow_posix {
        let cmd = match lower.as_str() {
            "ls" => Some(ShellCommand::ListDir(args.to_vec())),
            "cd" => Some(ShellCommand::ChangeDir(args.first().cloned())),
            "pwd" => Some(ShellCommand::PrintWorkingDir),
            "cp" => {
                let (src, dst) = require_pair(args)?;
                Some(ShellCommand::Copy { src, dst })
            }
            "mv" => {
                let (src, dst) = require_pair(args)?;
                Some(ShellCommand::Move { src, dst })
            }
            "rm" => Some(ShellCommand::Remove(args.to_vec())),
            "mkdir" => Some(ShellCommand::MakeDir(args.to_vec())),
            "cat" => Some(ShellCommand::ReadFile(args.to_vec())),
            "grep" => {
                let pat = args.first().ok_or(ShellError::MissingArgument)?.clone();
                Some(ShellCommand::SearchText { pattern: pat, targets: args[1..].to_vec() })
            }
            "ps" => Some(ShellCommand::ListProcesses),
            "kill" => Some(ShellCommand::KillProcess(args.to_vec())),
            "df" => Some(ShellCommand::DiskUsage(args.to_vec())),
            "clear" => Some(ShellCommand::ClearScreen),
            "hk" => Some(ShellCommand::PackageManager(args.to_vec())),
            "mc" => Some(ShellCommand::FileManager(args.to_vec())),
            _ => None,
        };
        if let Some(c) = cmd {
            return Ok((ShellDialect::LinuxPosix, c));
        }
    }

    Ok((
        mode,
        ShellCommand::External { program: String::from(head), args: args.to_vec() },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn normalizes_linux_powershell_and_msdos_dialects() {
        let sh = UnifiedShell::new(ShellDialect::Auto, 16);

        let lx = sh.parse("ls /home").unwrap();
        assert_eq!(lx.dialect, ShellDialect::LinuxPosix);
        assert_eq!(lx.stages[0].command, ShellCommand::ListDir(vec![String::from("/home")]));
        assert_eq!(sh.parse("hk list").unwrap().stages[0].command, ShellCommand::PackageManager(vec![String::from("list")]));
        assert_eq!(sh.parse("mc /tmp").unwrap().stages[0].command, ShellCommand::FileManager(vec![String::from("/tmp")]));

        let ps = sh.parse("Get-ChildItem C:/Users").unwrap();
        assert_eq!(ps.dialect, ShellDialect::PowerShell);
        assert_eq!(ps.stages[0].command, ShellCommand::ListDir(vec![String::from("C:/Users")]));
        assert_eq!(sh.parse("Clear-Host").unwrap().stages[0].command, ShellCommand::ClearScreen);

        let dos = sh.parse("DIR C:\\Windows").unwrap();
        assert_eq!(dos.dialect, ShellDialect::MsDos);
        assert_eq!(dos.stages[0].command, ShellCommand::ListDir(vec![String::from("C:\\Windows")]));
        assert_eq!(sh.parse("ver").unwrap().stages[0].command, ShellCommand::Version);
        assert_eq!(sh.parse("vol C:").unwrap().stages[0].command, ShellCommand::Volume(Some(String::from("C:"))));
    }

    #[test]
    fn supports_pipes_redirection_env_expansion_and_bounded_history() {
        let mut sh = UnifiedShell::new(ShellDialect::Auto, 2);
        sh.set_env("HOME", "/home/marco");
        sh.set_env("OUT", "result.log");

        let parsed = sh
            .parse_and_record("cat $HOME/app.log | Select-String ERROR >> %OUT%")
            .unwrap();
        assert_eq!(parsed.stages.len(), 2);
        assert_eq!(
            parsed.stages[0].command,
            ShellCommand::ReadFile(vec![String::from("/home/marco/app.log")])
        );
        assert_eq!(
            parsed.stages[1].command,
            ShellCommand::SearchText { pattern: String::from("ERROR"), targets: vec![] }
        );
        assert_eq!(
            parsed.stages[1].redirect,
            Some(Redirect { mode: RedirectMode::Append, target: String::from("result.log") })
        );

        let _ = sh.parse_and_record("pwd > pwd.txt").unwrap();
        let _ = sh.parse_and_record("cls").unwrap();
        assert_eq!(sh.history(), &[String::from("pwd > pwd.txt"), String::from("cls")]);
    }
}
