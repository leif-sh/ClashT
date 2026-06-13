use std::{ffi::c_void, mem::size_of, ptr};

use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        },
        Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE},
    },
};

use crate::error::AppError;

pub struct ProcessJob {
    handle: HANDLE,
}

// Windows kernel handles may be transferred between threads. This wrapper owns the
// handle exclusively and only closes it once during Drop.
unsafe impl Send for ProcessJob {}

impl ProcessJob {
    pub fn attach(pid: u32) -> Result<Self, AppError> {
        let handle = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        if handle.is_null() {
            return Err(AppError::CoreLaunchFailed);
        }

        let job = Self { handle };
        job.enable_kill_on_close()?;
        job.assign(pid)?;
        Ok(job)
    }

    fn enable_kill_on_close(&self) -> Result<(), AppError> {
        let mut information: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        information.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

        let result = unsafe {
            SetInformationJobObject(
                self.handle,
                JobObjectExtendedLimitInformation,
                (&information as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast::<c_void>(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if result == 0 {
            Err(AppError::CoreLaunchFailed)
        } else {
            Ok(())
        }
    }

    fn assign(&self, pid: u32) -> Result<(), AppError> {
        let process = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) };
        if process.is_null() {
            return Err(AppError::CoreLaunchFailed);
        }

        let result = unsafe { AssignProcessToJobObject(self.handle, process) };
        unsafe {
            CloseHandle(process);
        }
        if result == 0 {
            Err(AppError::CoreLaunchFailed)
        } else {
            Ok(())
        }
    }
}

impl Drop for ProcessJob {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ProcessJob;
    use std::{
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    #[test]
    fn closing_job_terminates_assigned_process() {
        let mut child = Command::new("cmd.exe")
            .args(["/C", "ping 127.0.0.1 -n 30 > NUL"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let job = ProcessJob::attach(child.id()).unwrap();

        drop(job);

        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "assigned process survived after the job handle closed"
            );
            thread::sleep(Duration::from_millis(50));
        }
    }
}
