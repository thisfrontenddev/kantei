//! Starting the app when the user signs in to Windows.
//!
//! Capturing needs administrator rights, and a program started from the
//! usual "run at sign-in" places would have to ask for them with a prompt
//! every time. A scheduled task marked "run with highest privileges" starts
//! the app elevated without one. The app creates and removes that task
//! itself, with Windows' own `schtasks.exe`; creating or removing it needs
//! administrator rights, reading it does not.
//!
//! The task starts the executable that was running when the switch was
//! turned on. If the app is moved afterwards, [`status`] reports that the
//! task points elsewhere and the switch has to be turned on again.

use std::path::Path;

use serde::Serialize;

/// Name of the scheduled task, as shown in Windows' Task Scheduler.
pub const TASK_NAME: &str = "NTE Companion";

/// Passed by the task: start without showing the window.
pub const BACKGROUND_FLAG: &str = "--background";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutostartStatus {
    /// Starting with the system is implemented for this operating system.
    pub supported: bool,
    /// The task exists.
    pub enabled: bool,
    /// The task starts this very executable.
    pub points_here: bool,
    /// What the task starts, when that is another program.
    pub command: Option<String>,
}

impl AutostartStatus {
    fn off(supported: bool) -> Self {
        Self {
            supported,
            enabled: false,
            points_here: false,
            command: None,
        }
    }
}

/// The task definition. Task Scheduler's defaults would stop the app after
/// three days and refuse to start it on battery power; both are switched off.
fn task_xml(executable: &str, user_sid: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Starts NTE Companion in the background at sign-in, so it can record the game's network traffic. Created by the app; turn it off in the app's Settings.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{sid}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{command}</Command>
      <Arguments>{flag}</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        sid = xml_escape(user_sid),
        command = xml_escape(executable),
        flag = BACKGROUND_FLAG,
    )
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn xml_unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// The program a task definition starts.
fn command_in(xml: &str) -> Option<String> {
    let start = xml.find("<Command>")? + "<Command>".len();
    let end = start + xml[start..].find("</Command>")?;
    Some(xml_unescape(xml[start..end].trim()))
}

/// Text printed by a Windows tool: UTF-16 when it looks like it, else UTF-8
/// with anything else replaced.
fn decode(bytes: &[u8]) -> String {
    let utf16 = bytes.starts_with(&[0xff, 0xfe])
        || (bytes.len() >= 4 && bytes[1] == 0 && bytes[3] == 0 && bytes[0] != 0);
    if utf16 {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
            .trim_start_matches('\u{feff}')
            .to_owned()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// Paths compare without regard to case or slash direction on Windows.
fn same_path(a: &str, b: &Path) -> bool {
    let normal = |text: &str| text.trim_matches('"').replace('/', "\\").to_lowercase();
    normal(a) == normal(&b.to_string_lossy())
}

/// The security identifier in `whoami /user /fo csv /nh` output:
/// `"machine\name","S-1-5-21-..."`.
fn sid_in(whoami: &str) -> Option<String> {
    let sid = whoami.trim().rsplit(',').next()?.trim().trim_matches('"');
    sid.starts_with("S-1-").then(|| sid.to_owned())
}

#[cfg(windows)]
mod windows {
    use std::io;
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::{Command, Output};

    use super::*;

    /// Keeps the helper tools from flashing a console window.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// A tool from Windows' own folder, by full path: an elevated process
    /// must not pick up a look-alike from the search path.
    fn system_tool(name: &str) -> Command {
        let root =
            std::env::var_os("SystemRoot").map_or_else(|| "C:\\Windows".into(), PathBuf::from);
        let mut command = Command::new(root.join("System32").join(name));
        command.creation_flags(CREATE_NO_WINDOW);
        command
    }

    fn failure(what: &str, output: &Output) -> String {
        let said = decode(&output.stderr);
        let said = said.trim();
        if said.is_empty() {
            format!("{what} failed ({})", output.status)
        } else {
            format!("{what} failed: {said}")
        }
    }

    pub fn status() -> AutostartStatus {
        let output = system_tool("schtasks.exe")
            .args(["/Query", "/TN", TASK_NAME, "/XML", "ONE"])
            .output();
        let Ok(output) = output else {
            return AutostartStatus::off(true);
        };
        if !output.status.success() {
            return AutostartStatus::off(true);
        }
        let command = command_in(&decode(&output.stdout));
        let points_here = match (&command, std::env::current_exe()) {
            (Some(command), Ok(here)) => same_path(command, &here),
            _ => false,
        };
        AutostartStatus {
            supported: true,
            enabled: true,
            points_here,
            command: command.filter(|_| !points_here),
        }
    }

    fn current_user_sid() -> Result<String, String> {
        let output = system_tool("whoami.exe")
            .args(["/user", "/fo", "csv", "/nh"])
            .output()
            .map_err(|e| format!("could not run whoami: {e}"))?;
        if !output.status.success() {
            return Err(failure("whoami", &output));
        }
        sid_in(&decode(&output.stdout))
            .ok_or_else(|| "could not read the current user from whoami".to_owned())
    }

    pub fn enable() -> Result<(), String> {
        let executable = std::env::current_exe().map_err(|e| e.to_string())?;
        let xml = task_xml(&executable.to_string_lossy(), &current_user_sid()?);
        // schtasks reads the definition as UTF-16 with a byte-order mark.
        let mut bytes = vec![0xff, 0xfe];
        bytes.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
        let file =
            std::env::temp_dir().join(format!("nte-companion-task-{}.xml", std::process::id()));
        std::fs::write(&file, bytes).map_err(|e: io::Error| e.to_string())?;
        let output = system_tool("schtasks.exe")
            .args(["/Create", "/TN", TASK_NAME, "/F", "/XML"])
            .arg(&file)
            .output();
        let _ = std::fs::remove_file(&file);
        let output = output.map_err(|e| format!("could not run schtasks: {e}"))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(failure("creating the startup task", &output))
        }
    }

    pub fn disable() -> Result<(), String> {
        let output = system_tool("schtasks.exe")
            .args(["/Delete", "/TN", TASK_NAME, "/F"])
            .output()
            .map_err(|e| format!("could not run schtasks: {e}"))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(failure("removing the startup task", &output))
        }
    }
}

