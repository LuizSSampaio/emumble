use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::core::PCWSTR;

use crate::updater::UpdateError;
use crate::updater::install::APPLY_UPDATE_FLAG;

pub(super) fn run_elevated_helper(staged: &Path, target: &Path) -> Result<(), UpdateError> {
    let executable = std::env::current_exe()
        .map_err(|e| UpdateError::Io(format!("locate update helper: {e}")))?;
    let parameters = helper_parameters(staged, target)?;
    let verb = wide_string(OsStr::new("runas"))?;
    let file = wide_string(executable.as_os_str())?;

    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: 0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| {
        UpdateError::Io(format!(
            "request administrator approval to install update: {e}"
        ))
    })?;

    let process = ProcessHandle(info.hProcess);
    if process.0.is_invalid() {
        return Err(UpdateError::Io(
            "elevated update helper did not start".to_owned(),
        ));
    }
    let wait = unsafe { WaitForSingleObject(process.0, u32::MAX) };
    if wait != WAIT_OBJECT_0 {
        return Err(UpdateError::Io(format!(
            "elevated update helper did not finish: wait returned {}",
            wait.0
        )));
    }
    let mut code = 0u32;
    unsafe { GetExitCodeProcess(process.0, &mut code) }
        .map_err(|e| UpdateError::Io(format!("read elevated update helper exit code: {e}")))?;
    if code != 0 {
        return Err(UpdateError::Io(format!(
            "elevated update helper failed with exit code {code}"
        )));
    }
    Ok(())
}

struct ProcessHandle(HANDLE);

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

fn helper_parameters(staged: &Path, target: &Path) -> Result<Vec<u16>, UpdateError> {
    let mut parameters: Vec<u16> = APPLY_UPDATE_FLAG.encode_utf16().collect();
    parameters.push(' ' as u16);
    parameters.extend(quoted_wide(staged.as_os_str())?);
    parameters.push(' ' as u16);
    parameters.extend(quoted_wide(target.as_os_str())?);
    parameters.push(0);
    Ok(parameters)
}

fn quoted_wide(value: &OsStr) -> Result<Vec<u16>, UpdateError> {
    let mut wide = vec!['"' as u16];
    let inner = wide_string(value)?;
    wide.extend_from_slice(&inner[..inner.len() - 1]);
    wide.push('"' as u16);
    Ok(wide)
}

fn wide_string(value: &OsStr) -> Result<Vec<u16>, UpdateError> {
    let mut wide: Vec<u16> = value.encode_wide().collect();
    if wide.contains(&0) {
        return Err(UpdateError::Io(
            "update helper path contains a NUL character".to_owned(),
        ));
    }
    wide.push(0);
    Ok(wide)
}
