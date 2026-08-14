use std::time::{Duration, Instant};

use chrono::Utc;

use crate::error::AppError;

use super::ApplicationResourceSnapshotDto;

#[derive(Clone, Copy)]
struct ResourceReading {
    process_time_100ns: u64,
    observed_at: Instant,
}

pub struct ApplicationResourceMonitor {
    previous: Option<ResourceReading>,
    logical_processors: u32,
}

impl Default for ApplicationResourceMonitor {
    fn default() -> Self {
        Self {
            previous: None,
            logical_processors: std::thread::available_parallelism()
                .map_or(1, |count| count.get() as u32),
        }
    }
}

impl ApplicationResourceMonitor {
    pub fn sample(&mut self) -> Result<ApplicationResourceSnapshotDto, AppError> {
        let (process_time_100ns, memory_bytes, total_memory_bytes) = read_process_counters()?;
        let current = ResourceReading {
            process_time_100ns,
            observed_at: Instant::now(),
        };
        let cpu_percent = self
            .previous
            .and_then(|previous| calculate_cpu_percent(previous, current, self.logical_processors));
        self.previous = Some(current);

        Ok(ApplicationResourceSnapshotDto {
            observed_at: Utc::now(),
            cpu_percent,
            memory_bytes,
            total_memory_bytes,
        })
    }
}

fn calculate_cpu_percent(
    previous: ResourceReading,
    current: ResourceReading,
    logical_processors: u32,
) -> Option<f64> {
    let elapsed = current
        .observed_at
        .checked_duration_since(previous.observed_at)?;
    calculate_cpu_percent_from_deltas(
        current
            .process_time_100ns
            .checked_sub(previous.process_time_100ns)?,
        elapsed,
        logical_processors,
    )
}

fn calculate_cpu_percent_from_deltas(
    process_delta_100ns: u64,
    elapsed: Duration,
    logical_processors: u32,
) -> Option<f64> {
    if elapsed.is_zero() || logical_processors == 0 {
        return None;
    }
    let process_seconds = process_delta_100ns as f64 / 10_000_000.0;
    Some(
        (process_seconds / elapsed.as_secs_f64() / f64::from(logical_processors) * 100.0)
            .clamp(0.0, 100.0),
    )
}

#[cfg(windows)]
fn read_process_counters() -> Result<(u64, u64, u64), AppError> {
    use std::mem::{size_of, zeroed};

    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::{
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::{GetCurrentProcess, GetProcessTimes},
        },
    };

    let mut creation: FILETIME = unsafe { zeroed() };
    let mut exit: FILETIME = unsafe { zeroed() };
    let mut kernel: FILETIME = unsafe { zeroed() };
    let mut user: FILETIME = unsafe { zeroed() };
    let mut memory: PROCESS_MEMORY_COUNTERS = unsafe { zeroed() };
    memory.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let mut system_memory: MEMORYSTATUSEX = unsafe { zeroed() };
    system_memory.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    let process = unsafe { GetCurrentProcess() };

    // SAFETY: GetCurrentProcess returns a valid pseudo-handle for this process, and all
    // output pointers refer to initialized, correctly sized structures for the call.
    let times_ok =
        unsafe { GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user) };
    // SAFETY: The pseudo-handle is valid and memory.cb describes the writable structure.
    let memory_ok = unsafe {
        GetProcessMemoryInfo(
            process,
            &mut memory,
            size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
    };
    // SAFETY: system_memory has the required length and points to writable storage.
    let system_memory_ok = unsafe { GlobalMemoryStatusEx(&mut system_memory) };
    if times_ok == 0 || memory_ok == 0 || system_memory_ok == 0 {
        return Err(AppError::ApplicationResourceReadFailed);
    }

    let filetime_to_u64 =
        |value: FILETIME| (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime);
    Ok((
        filetime_to_u64(kernel).saturating_add(filetime_to_u64(user)),
        memory.WorkingSetSize as u64,
        system_memory.ullTotalPhys,
    ))
}

#[cfg(not(windows))]
fn read_process_counters() -> Result<(u64, u64, u64), AppError> {
    Err(AppError::ApplicationResourceReadFailed)
}

#[cfg(test)]
mod tests {
    use super::calculate_cpu_percent_from_deltas;
    use std::time::Duration;

    #[test]
    fn calculates_cpu_share_across_logical_processors() {
        let percent = calculate_cpu_percent_from_deltas(20_000_000, Duration::from_secs(2), 4);
        assert_eq!(percent, Some(25.0));
    }

    #[test]
    fn rejects_zero_elapsed_time_and_clamps_invalid_spikes() {
        assert_eq!(
            calculate_cpu_percent_from_deltas(10, Duration::ZERO, 4),
            None
        );
        assert_eq!(
            calculate_cpu_percent_from_deltas(100_000_000, Duration::from_secs(1), 1),
            Some(100.0)
        );
    }
}