/// Whether the startup task exists and what it starts. Runs `schtasks`, so
/// callers should not ask many times a second.
pub fn status() -> AutostartStatus {
    #[cfg(windows)]
    {
        windows::status()
    }
    #[cfg(not(windows))]
    {
        AutostartStatus::off(false)
    }
}

/// Create the startup task (or point it at this executable), or remove it.
/// Needs administrator rights.
pub fn set(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        if enabled {
            windows::enable()
        } else {
            windows::disable()
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err("starting with the system is only implemented on Windows".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_task_starts_the_executable_in_the_background_with_full_rights() {
        let xml = task_xml(r"C:\Tools\R&D\nte-companion.exe", "S-1-5-21-1-2-3-1001");
        assert_eq!(
            command_in(&xml).as_deref(),
            Some(r"C:\Tools\R&D\nte-companion.exe")
        );
        assert!(xml.contains(r"<Command>C:\Tools\R&amp;D\nte-companion.exe</Command>"));
        assert!(xml.contains("<Arguments>--background</Arguments>"));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("<UserId>S-1-5-21-1-2-3-1001</UserId>"));
        // Not stopped after three days, and started on battery power too.
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
    }

    #[test]
    fn reads_tool_output_in_either_encoding() {
        let text = "<Command>C:\\a.exe</Command>";
        assert_eq!(decode(text.as_bytes()), text);
        let mut wide = vec![0xff, 0xfe];
        wide.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(decode(&wide), text);
        assert_eq!(decode(&wide[2..]), text);
        assert_eq!(command_in("<Task></Task>"), None);
    }

    #[test]
    fn compares_paths_the_way_windows_does() {
        let here = Path::new(r"C:\Apps\NTE Companion\nte-companion.exe");
        assert!(same_path(
            r#""c:\apps\NTE companion/nte-companion.exe""#,
            here
        ));
        assert!(!same_path(r"C:\Other\nte-companion.exe", here));
    }

    #[test]
    fn finds_the_user_id_in_whoami_output() {
        assert_eq!(
            sid_in("\"desktop\\someone\",\"S-1-5-21-11-22-33-1001\"\r\n").as_deref(),
            Some("S-1-5-21-11-22-33-1001")
        );
        assert_eq!(sid_in("ERROR: something"), None);
    }

    #[test]
    fn reports_the_real_state_without_failing() {
        let status = status();
        assert_eq!(status.supported, cfg!(windows));
        assert!(status.enabled || !status.points_here);
    }
}
