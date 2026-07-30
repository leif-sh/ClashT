use std::{
    collections::BTreeSet,
    net::IpAddr,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_NOT_FOUND, NO_ERROR},
    NetworkManagement::{
        IpHelper::{
            ConvertInterfaceLuidToGuid, DeleteIpForwardEntry2, FreeMibTable, GetAdaptersAddresses,
            GetIpForwardTable2, InitializeIpForwardEntry, GAA_FLAG_SKIP_ANYCAST,
            GAA_FLAG_SKIP_MULTICAST, GAA_FLAG_SKIP_UNICAST, IP_ADAPTER_ADDRESSES_LH,
            MIB_IPFORWARD_ROW2, MIB_IPFORWARD_TABLE2,
        },
        Ndis::NET_LUID_LH,
    },
    Networking::WinSock::{
        AF_INET, AF_INET6, AF_UNSPEC, IN6_ADDR, IN6_ADDR_0, IN_ADDR, IN_ADDR_0, IN_ADDR_0_0,
        SOCKADDR_IN, SOCKADDR_IN6, SOCKADDR_INET,
    },
};

pub const MAX_MANAGED_NETWORK_OBJECTS: usize = 256;
pub const NETWORK_CHANGE_DEBOUNCE: Duration = Duration::from_secs(2);
pub const RECOVERY_RETRY_DELAYS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(10),
];

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "type",
    content = "identity",
    rename_all = "snake_case"
)]
pub enum NetworkObjectId {
    Adapter {
        interface_luid: u64,
        interface_guid: Uuid,
    },
    Route {
        interface_luid: u64,
        destination: IpAddr,
        prefix_length: u8,
        next_hop: IpAddr,
        metric: u32,
    },
    DnsServer {
        interface_luid: u64,
        server: IpAddr,
    },
    FirewallRule {
        rule_id: Uuid,
    },
}

#[derive(Debug, Eq, Error, PartialEq)]
pub enum NetworkInventoryError {
    #[error("managed network object identity is invalid")]
    InvalidIdentity,
    #[error("managed network object inventory exceeds its fixed limit")]
    TooManyObjects,
}

