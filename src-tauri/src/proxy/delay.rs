use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Condvar, Mutex,
    },
    time::Duration,
};

use uuid::Uuid;

use crate::{
    core::adapter::{MihomoAdapter, RuntimeCoreAdapter},
    error::AppError,
    profile::ProfileId,
    proxy::DelayResult,
};

pub(crate) const DELAY_CONCURRENCY_LIMIT: usize = 8;
const DELAY_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug)]
struct DelayJobHandle {
    profile_id: ProfileId,
    cancellation: Arc<AtomicBool>,
}

#[derive(Debug)]
pub(crate) struct DelayJobRegistry {
    jobs: HashMap<Uuid, DelayJobHandle>,
    active_by_profile: HashMap<ProfileId, Uuid>,
    gate: Arc<ConcurrencyGate>,
}

impl Default for DelayJobRegistry {
    fn default() -> Self {
        Self {
            jobs: HashMap::new(),
            active_by_profile: HashMap::new(),
            gate: Arc::new(ConcurrencyGate::default()),
        }
    }
}

impl DelayJobRegistry {
    pub(crate) fn begin(
        &mut self,
        profile_id: ProfileId,
    ) -> (Uuid, Arc<AtomicBool>, Arc<ConcurrencyGate>) {
        self.cancel_profile(profile_id);
        let id = Uuid::new_v4();
        let cancellation = Arc::new(AtomicBool::new(false));
        self.jobs.insert(
            id,
            DelayJobHandle {
                profile_id,
                cancellation: Arc::clone(&cancellation),
            },
        );
        self.active_by_profile.insert(profile_id, id);
        (id, cancellation, Arc::clone(&self.gate))
    }

    pub(crate) fn cancel(&self, id: Uuid) -> Result<(), AppError> {
        let job = self.jobs.get(&id).ok_or(AppError::DelayJobNotFound)?;
        job.cancellation.store(true, Ordering::Release);
        Ok(())
    }

    pub(crate) fn cancel_profile(&mut self, profile_id: ProfileId) {
        if let Some(id) = self.active_by_profile.get(&profile_id) {
            if let Some(job) = self.jobs.get(id) {
                job.cancellation.store(true, Ordering::Release);
            }
        }
    }

    pub(crate) fn cancel_all(&mut self) {
        for job in self.jobs.values() {
            job.cancellation.store(true, Ordering::Release);
        }
    }

    pub(crate) fn gate(&self) -> Arc<ConcurrencyGate> {
        Arc::clone(&self.gate)
    }

    pub(crate) fn finish(&mut self, id: Uuid) {
        if let Some(job) = self.jobs.remove(&id) {
            if self.active_by_profile.get(&job.profile_id) == Some(&id) {
                self.active_by_profile.remove(&job.profile_id);
            }
        }
    }

    #[cfg(test)]
    fn active_jobs(&self) -> usize {
        self.jobs.len()
    }
}

#[derive(Debug, Default)]
pub(crate) struct ConcurrencyGate {
    active: Mutex<usize>,
    changed: Condvar,
}

impl ConcurrencyGate {
    fn acquire(self: &Arc<Self>, cancellation: &AtomicBool) -> Option<ConcurrencyPermit> {
        let mut active = self.active.lock().ok()?;
        while *active >= DELAY_CONCURRENCY_LIMIT {
            if cancellation.load(Ordering::Acquire) {
                return None;
            }
            active = self
                .changed
                .wait_timeout(active, Duration::from_millis(25))
                .ok()?
                .0;
        }
        if cancellation.load(Ordering::Acquire) {
            return None;
        }
        *active += 1;
        Some(ConcurrencyPermit {
            gate: Arc::clone(self),
        })
    }

    pub(crate) fn test_delay<T: DelayTester>(
        self: &Arc<Self>,
        tester: &T,
        node: &str,
    ) -> Result<DelayResult, AppError> {
        let cancellation = AtomicBool::new(false);
        let _permit = self
            .acquire(&cancellation)
            .ok_or(AppError::DelayTestTimeout)?;
        tester.test_delay(node)
    }
}

struct ConcurrencyPermit {
    gate: Arc<ConcurrencyGate>,
}

impl Drop for ConcurrencyPermit {
    fn drop(&mut self) {
        if let Ok(mut active) = self.gate.active.lock() {
            *active = active.saturating_sub(1);
            self.gate.changed.notify_one();
        }
    }
}

pub(crate) trait DelayTester: Sync {
    fn test_delay(&self, node: &str) -> Result<DelayResult, AppError>;
}

