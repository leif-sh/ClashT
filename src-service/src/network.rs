use std::{collections::BTreeSet, net::IpAddr};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

pub const MAX_MANAGED_NETWORK_OBJECTS: usize = 256;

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

pub fn cleanup_targets(
    managed: &BTreeSet<NetworkObjectId>,
    current: &BTreeSet<NetworkObjectId>,
) -> Result<BTreeSet<NetworkObjectId>, NetworkInventoryError> {
    validate_inventory(managed)?;
    validate_inventory(current)?;
    Ok(managed.intersection(current).cloned().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