#[cfg(windows)]
#[derive(Debug, Eq, Error, PartialEq)]
pub enum WindowsRouteError {
    #[error("Windows route operation {operation} failed with code {code}")]
    Windows { operation: &'static str, code: u32 },
    #[error("Windows returned an unsupported route address family")]
    UnsupportedAddressFamily,
    #[error("managed network objects remain after the privileged core stopped")]
    ManagedObjectsRemain,
    #[error(transparent)]
    Inventory(#[from] NetworkInventoryError),
}

#[cfg(windows)]
struct MibTable(*mut MIB_IPFORWARD_TABLE2);

#[cfg(windows)]
impl Drop for MibTable {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: GetIpForwardTable2 allocated this table and ownership stays in this guard.
            unsafe { FreeMibTable(self.0.cast()) };
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NetworkRecoveryPhase {
    #[default]
    Idle,
    Debouncing,
    WaitingRetry,
    RecoveryRequired,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct NetworkRecoveryStatus {
    pub phase: NetworkRecoveryPhase,
    pub attempts: u8,
}

#[derive(Debug, Eq, Error, PartialEq)]
pub enum NetworkRecoveryError {
    #[error("network recovery backend operation failed")]
    Backend,
}

pub trait NetworkRecoveryBackend {
    fn health_check(&mut self) -> Result<bool, NetworkRecoveryError>;
    fn record_recovery_attempt(&mut self, attempts: u8) -> Result<(), NetworkRecoveryError>;
    fn restart_and_check(&mut self) -> Result<bool, NetworkRecoveryError>;
    fn stop_core(&mut self) -> Result<(), NetworkRecoveryError>;
    fn cleanup_managed_objects(&mut self) -> Result<(), NetworkRecoveryError>;
}

#[derive(Default)]
pub struct NetworkRecoveryController {
    status: NetworkRecoveryStatus,
    next_action_at: Option<Instant>,
}

impl NetworkRecoveryController {
    pub fn status(&self) -> NetworkRecoveryStatus {
        self.status
    }

    pub fn next_action_at(&self) -> Option<Instant> {
        self.next_action_at
    }

    pub fn notify_network_change(&mut self, now: Instant) -> NetworkRecoveryStatus {
        if matches!(
            self.status.phase,
            NetworkRecoveryPhase::Idle | NetworkRecoveryPhase::Debouncing
        ) {
            self.status = NetworkRecoveryStatus {
                phase: NetworkRecoveryPhase::Debouncing,
                attempts: 0,
            };
            self.next_action_at = Some(now + NETWORK_CHANGE_DEBOUNCE);
        }
        self.status()
    }

    pub fn tick(
        &mut self,
        now: Instant,
        backend: &mut impl NetworkRecoveryBackend,
    ) -> Result<NetworkRecoveryStatus, NetworkRecoveryError> {
        if self.next_action_at.is_some_and(|due| now < due) {
            return Ok(self.status());
        }
        match self.status.phase {
            NetworkRecoveryPhase::Idle | NetworkRecoveryPhase::RecoveryRequired => {
                Ok(self.status())
            }
            NetworkRecoveryPhase::Debouncing => {
                if backend.health_check().unwrap_or(false) {
                    self.reset();
                } else {
                    self.status.phase = NetworkRecoveryPhase::WaitingRetry;
                    self.next_action_at = Some(now + RECOVERY_RETRY_DELAYS[0]);
                }
                Ok(self.status())
            }
            NetworkRecoveryPhase::WaitingRetry => self.attempt_recovery(now, backend),
        }
    }

    pub fn repair(
        &mut self,
        backend: &mut impl NetworkRecoveryBackend,
    ) -> Result<NetworkRecoveryStatus, NetworkRecoveryError> {
        if self.status.phase != NetworkRecoveryPhase::RecoveryRequired {
            return Ok(self.status());
        }
        backend.stop_core()?;
        backend.cleanup_managed_objects()?;
        self.reset();
        Ok(self.status())
    }

    fn attempt_recovery(
        &mut self,
        now: Instant,
        backend: &mut impl NetworkRecoveryBackend,
    ) -> Result<NetworkRecoveryStatus, NetworkRecoveryError> {
        let attempts = self.status.attempts.saturating_add(1);
        if let Err(error) = backend.record_recovery_attempt(attempts) {
            self.require_recovery();
            return Err(error);
        }
        self.status.attempts = attempts;
        if backend.restart_and_check().unwrap_or(false) {
            self.reset();
            return Ok(self.status());
        }
        if usize::from(attempts) < RECOVERY_RETRY_DELAYS.len() {
            self.next_action_at = Some(now + RECOVERY_RETRY_DELAYS[usize::from(attempts)]);
            return Ok(self.status());
        }

        self.require_recovery();
        backend.stop_core()?;
        backend.cleanup_managed_objects()?;
        Ok(self.status())
    }

    fn require_recovery(&mut self) {
        self.status.phase = NetworkRecoveryPhase::RecoveryRequired;
        self.next_action_at = None;
    }

    fn reset(&mut self) {
        self.status = NetworkRecoveryStatus::default();
        self.next_action_at = None;
    }
}

pub fn validate_inventory(
    objects: &BTreeSet<NetworkObjectId>,
) -> Result<(), NetworkInventoryError> {
    if objects.len() > MAX_MANAGED_NETWORK_OBJECTS {
        return Err(NetworkInventoryError::TooManyObjects);
    }
    for object in objects {
        match object {
            NetworkObjectId::Adapter { interface_luid, .. }
            | NetworkObjectId::DnsServer { interface_luid, .. }
                if *interface_luid == 0 =>
            {
                return Err(NetworkInventoryError::InvalidIdentity);
            }
            NetworkObjectId::Route {
                interface_luid,
                destination,
                prefix_length,
                next_hop,
                ..
            } if *interface_luid == 0
                || destination.is_ipv4() != next_hop.is_ipv4()
                || (*prefix_length > 32 && destination.is_ipv4())
                || (*prefix_length > 128 && destination.is_ipv6()) =>
            {
                return Err(NetworkInventoryError::InvalidIdentity);
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn created_objects(
    before: &BTreeSet<NetworkObjectId>,
    after: &BTreeSet<NetworkObjectId>,
) -> Result<BTreeSet<NetworkObjectId>, NetworkInventoryError> {
    validate_inventory(before)?;
    validate_inventory(after)?;
    let created = after.difference(before).cloned().collect();
    validate_inventory(&created)?;
    Ok(created)
}

pub fn tun_network_ready(managed: &BTreeSet<NetworkObjectId>) -> bool {
    managed.iter().any(|object| {
        let NetworkObjectId::Adapter { interface_luid, .. } = object else {
            return false;
        };
        managed.iter().any(|candidate| {
            matches!(
                candidate,
                NetworkObjectId::Route {
                    interface_luid: route_luid,
                    ..
                } if route_luid == interface_luid
            )
        })
    })
}

pub fn cleanup_targets(
    managed: &BTreeSet<NetworkObjectId>,
    current: &BTreeSet<NetworkObjectId>,
) -> Result<BTreeSet<NetworkObjectId>, NetworkInventoryError> {
    validate_inventory(managed)?;
    validate_inventory(current)?;
    Ok(managed.intersection(current).cloned().collect())
}

#[cfg(windows)]
pub fn snapshot_windows_routes() -> Result<BTreeSet<NetworkObjectId>, WindowsRouteError> {
    let mut table = std::ptr::null_mut();
    // SAFETY: table is a valid out pointer and the returned allocation is guarded immediately.
    let status = unsafe { GetIpForwardTable2(AF_UNSPEC, &mut table) };
    if status == ERROR_NOT_FOUND {
        return Ok(BTreeSet::new());
    }
    if status != NO_ERROR {
        return Err(WindowsRouteError::Windows {
            operation: "GetIpForwardTable2",
            code: status,
        });
    }
    if table.is_null() {
        return Err(WindowsRouteError::Windows {
            operation: "GetIpForwardTable2",
            code: status,
        });
    }

    let table = MibTable(table);
    // SAFETY: a successful GetIpForwardTable2 call returned a non-null table owned by the guard.
    let entry_count = unsafe { (*table.0).NumEntries as usize };
    if entry_count > MAX_MANAGED_NETWORK_OBJECTS {
        return Err(NetworkInventoryError::TooManyObjects.into());
    }
    // SAFETY: Table is the first element of an allocation containing NumEntries aligned rows.
    let rows = unsafe { std::slice::from_raw_parts((*table.0).Table.as_ptr(), entry_count) };
    let routes = rows
        .iter()
        .map(route_identity_from_row)
        .collect::<Result<BTreeSet<_>, _>>()?;
    validate_inventory(&routes)?;
    Ok(routes)
}

#[cfg(windows)]
pub fn snapshot_windows_network_objects() -> Result<BTreeSet<NetworkObjectId>, WindowsRouteError> {
    const MAX_ADAPTER_BUFFER_BYTES: usize = 1024 * 1024;

    let mut required_bytes = 0_u32;
    let flags = GAA_FLAG_SKIP_UNICAST | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    // SAFETY: the first call intentionally supplies no buffer and asks Windows for its size.
    let first = unsafe {
        GetAdaptersAddresses(
            AF_UNSPEC as u32,
            flags,
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut required_bytes,
        )
    };
    if first != ERROR_BUFFER_OVERFLOW || required_bytes == 0 {
        return Err(WindowsRouteError::Windows {
            operation: "GetAdaptersAddresses(size)",
            code: first,
        });
    }
    if required_bytes as usize > MAX_ADAPTER_BUFFER_BYTES {
        return Err(NetworkInventoryError::TooManyObjects.into());
    }

    let words = (required_bytes as usize).div_ceil(std::mem::size_of::<usize>());
    let mut buffer = vec![0_usize; words];
    // SAFETY: the usize buffer is suitably aligned and at least required_bytes long.
    let status = unsafe {
        GetAdaptersAddresses(
            AF_UNSPEC as u32,
            flags,
            std::ptr::null(),
            buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>(),
            &mut required_bytes,
        )
    };
    if status != NO_ERROR {
        return Err(WindowsRouteError::Windows {
            operation: "GetAdaptersAddresses",
            code: status,
        });
    }

    let mut objects = snapshot_windows_routes()?;
    let mut adapter = buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    while !adapter.is_null() {
        // SAFETY: adapter points into the successful GetAdaptersAddresses allocation.
        let row = unsafe { &*adapter };
        let interface_luid = unsafe { row.Luid.Value };
        if interface_luid != 0 {
            let mut guid = windows_sys::core::GUID::from_u128(0);
            // SAFETY: row.Luid is initialized and guid is a valid out pointer.
            let guid_status = unsafe { ConvertInterfaceLuidToGuid(&row.Luid, &mut guid) };
            if guid_status != NO_ERROR {
                return Err(WindowsRouteError::Windows {
                    operation: "ConvertInterfaceLuidToGuid",
                    code: guid_status,
                });
            }
            objects.insert(NetworkObjectId::Adapter {
                interface_luid,
                interface_guid: Uuid::from_fields(guid.data1, guid.data2, guid.data3, &guid.data4),
            });

            let mut dns = row.FirstDnsServerAddress;
            while !dns.is_null() {
                // SAFETY: DNS nodes belong to the same successful adapter allocation.
                let dns_row = unsafe { &*dns };
                if let Some(server) = ip_addr_from_socket_address(&dns_row.Address)? {
                    objects.insert(NetworkObjectId::DnsServer {
                        interface_luid,
                        server,
                    });
                }
                dns = dns_row.Next;
            }
        }
        adapter = row.Next;
    }
    validate_inventory(&objects)?;
    Ok(objects)
}

#[cfg(windows)]
pub fn delete_windows_managed_routes(
    managed: &BTreeSet<NetworkObjectId>,
) -> Result<usize, WindowsRouteError> {
    validate_inventory(managed)?;
    let current = snapshot_windows_routes()?;
    let targets = cleanup_targets(managed, &current)?;
    let mut deleted = 0;
    for target in targets {
        let NetworkObjectId::Route { .. } = target else {
            continue;
        };
        let row = route_delete_row(&target)?;
        // SAFETY: row contains a validated interface LUID, destination prefix, and next hop.
        let status = unsafe { DeleteIpForwardEntry2(&row) };
        if status == ERROR_NOT_FOUND {
            continue;
        }
        if status != NO_ERROR {
            return Err(WindowsRouteError::Windows {
                operation: "DeleteIpForwardEntry2",
                code: status,
            });
        }
        deleted += 1;
    }
    Ok(deleted)
}

#[cfg(windows)]
pub fn cleanup_windows_managed_objects(
    managed: &BTreeSet<NetworkObjectId>,
) -> Result<(), WindowsRouteError> {
    delete_windows_managed_routes(managed)?;
    let current = snapshot_windows_network_objects()?;
    if cleanup_targets(managed, &current)?.is_empty() {
        Ok(())
    } else {
        Err(WindowsRouteError::ManagedObjectsRemain)
    }
}

#[cfg(windows)]
fn route_identity_from_row(row: &MIB_IPFORWARD_ROW2) -> Result<NetworkObjectId, WindowsRouteError> {
    // SAFETY: InterfaceLuid, DestinationPrefix, and NextHop are initialized fields in the row.
    let (interface_luid, destination, next_hop) = unsafe {
        (
            row.InterfaceLuid.Value,
            ip_addr_from_sockaddr(&row.DestinationPrefix.Prefix)?,
            ip_addr_from_sockaddr(&row.NextHop)?,
        )
    };
    Ok(NetworkObjectId::Route {
        interface_luid,
        destination,
        prefix_length: row.DestinationPrefix.PrefixLength,
        next_hop,
        metric: row.Metric,
    })
}

#[cfg(windows)]
fn route_delete_row(route: &NetworkObjectId) -> Result<MIB_IPFORWARD_ROW2, WindowsRouteError> {
    let NetworkObjectId::Route {
        interface_luid,
        destination,
        prefix_length,
        next_hop,
        ..
    } = route
    else {
        return Err(NetworkInventoryError::InvalidIdentity.into());
    };
    validate_inventory(&BTreeSet::from([route.clone()]))?;

    let mut row = MIB_IPFORWARD_ROW2::default();
    // SAFETY: row is writable and InitializeIpForwardEntry only initializes this structure.
    unsafe { InitializeIpForwardEntry(&mut row) };
    row.InterfaceLuid = NET_LUID_LH {
        Value: *interface_luid,
    };
    row.DestinationPrefix.Prefix = sockaddr_from_ip_addr(*destination);
    row.DestinationPrefix.PrefixLength = *prefix_length;
    row.NextHop = sockaddr_from_ip_addr(*next_hop);
    Ok(row)
}

#[cfg(windows)]
unsafe fn ip_addr_from_sockaddr(address: &SOCKADDR_INET) -> Result<IpAddr, WindowsRouteError> {
    match address.si_family {
        AF_INET => {
            let bytes = address.Ipv4.sin_addr.S_un.S_un_b;
            Ok(IpAddr::V4(std::net::Ipv4Addr::new(
                bytes.s_b1, bytes.s_b2, bytes.s_b3, bytes.s_b4,
            )))
        }
        AF_INET6 => Ok(IpAddr::V6(std::net::Ipv6Addr::from(
            address.Ipv6.sin6_addr.u.Byte,
        ))),
        _ => Err(WindowsRouteError::UnsupportedAddressFamily),
    }
}

#[cfg(windows)]
fn ip_addr_from_socket_address(
    address: &windows_sys::Win32::Networking::WinSock::SOCKET_ADDRESS,
) -> Result<Option<IpAddr>, WindowsRouteError> {
    if address.lpSockaddr.is_null() {
        return Ok(None);
    }
    // SAFETY: GetAdaptersAddresses supplies a valid sockaddr whose family selects the union arm.
    unsafe { ip_addr_from_sockaddr(address.lpSockaddr.cast::<SOCKADDR_INET>().as_ref().unwrap()) }
        .map(Some)
}

#[cfg(windows)]
fn sockaddr_from_ip_addr(address: IpAddr) -> SOCKADDR_INET {
    match address {
        IpAddr::V4(address) => {
            let [s_b1, s_b2, s_b3, s_b4] = address.octets();
            SOCKADDR_INET {
                Ipv4: SOCKADDR_IN {
                    sin_family: AF_INET,
                    sin_port: 0,
                    sin_addr: IN_ADDR {
                        S_un: IN_ADDR_0 {
                            S_un_b: IN_ADDR_0_0 {
                                s_b1,
                                s_b2,
                                s_b3,
                                s_b4,
                            },
                        },
                    },
                    sin_zero: [0; 8],
                },
            }
        }
        IpAddr::V6(address) => SOCKADDR_INET {
            Ipv6: SOCKADDR_IN6 {
                sin6_family: AF_INET6,
                sin6_port: 0,
                sin6_flowinfo: 0,
                sin6_addr: IN6_ADDR {
                    u: IN6_ADDR_0 {
                        Byte: address.octets(),
                    },
                },
                Anonymous: Default::default(),
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    #[derive(Default)]
    struct FakeRecoveryBackend {
        actions: Vec<String>,
        healthy: bool,
        restart_results: VecDeque<Result<bool, NetworkRecoveryError>>,
        fail_record: bool,
        fail_stop: bool,
        fail_cleanup: bool,
    }

    impl NetworkRecoveryBackend for FakeRecoveryBackend {
        fn health_check(&mut self) -> Result<bool, NetworkRecoveryError> {
            self.actions.push("health_check".into());
            Ok(self.healthy)
        }

        fn record_recovery_attempt(&mut self, attempts: u8) -> Result<(), NetworkRecoveryError> {
            self.actions.push(format!("record_attempt_{attempts}"));
            if self.fail_record {
                Err(NetworkRecoveryError::Backend)
            } else {
                Ok(())
            }
        }

        fn restart_and_check(&mut self) -> Result<bool, NetworkRecoveryError> {
            self.actions.push("restart_and_check".into());
            self.restart_results.pop_front().unwrap_or(Ok(false))
        }

        fn stop_core(&mut self) -> Result<(), NetworkRecoveryError> {
            self.actions.push("stop_core".into());
            if self.fail_stop {
                Err(NetworkRecoveryError::Backend)
            } else {
                Ok(())
            }
        }

        fn cleanup_managed_objects(&mut self) -> Result<(), NetworkRecoveryError> {
            self.actions.push("cleanup_managed_objects".into());
            if self.fail_cleanup {
                Err(NetworkRecoveryError::Backend)
            } else {
                Ok(())
            }
        }
    }

    fn route(interface_luid: u64, metric: u32) -> NetworkObjectId {
        NetworkObjectId::Route {
            interface_luid,
            destination: "0.0.0.0".parse().unwrap(),
            prefix_length: 0,
            next_hop: "10.0.0.1".parse().unwrap(),
            metric,
        }
    }

    #[test]
    fn snapshot_diff_and_cleanup_preserve_external_changes() {
        let existing = route(7, 10);
        let managed = route(9, 20);
        let external = route(11, 30);
        let before = BTreeSet::from([existing.clone()]);
        let after = BTreeSet::from([existing.clone(), managed.clone()]);
        assert_eq!(
            created_objects(&before, &after).unwrap(),
            BTreeSet::from([managed.clone()])
        );

        let current = BTreeSet::from([existing, managed.clone(), external.clone()]);
        assert_eq!(
            cleanup_targets(&BTreeSet::from([managed.clone()]), &current).unwrap(),
            BTreeSet::from([managed])
        );
        assert!(current.contains(&external));
    }

    #[test]
    fn tun_readiness_requires_a_managed_adapter_and_its_route() {
        let adapter = NetworkObjectId::Adapter {
            interface_luid: 9,
            interface_guid: Uuid::new_v4(),
        };
        assert!(!tun_network_ready(&BTreeSet::new()));
        assert!(!tun_network_ready(&BTreeSet::from([adapter.clone()])));
        assert!(!tun_network_ready(&BTreeSet::from([route(9, 20)])));
        assert!(!tun_network_ready(&BTreeSet::from([
            adapter.clone(),
            route(11, 20),
        ])));
        assert!(tun_network_ready(&BTreeSet::from([adapter, route(9, 20)])));
    }

    #[test]
    fn cleanup_skips_managed_objects_that_no_longer_match() {
        let original = route(9, 20);
        let externally_replaced = route(9, 21);
        let targets = cleanup_targets(
            &BTreeSet::from([original]),
            &BTreeSet::from([externally_replaced]),
        )
        .unwrap();
        assert!(targets.is_empty());
    }

    #[test]
    fn invalid_or_unbounded_identities_are_rejected() {
        assert_eq!(
            validate_inventory(&BTreeSet::from([route(0, 1)])),
            Err(NetworkInventoryError::InvalidIdentity)
        );
        let objects = (0..=MAX_MANAGED_NETWORK_OBJECTS)
            .map(|index| route(index as u64 + 1, index as u32))
            .collect();
        assert_eq!(
            validate_inventory(&objects),
            Err(NetworkInventoryError::TooManyObjects)
        );
    }

    #[test]
    fn network_changes_are_debounced_and_a_healthy_core_never_restarts() {
        let start = Instant::now();
        let mut controller = NetworkRecoveryController::default();
        let mut backend = FakeRecoveryBackend {
            healthy: true,
            ..FakeRecoveryBackend::default()
        };
        controller.notify_network_change(start);
        controller.notify_network_change(start + Duration::from_secs(1));
        assert_eq!(
            controller
                .tick(start + Duration::from_millis(2_999), &mut backend)
                .unwrap()
                .phase,
            NetworkRecoveryPhase::Debouncing
        );
        assert!(backend.actions.is_empty());
        assert_eq!(
            controller
                .tick(start + Duration::from_secs(3), &mut backend)
                .unwrap(),
            NetworkRecoveryStatus::default()
        );
        assert_eq!(backend.actions, ["health_check"]);
    }

    #[test]
    fn recovery_uses_exact_backoff_and_stops_after_three_failures() {
        let start = Instant::now();
        let mut controller = NetworkRecoveryController::default();
        let mut backend = FakeRecoveryBackend::default();
        controller.notify_network_change(start);
        controller
            .tick(start + NETWORK_CHANGE_DEBOUNCE, &mut backend)
            .unwrap();

        for (attempt, elapsed) in [(1, 3), (2, 6), (3, 16)] {
            let status = controller
                .tick(start + Duration::from_secs(elapsed), &mut backend)
                .unwrap();
            assert_eq!(status.attempts, attempt);
        }
        assert_eq!(
            controller.status().phase,
            NetworkRecoveryPhase::RecoveryRequired
        );
        assert_eq!(
            backend.actions,
            [
                "health_check",
                "record_attempt_1",
                "restart_and_check",
                "record_attempt_2",
                "restart_and_check",
                "record_attempt_3",
                "restart_and_check",
                "stop_core",
                "cleanup_managed_objects",
            ]
        );
    }

    #[test]
    fn successful_retry_resets_the_budget_and_manual_repair_is_idempotent() {
        let start = Instant::now();
        let mut controller = NetworkRecoveryController::default();
        let mut backend = FakeRecoveryBackend {
            restart_results: VecDeque::from([Ok(true)]),
            ..FakeRecoveryBackend::default()
        };
        controller.notify_network_change(start);
        controller
            .tick(start + NETWORK_CHANGE_DEBOUNCE, &mut backend)
            .unwrap();
        assert_eq!(
            controller
                .tick(start + Duration::from_secs(3), &mut backend)
                .unwrap(),
            NetworkRecoveryStatus::default()
        );
        assert_eq!(
            controller.repair(&mut backend).unwrap(),
            NetworkRecoveryStatus::default()
        );
        assert!(!backend.actions.contains(&"stop_core".into()));
    }

    #[test]
    fn persistence_or_cleanup_failures_stay_recovery_required() {
        let start = Instant::now();
        let mut controller = NetworkRecoveryController::default();
        let mut backend = FakeRecoveryBackend {
            fail_record: true,
            ..FakeRecoveryBackend::default()
        };
        controller.notify_network_change(start);
        controller
            .tick(start + NETWORK_CHANGE_DEBOUNCE, &mut backend)
            .unwrap();
        assert_eq!(
            controller.tick(start + Duration::from_secs(3), &mut backend),
            Err(NetworkRecoveryError::Backend)
        );
        assert_eq!(
            controller.status().phase,
            NetworkRecoveryPhase::RecoveryRequired
        );

        backend.fail_record = false;
        backend.fail_cleanup = true;
        assert_eq!(
            controller.repair(&mut backend),
            Err(NetworkRecoveryError::Backend)
        );
        assert_eq!(
            controller.status().phase,
            NetworkRecoveryPhase::RecoveryRequired
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_route_rows_round_trip_ipv4_and_ipv6_identities() {
        for route in [
            NetworkObjectId::Route {
                interface_luid: 41,
                destination: "10.24.0.0".parse().unwrap(),
                prefix_length: 16,
                next_hop: "10.0.0.1".parse().unwrap(),
                metric: 7,
            },
            NetworkObjectId::Route {
                interface_luid: 42,
                destination: "2001:db8:24::".parse().unwrap(),
                prefix_length: 64,
                next_hop: "fe80::1".parse().unwrap(),
                metric: 8,
            },
        ] {
            let mut row = route_delete_row(&route).unwrap();
            let NetworkObjectId::Route { metric, .. } = route else {
                unreachable!();
            };
            row.Metric = metric;
            assert_eq!(route_identity_from_row(&row).unwrap(), route);
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_route_snapshot_is_bounded_and_valid() {
        let routes = snapshot_windows_routes().unwrap();
        assert!(routes.len() <= MAX_MANAGED_NETWORK_OBJECTS);
        validate_inventory(&routes).unwrap();
        assert!(routes
            .iter()
            .all(|route| matches!(route, NetworkObjectId::Route { .. })));
    }

    #[cfg(windows)]
    #[test]
    fn windows_network_snapshot_contains_stable_adapter_identities() {
        let objects = snapshot_windows_network_objects().unwrap();
        validate_inventory(&objects).unwrap();
        assert!(objects.iter().any(|object| matches!(
            object,
            NetworkObjectId::Adapter {
                interface_luid,
                interface_guid,
            } if *interface_luid != 0 && !interface_guid.is_nil()
        )));
        assert!(objects.iter().all(|object| !matches!(
            object,
            NetworkObjectId::DnsServer {
                interface_luid: 0,
                ..
            }
        )));
    }
}