impl DelayTester for MihomoAdapter {
    fn test_delay(&self, node: &str) -> Result<DelayResult, AppError> {
        self.delay_test(node, DELAY_TIMEOUT)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ExecutionSummary {
    pub(crate) started: usize,
    pub(crate) completed: usize,
    pub(crate) cancelled: bool,
}

pub(crate) fn execute_bounded<T, F>(
    targets: Vec<String>,
    tester: &T,
    cancellation: &AtomicBool,
    gate: &Arc<ConcurrencyGate>,
    on_result: F,
) -> ExecutionSummary
where
    T: DelayTester,
    F: Fn(String, Result<DelayResult, AppError>) + Sync,
{
    let queue = Mutex::new(VecDeque::from(targets));
    let started = AtomicUsize::new(0);
    let completed = AtomicUsize::new(0);
    let worker_count = queue
        .lock()
        .map(|queue| queue.len().min(DELAY_CONCURRENCY_LIMIT))
        .unwrap_or_default();

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| loop {
                if cancellation.load(Ordering::Acquire) {
                    break;
                }
                let target = {
                    let Ok(mut queue) = queue.lock() else { break };
                    if cancellation.load(Ordering::Acquire) {
                        break;
                    }
                    queue.pop_front()
                };
                let Some(target) = target else { break };
                let Some(_permit) = gate.acquire(cancellation) else {
                    break;
                };
                started.fetch_add(1, Ordering::AcqRel);
                let result = tester.test_delay(&target);
                completed.fetch_add(1, Ordering::AcqRel);
                on_result(target, result);
            });
        }
    });

    ExecutionSummary {
        started: started.load(Ordering::Acquire),
        completed: completed.load(Ordering::Acquire),
        cancelled: cancellation.load(Ordering::Acquire),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        execute_bounded, ConcurrencyGate, DelayJobRegistry, DelayTester, DELAY_CONCURRENCY_LIMIT,
    };
    use crate::{error::AppError, profile::ProfileId, proxy::DelayResult};
    use std::{
        sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering},
            Arc,
        },
        thread,
        time::Duration,
    };

    struct TrackingTester {
        active: AtomicUsize,
        maximum: AtomicUsize,
    }

    impl DelayTester for TrackingTester {
        fn test_delay(&self, _node: &str) -> Result<DelayResult, AppError> {
            let active = self.active.fetch_add(1, Ordering::AcqRel) + 1;
            self.maximum.fetch_max(active, Ordering::AcqRel);
            thread::sleep(Duration::from_millis(5));
            self.active.fetch_sub(1, Ordering::AcqRel);
            Ok(DelayResult { delay_ms: 10 })
        }
    }

    #[test]
    fn bounded_executor_never_exceeds_eight_workers() {
        let tester = TrackingTester {
            active: AtomicUsize::new(0),
            maximum: AtomicUsize::new(0),
        };
        let cancellation = AtomicBool::new(false);
        let gate = Arc::new(ConcurrencyGate::default());
        let targets = (0..100).map(|index| format!("Node {index}")).collect();
        let summary = execute_bounded(targets, &tester, &cancellation, &gate, |_, _| {});

        assert_eq!(summary.started, 100);
        assert_eq!(summary.completed, 100);
        assert!(tester.maximum.load(Ordering::Acquire) <= DELAY_CONCURRENCY_LIMIT);
    }

    #[test]
    fn overlapping_jobs_share_the_global_eight_request_limit() {
        let tester = TrackingTester {
            active: AtomicUsize::new(0),
            maximum: AtomicUsize::new(0),
        };
        let gate = Arc::new(ConcurrencyGate::default());
        let first_cancel = AtomicBool::new(false);
        let second_cancel = AtomicBool::new(false);
        thread::scope(|scope| {
            scope.spawn(|| {
                execute_bounded(
                    (0..50).map(|index| format!("First {index}")).collect(),
                    &tester,
                    &first_cancel,
                    &gate,
                    |_, _| {},
                )
            });
            scope.spawn(|| {
                execute_bounded(
                    (0..50).map(|index| format!("Second {index}")).collect(),
                    &tester,
                    &second_cancel,
                    &gate,
                    |_, _| {},
                )
            });
        });

        assert!(tester.maximum.load(Ordering::Acquire) <= DELAY_CONCURRENCY_LIMIT);
    }

    #[test]
    fn cancellation_prevents_new_requests_and_registry_is_cleaned() {
        let tester = TrackingTester {
            active: AtomicUsize::new(0),
            maximum: AtomicUsize::new(0),
        };
        let cancellation = Arc::new(AtomicBool::new(false));
        let gate = Arc::new(ConcurrencyGate::default());
        let completed = AtomicUsize::new(0);
        let targets = (0..100).map(|index| format!("Node {index}")).collect();
        let summary = execute_bounded(targets, &tester, &cancellation, &gate, |_, _| {
            if completed.fetch_add(1, Ordering::AcqRel) + 1 == 3 {
                cancellation.store(true, Ordering::Release);
            }
        });
        assert!(summary.cancelled);
        assert!(summary.started < 100);

        let profile = ProfileId::new();
        let mut registry = DelayJobRegistry::default();
        let (first, first_cancel, _) = registry.begin(profile);
        let (second, _, _) = registry.begin(profile);
        assert!(first_cancel.load(Ordering::Acquire));
        registry.finish(first);
        assert_eq!(registry.active_jobs(), 1);
        registry.finish(second);
        assert_eq!(registry.active_jobs(), 0);
    }
}
