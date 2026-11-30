use std::{fs, net::IpAddr, path::Path};

use serde_yaml_ng::{Mapping, Value};

use crate::{
    error::AppError,
    profile::storage::atomic_write,
    proxy::RuntimeMode,
    routing_overrides::{materialize_overrides, RoutingOverrideSet},
    runtime::{DnsEnhancedMode, DnsServer, DnsSource, NetworkSettings, RoutingPolicy},
    tun::{CaptureMode, TunSettings},
};

const MIXED_PORT: u16 = 7890;
const CONTROLLER_PORT: u16 = 9090;
const MAX_CONFIG_BYTES: usize = 4 * 1024 * 1024;
const MANAGED_SMART_DIRECT_RULES: [&str; 8] = [
    "IP-CIDR,10.0.0.0/8,DIRECT,no-resolve",
    "IP-CIDR,172.16.0.0/12,DIRECT,no-resolve",
    "IP-CIDR,192.168.0.0/16,DIRECT,no-resolve",
    "IP-CIDR,169.254.0.0/16,DIRECT,no-resolve",
    "IP-CIDR6,fc00::/7,DIRECT,no-resolve",
    "IP-CIDR6,fe80::/10,DIRECT,no-resolve",
    "GEOSITE,CN,DIRECT",
    "GEOIP,CN,DIRECT",
];

pub(crate) struct RuntimeMaterializer;

impl RuntimeMaterializer {
    pub(crate) fn materialize(
        generated_path: &Path,
        candidate_path: &Path,
        settings: &NetworkSettings,
        tun_settings: &TunSettings,
        controller_secret: &str,
    ) -> Result<(), AppError> {
        Self::materialize_with_overrides(
            generated_path,
            candidate_path,
            settings,
            tun_settings,
            controller_secret,
            &RoutingOverrideSet::default(),
        )
    }

    pub(crate) fn materialize_with_overrides(
        generated_path: &Path,
        candidate_path: &Path,
        settings: &NetworkSettings,
        tun_settings: &TunSettings,
        controller_secret: &str,
        overrides: &RoutingOverrideSet,
    ) -> Result<(), AppError> {
        if !settings.validate() || !tun_settings.validate() || controller_secret.is_empty() {
            return Err(AppError::InvalidNetworkSettings);
        }
        let bytes = fs::read(generated_path)?;
        if bytes.len() > MAX_CONFIG_BYTES {
            return Err(AppError::InvalidRuntimeConfig);
        }
        let mut document: Value =
            serde_yaml_ng::from_slice(&bytes).map_err(|_| AppError::InvalidRuntimeConfig)?;
        let root = document
            .as_mapping_mut()
            .ok_or(AppError::InvalidRuntimeConfig)?;
        if root.is_empty() {
            return Err(AppError::InvalidRuntimeConfig);
        }

        for key in [
            "port",
            "socks-port",
            "redir-port",
            "tproxy-port",
            "mixed-port",
        ] {
            root.remove(Value::String(key.into()));
        }
        insert(root, "mixed-port", Value::Number(MIXED_PORT.into()));
        insert(
            root,
            "external-controller",
            Value::String(format!("127.0.0.1:{CONTROLLER_PORT}")),
        );
        insert(root, "secret", Value::String(controller_secret.into()));
        insert(
            root,
            "mode",
            Value::String(runtime_mode_name(settings.routing_policy.mihomo_mode()).into()),
        );
        insert(root, "allow-lan", Value::Bool(settings.allow_lan));
        insert(
            root,
            "bind-address",
            Value::String(if settings.allow_lan { "*" } else { "127.0.0.1" }.into()),
        );
        root.insert(
            Value::String("tun".into()),
            Value::Mapping(materialize_tun(tun_settings)),
        );
        materialize_dns(root, settings, tun_settings)?;
        if settings.routing_policy == RoutingPolicy::Smart || overrides.uses_geo_rules() {
            insert(root, "geodata-mode", Value::Bool(false));
            insert(root, "geo-auto-update", Value::Bool(false));
        }
        let user_rules = materialize_overrides(root, overrides)?;
        materialize_routing_rules(root, settings, tun_settings, user_rules)?;

        let bytes = serde_yaml_ng::to_string(&document)
            .map_err(|_| AppError::InvalidRuntimeConfig)?
            .into_bytes();
        if bytes.len() > MAX_CONFIG_BYTES {
            return Err(AppError::InvalidRuntimeConfig);
        }
        atomic_write(candidate_path, &bytes)
    }
}

const fn runtime_mode_name(mode: RuntimeMode) -> &'static str {
    match mode {
        RuntimeMode::Rule => "rule",
        RuntimeMode::Global => "global",
        RuntimeMode::Direct => "direct",
    }
}

fn insert(mapping: &mut Mapping, key: &str, value: Value) {
    mapping.insert(Value::String(key.into()), value);
}

fn materialize_tun(settings: &TunSettings) -> Mapping {
    let mut tun = Mapping::new();
    insert(
        &mut tun,
        "enable",
        Value::Bool(settings.capture_mode == CaptureMode::Tun),
    );
    if settings.capture_mode == CaptureMode::Tun {
        // 客户端只表达捕获模式与 strict-route 意图，其余高风险字段始终由固定策略重建。
        insert(&mut tun, "stack", Value::String("mixed".into()));
        insert(&mut tun, "auto-route", Value::Bool(true));
        insert(&mut tun, "auto-detect-interface", Value::Bool(true));
        insert(&mut tun, "strict-route", Value::Bool(settings.strict_route));
        if !settings.route_exclude_cidrs.is_empty() {
            insert(
                &mut tun,
                "route-exclude-address",
                Value::Sequence(
                    settings
                        .route_exclude_cidrs
                        .iter()
                        .cloned()
                        .map(Value::String)
                        .collect(),
                ),
            );
        }
        insert(
            &mut tun,
            "dns-hijack",
            Value::Sequence(vec![
                Value::String("any:53".into()),
                Value::String("tcp://any:53".into()),
            ]),
        );
    }
    tun
}

fn materialize_dns(
    root: &mut Mapping,
    settings: &NetworkSettings,
    tun_settings: &TunSettings,
) -> Result<(), AppError> {
    let managed = tun_settings.capture_mode == CaptureMode::Tun
        || settings.routing_policy == RoutingPolicy::Smart
        || settings.dns.source == DnsSource::Managed;
    if !managed {
        return Ok(());
    }
    let preserve_profile = settings.dns.source == DnsSource::FollowProfile;
    let mut dns = if preserve_profile {
        match root.get(Value::String("dns".into())) {
            Some(Value::Mapping(mapping)) => mapping.clone(),
            Some(_) => return Err(AppError::InvalidRuntimeConfig),
            None => Mapping::new(),
        }
    } else {
        Mapping::new()
    };
    insert(&mut dns, "enable", Value::Bool(true));
    insert(&mut dns, "ipv6", Value::Bool(settings.dns.ipv6));
    insert(&mut dns, "prefer-h3", Value::Bool(false));
    insert(&mut dns, "use-hosts", Value::Bool(true));
    insert(&mut dns, "use-system-hosts", Value::Bool(true));
    insert(&mut dns, "respect-rules", Value::Bool(true));
    if let Some(ttl) = settings.dns.cache_ttl {
        insert(&mut dns, "cache-ttl", Value::Number(ttl.into()));
    }
    if let Some(ecs) = &settings.dns.ecs {
        insert(&mut dns, "ecs", Value::String(ecs.clone()));
        insert(&mut dns, "ecs-override", Value::Bool(true));
    }
    insert(
        &mut dns,
        "enhanced-mode",
        Value::String(
            match settings.dns.enhanced_mode {
                DnsEnhancedMode::FakeIp => "fake-ip",
                DnsEnhancedMode::RedirHost => "redir-host",
            }
            .into(),
        ),
    );
    insert(
        &mut dns,
        "fake-ip-range",
        Value::String("198.18.0.1/16".into()),
    );
    insert(
        &mut dns,
        "default-nameserver",
        dns_server_sequence(&settings.dns.bootstrap),
    );
    insert(
        &mut dns,
        "proxy-server-nameserver",
        dns_server_sequence(&settings.dns.direct),
    );
    insert(
        &mut dns,
        "fake-ip-filter",
        fake_ip_filter_sequence(&settings.dns.fake_ip_filters),
    );
    if !settings.dns.hosts.is_empty() {
        let mut hosts = Mapping::new();
        for host in &settings.dns.hosts {
            insert(
                &mut hosts,
                &host.domain,
                Value::String(host.address.to_string()),
            );
        }
        root.insert(Value::String("hosts".into()), Value::Mapping(hosts));
    }
    match settings.routing_policy {
        RoutingPolicy::Smart => {
            insert(
                &mut dns,
                "direct-nameserver",
                dns_server_sequence(&settings.dns.direct),
            );
            insert(
                &mut dns,
                "direct-nameserver-follow-policy",
                Value::Bool(true),
            );
            insert(
                &mut dns,
                "nameserver",
                dns_server_sequence(&settings.dns.final_servers),
            );
            let mut policy = Mapping::new();
            insert(
                &mut policy,
                "geosite:cn",
                dns_server_sequence(&settings.dns.direct),
            );
            insert(&mut dns, "nameserver-policy", Value::Mapping(policy));
        }
        RoutingPolicy::FollowProfile => {
            if !preserve_profile || !dns.contains_key(Value::String("nameserver".into())) {
                insert(
                    &mut dns,
                    "nameserver",
                    dns_server_sequence(&settings.dns.final_servers),
                );
            }
        }
        RoutingPolicy::GlobalProxy => {
            insert(
                &mut dns,
                "nameserver",
                dns_server_sequence(&settings.dns.proxy),
            );
        }
        RoutingPolicy::Direct => {
            insert(&mut dns, "respect-rules", Value::Bool(false));
            insert(
                &mut dns,
                "nameserver",
                dns_server_sequence(&settings.dns.direct),
            );
        }
    }
    root.insert(Value::String("dns".into()), Value::Mapping(dns));
    Ok(())
}

fn dns_server_sequence(values: &[DnsServer]) -> Value {
    Value::Sequence(
        values
            .iter()
            .map(|value| Value::String(value.endpoint.clone()))
            .collect(),
    )
}

fn fake_ip_filter_sequence(custom: &[String]) -> Value {
    const FIXED: [&str; 7] = [
        "*.lan",
        "*.local",
        "localhost",
        "time.*.com",
        "time.*.gov",
        "time.*.edu.cn",
        "time.*.apple.com",
    ];
    Value::Sequence(
        FIXED
            .iter()
            .map(|value| Value::String((*value).into()))
            .chain(custom.iter().cloned().map(Value::String))
            .collect(),
    )
}

fn materialize_routing_rules(
    root: &mut Mapping,
    settings: &NetworkSettings,
    tun_settings: &TunSettings,
    user_rules: Vec<Value>,
) -> Result<(), AppError> {
    let process_rules = process_direct_rules(tun_settings);
    match settings.routing_policy {
        RoutingPolicy::Smart => materialize_smart_rules(root, settings, process_rules, user_rules),
        RoutingPolicy::FollowProfile => {
            materialize_follow_profile_rules(root, settings, process_rules, user_rules)
        }
        RoutingPolicy::GlobalProxy => {
            materialize_forced_rules(root, settings, process_rules, user_rules, "GLOBAL")
        }
        RoutingPolicy::Direct => {
            materialize_forced_rules(root, settings, process_rules, user_rules, "DIRECT")
        }
    }
}

fn process_direct_rules(settings: &TunSettings) -> Vec<Value> {
    if settings.capture_mode != CaptureMode::Tun {
        return Vec::new();
    }
    settings
        .process_direct_rules
        .iter()
        .filter(|rule| rule.enabled)
        .map(|rule| {
            let kind = match rule.kind {
                crate::tun::ProcessMatcherKind::Name => "PROCESS-NAME",
                crate::tun::ProcessMatcherKind::Path => "PROCESS-PATH",
            };
            Value::String(format!("{kind},{},DIRECT", rule.value))
        })
        .collect()
}

fn profile_rules(root: &Mapping, required: bool) -> Result<Vec<Value>, AppError> {
    let rules_key = Value::String("rules".into());
    let rules = match root.get(&rules_key) {
        Some(Value::Sequence(rules)) => rules.clone(),
        Some(_) => return Err(AppError::InvalidRuntimeConfig),
        None if required => return Err(AppError::InvalidRuntimeConfig),
        None => Vec::new(),
    };
    Ok(rules)
}

fn bypass_rules(settings: &NetworkSettings) -> Result<Vec<Value>, AppError> {
    settings
        .bypass
        .iter()
        .map(|entry| bypass_rule(entry).map(Value::String))
        .collect()
}

fn materialize_smart_rules(
    root: &mut Mapping,
    settings: &NetworkSettings,
    process_rules: Vec<Value>,
    user_rules: Vec<Value>,
) -> Result<(), AppError> {
    let existing = profile_rules(root, false)?;
    let mut rules = bypass_rules(settings)?;
    rules.extend(process_rules);
    rules.extend(user_rules);
    rules.extend(existing);
    let rules = insert_smart_rules(rules, &MANAGED_SMART_DIRECT_RULES);
    root.insert(Value::String("rules".into()), Value::Sequence(rules));
    Ok(())
}

fn materialize_follow_profile_rules(
    root: &mut Mapping,
    settings: &NetworkSettings,
    process_rules: Vec<Value>,
    user_rules: Vec<Value>,
) -> Result<(), AppError> {
    let existing = profile_rules(root, true)?;
    let terminal = existing
        .iter()
        .find(|rule| is_terminal_match(rule))
        .cloned()
        .ok_or(AppError::InvalidRuntimeConfig)?;
    let mut rules = bypass_rules(settings)?;
    rules.extend(process_rules);
    rules.extend(user_rules);
    rules.extend(existing.into_iter().filter(|rule| !is_terminal_match(rule)));
    rules.push(terminal);
    root.insert(Value::String("rules".into()), Value::Sequence(rules));
    Ok(())
}

fn materialize_forced_rules(
    root: &mut Mapping,
    settings: &NetworkSettings,
    process_rules: Vec<Value>,
    user_rules: Vec<Value>,
    terminal: &str,
) -> Result<(), AppError> {
    let existing = profile_rules(root, false)?;
    let mut rules = bypass_rules(settings)?;
    rules.extend(process_rules);
    rules.extend(user_rules);
    rules.extend(existing.into_iter().filter(|rule| !is_terminal_match(rule)));
    rules.push(Value::String(format!("MATCH,{terminal}")));
    root.insert(Value::String("rules".into()), Value::Sequence(rules));
    Ok(())
}

fn insert_smart_rules(existing: Vec<Value>, managed_rules: &[&str]) -> Vec<Value> {
    let mut result = Vec::with_capacity(existing.len() + managed_rules.len() + 1);
    result.extend(existing.into_iter().filter(|rule| !is_terminal_match(rule)));
    for managed in managed_rules {
        let already_present = result.iter().any(|rule| {
            rule.as_str()
                .is_some_and(|rule| is_equivalent_managed_rule(rule, managed))
        });
        if !already_present {
            result.push(Value::String((*managed).into()));
        }
    }
    result.push(Value::String("MATCH,GLOBAL".into()));
    result
}

fn is_terminal_match(rule: &Value) -> bool {
    rule.as_str()
        .and_then(|rule| rule.split(',').next())
        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("MATCH"))
}

fn is_equivalent_managed_rule(rule: &str, managed: &str) -> bool {
    let rule = rule.split(',').map(str::trim).collect::<Vec<_>>();
    let managed = managed.split(',').map(str::trim).collect::<Vec<_>>();
    rule.len() == managed.len()
        && rule
            .iter()
            .zip(managed.iter())
            .enumerate()
            .all(|(index, (candidate, expected))| match index {
                0 => candidate.eq_ignore_ascii_case(expected),
                1 if expected.eq_ignore_ascii_case("CN") => {
                    candidate.eq_ignore_ascii_case(expected)
                }
                _ => candidate == expected,
            })
}

fn bypass_rule(entry: &str) -> Result<String, AppError> {
    if entry.contains(',') {
        return Err(AppError::InvalidNetworkSettings);
    }
    if entry.eq_ignore_ascii_case("<local>") {
        return Ok("DOMAIN-REGEX,^[^.]+$,DIRECT".into());
    }
    if let Some(cidr) = ip_cidr(entry) {
        return Ok(format!("{cidr},DIRECT,no-resolve"));
    }
    if let Ok(address) = entry.parse::<IpAddr>() {
        return Ok(match address {
            IpAddr::V4(address) => format!("IP-CIDR,{address}/32,DIRECT,no-resolve"),
            IpAddr::V6(address) => format!("IP-CIDR6,{address}/128,DIRECT,no-resolve"),
        });
    }
    if let Some(cidr) = ipv4_wildcard_cidr(entry) {
        return Ok(format!("IP-CIDR,{cidr},DIRECT,no-resolve"));
    }
    let rule_type = if entry.contains(['*', '?']) {
        "DOMAIN-WILDCARD"
    } else if entry.starts_with('.') {
        "DOMAIN-SUFFIX"
    } else {
        "DOMAIN"
    };
    Ok(format!(
        "{rule_type},{},DIRECT",
        entry.strip_prefix('.').unwrap_or(entry)
    ))
}

fn ip_cidr(entry: &str) -> Option<String> {
    let (address, prefix) = entry.split_once('/')?;
    let address = address.parse::<IpAddr>().ok()?;
    let prefix = prefix.parse::<u8>().ok()?;
    match address {
        IpAddr::V4(address) if prefix <= 32 => Some(format!("IP-CIDR,{address}/{prefix}")),
        IpAddr::V6(address) if prefix <= 128 => Some(format!("IP-CIDR6,{address}/{prefix}")),
        _ => None,
    }
}

fn ipv4_wildcard_cidr(entry: &str) -> Option<String> {
    let parts = entry.split('.').collect::<Vec<_>>();
    let wildcard = parts.iter().position(|part| *part == "*")?;
    if wildcard == 0 || parts.len() > 4 || parts[wildcard..].iter().any(|part| *part != "*") {
        return None;
    }
    let mut octets = [0_u8; 4];
    for (index, part) in parts[..wildcard].iter().enumerate() {
        octets[index] = part.parse().ok()?;
    }
    Some(format!(
        "{}.{}.{}.{}/{}",
        octets[0],
        octets[1],
        octets[2],
        octets[3],
        wildcard * 8
    ))
}

#[cfg(test)]
mod tests {
    use super::RuntimeMaterializer;
    use crate::{
        routing_overrides::{RoutingOverrideSet, RuleMatcher, RuleOverride},
        runtime::{DnsSettings, NetworkSettings, RoutingPolicy},
        tun::{CaptureMode, ProcessDirectRule, ProcessMatcherKind, TunSettings},
    };
    use std::fs;
    #[cfg(target_os = "windows")]
    use std::process::{Command, Stdio};
    use tempfile::tempdir;
    use uuid::Uuid;

    #[test]
    fn structured_rules_keep_fixed_priority_and_one_terminal_for_every_policy() {
        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        fs::write(
            &generated,
            "proxies:\n  - {name: Node, type: socks5, server: 127.0.0.1, port: 1080}\nproxy-groups:\n  - {name: Proxy, type: select, proxies: [Node]}\nrules:\n  - DOMAIN,profile.example,Proxy\n  - MATCH,Proxy\n  - MATCH,DIRECT\n",
        )
        .unwrap();
        let overrides = RoutingOverrideSet {
            schema_version: 1,
            revision: 4,
            groups: Vec::new(),
            rules: vec![RuleOverride {
                id: Uuid::new_v4(),
                name: "User".into(),
                enabled: true,
                matcher: RuleMatcher::Domain("user.example".into()),
                outbound: "builtin:direct".into(),
            }],
        };
        for policy in [
            RoutingPolicy::Smart,
            RoutingPolicy::FollowProfile,
            RoutingPolicy::GlobalProxy,
            RoutingPolicy::Direct,
        ] {
            let candidate = root.path().join(format!("candidate-{policy:?}.yaml"));
            let settings = NetworkSettings {
                routing_policy: policy,
                bypass: vec!["bypass.example".into()],
                ..NetworkSettings::default()
            };
            RuntimeMaterializer::materialize_with_overrides(
                &generated,
                &candidate,
                &settings,
                &TunSettings::default(),
                "secret",
                &overrides,
            )
            .unwrap();
            let value: serde_yaml_ng::Value =
                serde_yaml_ng::from_slice(&fs::read(candidate).unwrap()).unwrap();
            let rules = value["rules"].as_sequence().unwrap();
            assert_eq!(rules[0].as_str(), Some("DOMAIN,bypass.example,DIRECT"));
            assert_eq!(rules[1].as_str(), Some("DOMAIN,user.example,DIRECT"));
            assert_eq!(rules[2].as_str(), Some("DOMAIN,profile.example,Proxy"));
            assert_eq!(
                rules
                    .iter()
                    .filter(|rule| super::is_terminal_match(rule))
                    .count(),
                1
            );
        }
    }

    #[test]
    fn managed_runtime_fields_win_over_profile_values() {
        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        let candidate = root.path().join("candidate-active.yaml");
        fs::write(
            &generated,
            "mixed-port: 1\nsocks-port: 2\nmode: direct\nallow-lan: false\nbind-address: 0.0.0.0\nexternal-controller: 0.0.0.0:1\nsecret: hostile\nrules: [MATCH,DIRECT]\n",
        )
        .unwrap();
        let settings = NetworkSettings {
            routing_policy: RoutingPolicy::GlobalProxy,
            allow_lan: true,
            ..NetworkSettings::default()
        };

        RuntimeMaterializer::materialize(
            &generated,
            &candidate,
            &settings,
            &TunSettings::default(),
            "expected",
        )
        .unwrap();
        let value: serde_yaml_ng::Value =
            serde_yaml_ng::from_slice(&fs::read(candidate).unwrap()).unwrap();
        assert_eq!(value["mixed-port"].as_u64(), Some(7890));
        assert!(value["socks-port"].is_null());
        assert_eq!(value["mode"].as_str(), Some("global"));
        assert_eq!(value["allow-lan"].as_bool(), Some(true));
        assert_eq!(value["bind-address"].as_str(), Some("*"));
        assert_eq!(
            value["external-controller"].as_str(),
            Some("127.0.0.1:9090")
        );
        assert_eq!(value["secret"].as_str(), Some("expected"));
        assert_eq!(value["tun"]["enable"].as_bool(), Some(false));
        assert!(value["tun"]["stack"].is_null());
    }

    #[test]
    fn loopback_binding_is_restored_when_lan_is_disabled() {
        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        let candidate = root.path().join("candidate-active.yaml");
        fs::write(&generated, "rules:\n  - MATCH,DIRECT\n").unwrap();

        RuntimeMaterializer::materialize(
            &generated,
            &candidate,
            &NetworkSettings::default(),
            &TunSettings::default(),
            "expected",
        )
        .unwrap();
        let text = fs::read_to_string(candidate).unwrap();
        assert!(text.contains("bind-address: 127.0.0.1"));
        assert!(text.contains("allow-lan: false"));
    }

    #[test]
    fn tun_capture_preserves_global_proxy_policy_and_replaces_hostile_fields() {
        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        let candidate = root.path().join("candidate-active.yaml");
        fs::write(
            &generated,
            "mode: global\ntun:\n  enable: false\n  device: attacker\n  stack: system\n  mtu: 1\n  route-address: [0.0.0.0/0]\ndns:\n  enable: false\n  enhanced-mode: redir-host\n  nameserver: [system]\nrules: [MATCH,DIRECT]\n",
        )
        .unwrap();
        let tun_settings = TunSettings {
            capture_mode: CaptureMode::Tun,
            strict_route: true,
            ..TunSettings::default()
        };
        let settings = NetworkSettings {
            routing_policy: RoutingPolicy::GlobalProxy,
            ..NetworkSettings::default()
        };

        RuntimeMaterializer::materialize(
            &generated,
            &candidate,
            &settings,
            &tun_settings,
            "expected",
        )
        .unwrap();
        let value: serde_yaml_ng::Value =
            serde_yaml_ng::from_slice(&fs::read(candidate).unwrap()).unwrap();
        assert_eq!(value["tun"]["enable"].as_bool(), Some(true));
        assert_eq!(value["tun"]["stack"].as_str(), Some("mixed"));
        assert_eq!(value["tun"]["auto-route"].as_bool(), Some(true));
        assert_eq!(value["tun"]["strict-route"].as_bool(), Some(true));
        assert!(value["tun"]["device"].is_null());
        assert!(value["tun"]["mtu"].is_null());
        assert!(value["tun"]["route-address"].is_null());
        assert_eq!(value["mode"].as_str(), Some("global"));
        assert!(value["geodata-mode"].is_null());
        assert!(value["geo-auto-update"].is_null());
        assert_eq!(value["dns"]["enable"].as_bool(), Some(true));
        assert_eq!(value["dns"]["ipv6"].as_bool(), Some(false));
        assert_eq!(value["dns"]["prefer-h3"].as_bool(), Some(false));
        assert_eq!(value["dns"]["respect-rules"].as_bool(), Some(true));
        assert_eq!(value["dns"]["enhanced-mode"].as_str(), Some("fake-ip"));
        assert_eq!(
            value["dns"]["fake-ip-range"].as_str(),
            Some("198.18.0.1/16")
        );
        assert_eq!(
            value["dns"]["nameserver"]
                .as_sequence()
                .unwrap()
                .iter()
                .map(|server| server.as_str().unwrap())
                .collect::<Vec<_>>(),
            ["https://1.1.1.1/dns-query", "https://8.8.8.8/dns-query"]
        );
        assert_eq!(
            value["dns"]["proxy-server-nameserver"]
                .as_sequence()
                .unwrap()
                .iter()
                .map(|server| server.as_str().unwrap())
                .collect::<Vec<_>>(),
            [
                "https://dns.alidns.com/dns-query",
                "https://doh.pub/dns-query"
            ]
        );
        assert!(value["dns"]["direct-nameserver"].is_null());
    }

    #[test]
    fn tun_exclusions_use_modern_field_and_process_rules_follow_system_bypass() {
        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        let candidate = root.path().join("candidate-active.yaml");
        fs::write(
            &generated,
            "rules:\n  - DOMAIN,profile.example,Proxy\n  - MATCH,Proxy\n",
        )
        .unwrap();
        let settings = NetworkSettings {
            bypass: vec!["localhost".into()],
            ..NetworkSettings::default()
        };
        let tun_settings = TunSettings {
            capture_mode: CaptureMode::Tun,
            route_exclude_cidrs: vec!["192.168.0.0/16".into(), "fd00::/8".into()],
            process_direct_rules: vec![
                ProcessDirectRule {
                    id: Uuid::new_v4(),
                    enabled: true,
                    kind: ProcessMatcherKind::Name,
                    value: "browser.exe".into(),
                },
                ProcessDirectRule {
                    id: Uuid::new_v4(),
                    enabled: false,
                    kind: ProcessMatcherKind::Path,
                    value: "C:\\hidden.exe".into(),
                },
            ],
            ..TunSettings::default()
        };

        RuntimeMaterializer::materialize(
            &generated,
            &candidate,
            &settings,
            &tun_settings,
            "secret",
        )
        .unwrap();
        let value: serde_yaml_ng::Value =
            serde_yaml_ng::from_slice(&fs::read(candidate).unwrap()).unwrap();
        assert_eq!(
            value["tun"]["route-exclude-address"]
                .as_sequence()
                .unwrap()
                .len(),
            2
        );
        assert!(value["tun"]["inet4-route-exclude-address"].is_null());
        let rules = value["rules"].as_sequence().unwrap();
        assert_eq!(rules[0].as_str(), Some("DOMAIN,localhost,DIRECT"));
        assert_eq!(rules[1].as_str(), Some("PROCESS-NAME,browser.exe,DIRECT"));
        assert!(!rules.iter().any(|rule| rule
            .as_str()
            .is_some_and(|rule| rule.contains("hidden.exe"))));

        let local = root.path().join("candidate-local.yaml");
        RuntimeMaterializer::materialize(
            &generated,
            &local,
            &settings,
            &TunSettings {
                capture_mode: CaptureMode::SystemProxy,
                process_direct_rules: tun_settings.process_direct_rules,
                route_exclude_cidrs: tun_settings.route_exclude_cidrs,
                ..TunSettings::default()
            },
            "secret",
        )
        .unwrap();
        let local: serde_yaml_ng::Value =
            serde_yaml_ng::from_slice(&fs::read(local).unwrap()).unwrap();
        assert!(local["tun"]["route-exclude-address"].is_null());
        assert!(
            !local["rules"].as_sequence().unwrap().iter().any(|rule| rule
                .as_str()
                .is_some_and(|rule| rule.starts_with("PROCESS-")))
        );
    }

    #[test]
    fn smart_policy_prepends_program_bypass_and_cn_direct_rules() {
        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        let candidate = root.path().join("candidate-active.yaml");
        fs::write(
            &generated,
            "rules:\n  - DOMAIN,example.com,Proxy\n  - MATCH,Proxy\n",
        )
        .unwrap();
        let settings = NetworkSettings {
            bypass: vec![
                "localhost".into(),
                "127.*".into(),
                "<local>".into(),
                ".internal.example".into(),
                "*.corp.example".into(),
                "10.0.0.0/8".into(),
                "::1".into(),
            ],
            ..NetworkSettings::default()
        };
        let tun_settings = TunSettings {
            capture_mode: CaptureMode::Tun,
            ..TunSettings::default()
        };

        RuntimeMaterializer::materialize(
            &generated,
            &candidate,
            &settings,
            &tun_settings,
            "expected",
        )
        .unwrap();
        let value: serde_yaml_ng::Value =
            serde_yaml_ng::from_slice(&fs::read(candidate).unwrap()).unwrap();
        let rules = value["rules"]
            .as_sequence()
            .unwrap()
            .iter()
            .map(|rule| rule.as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            rules,
            [
                "DOMAIN,localhost,DIRECT",
                "IP-CIDR,127.0.0.0/8,DIRECT,no-resolve",
                "DOMAIN-REGEX,^[^.]+$,DIRECT",
                "DOMAIN-SUFFIX,internal.example,DIRECT",
                "DOMAIN-WILDCARD,*.corp.example,DIRECT",
                "IP-CIDR,10.0.0.0/8,DIRECT,no-resolve",
                "IP-CIDR6,::1/128,DIRECT,no-resolve",
                "DOMAIN,example.com,Proxy",
                "IP-CIDR,172.16.0.0/12,DIRECT,no-resolve",
                "IP-CIDR,192.168.0.0/16,DIRECT,no-resolve",
                "IP-CIDR,169.254.0.0/16,DIRECT,no-resolve",
                "IP-CIDR6,fc00::/7,DIRECT,no-resolve",
                "IP-CIDR6,fe80::/10,DIRECT,no-resolve",
                "GEOSITE,CN,DIRECT",
                "GEOIP,CN,DIRECT",
                "MATCH,GLOBAL",
            ]
        );
    }

    #[test]
    fn smart_policy_keeps_profile_rules_ahead_of_cn_defaults_and_preserves_tail() {
        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        let candidate = root.path().join("candidate-active.yaml");
        fs::write(
            &generated,
            "rules:\n  - DOMAIN,media.example,Proxy\n  - geosite,cn,DIRECT\n  - geoip,Cn,DIRECT,no-resolve\n  - MATCH,Proxy\n  - DOMAIN,dead.example,DIRECT\n",
        )
        .unwrap();
        let tun_settings = TunSettings {
            capture_mode: CaptureMode::Tun,
            ..TunSettings::default()
        };

        RuntimeMaterializer::materialize(
            &generated,
            &candidate,
            &NetworkSettings::default(),
            &tun_settings,
            "expected",
        )
        .unwrap();
        let value: serde_yaml_ng::Value =
            serde_yaml_ng::from_slice(&fs::read(candidate).unwrap()).unwrap();
        let rules = value["rules"]
            .as_sequence()
            .unwrap()
            .iter()
            .map(|rule| rule.as_str().unwrap())
            .collect::<Vec<_>>();

        assert_eq!(rules[3], "DOMAIN,media.example,Proxy");
        assert_eq!(
            rules
                .iter()
                .filter(|rule| rule.eq_ignore_ascii_case("geosite,cn,DIRECT"))
                .count(),
            1
        );
        assert_eq!(
            rules
                .iter()
                .filter(|rule| rule.eq_ignore_ascii_case("geoip,cn,DIRECT,no-resolve"))
                .count(),
            1
        );
        assert_eq!(
            rules
                .iter()
                .filter(|rule| rule.eq_ignore_ascii_case("geoip,cn,DIRECT"))
                .count(),
            1
        );
        assert!(
            rules
                .iter()
                .position(|rule| *rule == "DOMAIN,dead.example,DIRECT")
                .unwrap()
                < rules
                    .iter()
                    .position(|rule| *rule == "IP-CIDR,10.0.0.0/8,DIRECT,no-resolve")
                    .unwrap()
        );
        assert_eq!(rules[rules.len() - 1], "MATCH,GLOBAL");
    }

    #[test]
    fn smart_policy_rejects_non_sequence_rules() {
        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        let candidate = root.path().join("candidate-active.yaml");
        fs::write(&generated, "rules: MATCH,DIRECT\n").unwrap();
        let tun_settings = TunSettings {
            capture_mode: CaptureMode::Tun,
            ..TunSettings::default()
        };

        assert!(RuntimeMaterializer::materialize(
            &generated,
            &candidate,
            &NetworkSettings::default(),
            &tun_settings,
            "expected",
        )
        .is_err());
        assert!(!candidate.exists());
    }

    #[test]
    fn follow_profile_preserves_profile_rules_after_program_bypass() {
        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        let candidate = root.path().join("candidate-active.yaml");
        fs::write(
            &generated,
            "dns:\n  enable: false\n  nameserver: [system]\nrules:\n  - MATCH,Proxy\n",
        )
        .unwrap();

        let settings = NetworkSettings {
            routing_policy: RoutingPolicy::FollowProfile,
            ..NetworkSettings::default()
        };
        RuntimeMaterializer::materialize(
            &generated,
            &candidate,
            &settings,
            &TunSettings::default(),
            "expected",
        )
        .unwrap();
        let value: serde_yaml_ng::Value =
            serde_yaml_ng::from_slice(&fs::read(candidate).unwrap()).unwrap();
        assert_eq!(value["rules"][0].as_str(), Some("DOMAIN,localhost,DIRECT"));
        assert_eq!(value["rules"][3].as_str(), Some("MATCH,Proxy"));
        assert_eq!(value["rules"].as_sequence().unwrap().len(), 4);
        assert_eq!(value["dns"]["enable"].as_bool(), Some(false));
        assert_eq!(value["dns"]["nameserver"][0].as_str(), Some("system"));
    }

    #[test]
    fn dns_policy_matrix_preserves_only_unmanaged_system_proxy_dns() {
        for policy in [
            RoutingPolicy::Smart,
            RoutingPolicy::FollowProfile,
            RoutingPolicy::GlobalProxy,
            RoutingPolicy::Direct,
        ] {
            for capture_mode in [CaptureMode::SystemProxy, CaptureMode::Tun] {
                let root = tempdir().unwrap();
                let generated = root.path().join("generated.yaml");
                let candidate = root.path().join("candidate-active.yaml");
                fs::write(
                    &generated,
                    "dns:\n  enable: false\n  nameserver: [system]\nrules:\n  - MATCH,Proxy\n",
                )
                .unwrap();
                let settings = NetworkSettings {
                    routing_policy: policy,
                    ..NetworkSettings::default()
                };
                let tun_settings = TunSettings {
                    capture_mode,
                    ..TunSettings::default()
                };

                RuntimeMaterializer::materialize(
                    &generated,
                    &candidate,
                    &settings,
                    &tun_settings,
                    "expected",
                )
                .unwrap();
                let value: serde_yaml_ng::Value =
                    serde_yaml_ng::from_slice(&fs::read(candidate).unwrap()).unwrap();
                let managed = capture_mode == CaptureMode::Tun || policy == RoutingPolicy::Smart;
                assert_eq!(value["dns"]["enable"].as_bool(), Some(managed));
                if managed {
                    assert_eq!(value["dns"]["enhanced-mode"].as_str(), Some("fake-ip"));
                    assert!(value["dns"]["proxy-server-nameserver"].is_sequence());
                } else {
                    assert_eq!(value["dns"]["nameserver"][0].as_str(), Some("system"));
                    assert!(value["dns"]["proxy-server-nameserver"].is_null());
                }
            }
        }
    }

    #[test]
    fn smart_policy_routes_unmatched_traffic_through_global() {
        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        let candidate = root.path().join("candidate-active.yaml");
        fs::write(
            &generated,
            "proxies:\n  - {name: Node, type: socks5, server: 127.0.0.1, port: 1080}\n",
        )
        .unwrap();
        let tun_settings = TunSettings {
            capture_mode: CaptureMode::Tun,
            ..TunSettings::default()
        };

        RuntimeMaterializer::materialize(
            &generated,
            &candidate,
            &NetworkSettings::default(),
            &tun_settings,
            "expected",
        )
        .unwrap();
        let value: serde_yaml_ng::Value =
            serde_yaml_ng::from_slice(&fs::read(candidate).unwrap()).unwrap();
        let rules = value["rules"].as_sequence().unwrap();
        assert_eq!(
            rules.last().and_then(serde_yaml_ng::Value::as_str),
            Some("MATCH,GLOBAL")
        );
    }

    #[test]
    fn follow_profile_rejects_a_profile_without_rules() {
        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        let candidate = root.path().join("candidate-active.yaml");
        fs::write(&generated, "proxies: []\n").unwrap();
        let settings = NetworkSettings {
            routing_policy: RoutingPolicy::FollowProfile,
            ..NetworkSettings::default()
        };

        assert!(RuntimeMaterializer::materialize(
            &generated,
            &candidate,
            &settings,
            &TunSettings::default(),
            "expected",
        )
        .is_err());
    }

    #[test]
    fn rejects_a_generated_config_larger_than_four_mib() {
        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        let candidate = root.path().join("candidate-active.yaml");
        fs::write(&generated, vec![b'a'; 4 * 1024 * 1024 + 1]).unwrap();
        assert!(RuntimeMaterializer::materialize(
            &generated,
            &candidate,
            &NetworkSettings::default(),
            &TunSettings::default(),
            "expected",
        )
        .is_err());
        assert!(!candidate.exists());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn every_policy_capture_and_lan_combination_passes_fixed_mihomo_validation() {
        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        fs::write(
            &generated,
            "proxies:\n  - {name: Node, type: socks5, server: 127.0.0.1, port: 1080}\nrules:\n  - MATCH,Node\n",
        )
        .unwrap();
        let binary = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("binaries")
            .join("mihomo-x86_64-pc-windows-msvc.exe");
        let routing = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("routing");
        fs::copy(routing.join("GeoSite.dat"), root.path().join("GeoSite.dat")).unwrap();
        fs::copy(
            routing.join("Country.mmdb"),
            root.path().join("Country.mmdb"),
        )
        .unwrap();

        for routing_policy in [
            RoutingPolicy::Smart,
            RoutingPolicy::FollowProfile,
            RoutingPolicy::GlobalProxy,
            RoutingPolicy::Direct,
        ] {
            for allow_lan in [false, true] {
                for capture_mode in [CaptureMode::SystemProxy, CaptureMode::Tun] {
                    let settings = NetworkSettings {
                        routing_policy,
                        allow_lan,
                        dns: DnsSettings {
                            ecs: Some("203.0.113.0/24".into()),
                            cache_ttl: Some(300),
                            ..DnsSettings::default()
                        },
                        ..NetworkSettings::default()
                    };
                    let tun_settings = TunSettings {
                        capture_mode,
                        ..TunSettings::default()
                    };
                    let candidate = root.path().join(format!(
                        "candidate-{routing_policy:?}-{allow_lan}-{capture_mode:?}.yaml"
                    ));
                    RuntimeMaterializer::materialize(
                        &generated,
                        &candidate,
                        &settings,
                        &tun_settings,
                        "validation-secret",
                    )
                    .unwrap();
                    let output = Command::new(&binary)
                        .args(["-t", "-d", root.path().to_str().unwrap(), "-f"])
                        .arg(&candidate)
                        .stdout(Stdio::piped())
                        .stderr(Stdio::piped())
                        .output()
                        .unwrap();
                    assert!(
                        output.status.success(),
                        "failed for {routing_policy:?}, allow_lan={allow_lan}, capture={capture_mode:?}: {} {}",
                        String::from_utf8_lossy(&output.stdout),
                        String::from_utf8_lossy(&output.stderr)
                    );
                    let value: serde_yaml_ng::Value =
                        serde_yaml_ng::from_slice(&fs::read(&candidate).unwrap()).unwrap();
                    let expected_mode = match routing_policy {
                        RoutingPolicy::Smart | RoutingPolicy::FollowProfile => "rule",
                        RoutingPolicy::GlobalProxy => "global",
                        RoutingPolicy::Direct => "direct",
                    };
                    assert_eq!(value["mode"].as_str(), Some(expected_mode));
                    assert_eq!(
                        value["tun"]["enable"].as_bool(),
                        Some(capture_mode == CaptureMode::Tun)
                    );
                    let serialized = serde_yaml_ng::to_string(&value).unwrap();
                    assert_eq!(
                        serialized.contains("GEOSITE,CN,DIRECT"),
                        routing_policy == RoutingPolicy::Smart
                    );
                }
            }
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn custom_geo_rules_and_custom_groups_pass_mihomo_validation_in_follow_profile_mode() {
        use crate::routing_overrides::{CustomGroupKind, CustomProxyGroup, GroupSelector};

        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        let candidate = root.path().join("candidate-overrides.yaml");
        fs::write(
            &generated,
            "proxies:\n  - {name: Node A, type: socks5, server: 127.0.0.1, port: 1080}\nrules:\n  - MATCH,DIRECT\n",
        )
        .unwrap();
        let binary = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("binaries")
            .join("mihomo-x86_64-pc-windows-msvc.exe");
        let routing = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("routing");
        fs::copy(routing.join("GeoSite.dat"), root.path().join("GeoSite.dat")).unwrap();
        fs::copy(
            routing.join("Country.mmdb"),
            root.path().join("Country.mmdb"),
        )
        .unwrap();

        let group_id = Uuid::new_v4();
        let overrides = RoutingOverrideSet {
            schema_version: 1,
            revision: 1,
            groups: vec![CustomProxyGroup {
                id: group_id,
                name: "CustomExit".into(),
                enabled: true,
                kind: CustomGroupKind::Select,
                selectors: vec![GroupSelector::Source("active".into())],
            }],
            rules: vec![
                RuleOverride {
                    id: Uuid::new_v4(),
                    name: "Domain".into(),
                    enabled: true,
                    matcher: RuleMatcher::Domain("example.com".into()),
                    outbound: format!("custom_group:{group_id}"),
                },
                RuleOverride {
                    id: Uuid::new_v4(),
                    name: "Suffix".into(),
                    enabled: true,
                    matcher: RuleMatcher::DomainSuffix("example.org".into()),
                    outbound: "builtin:direct".into(),
                },
                RuleOverride {
                    id: Uuid::new_v4(),
                    name: "Bare IP".into(),
                    enabled: true,
                    matcher: RuleMatcher::IpCidr("1.1.1.1".into()),
                    outbound: "builtin:reject".into(),
                },
                RuleOverride {
                    id: Uuid::new_v4(),
                    name: "GeoSite".into(),
                    enabled: true,
                    matcher: RuleMatcher::GeoSite("cn".into()),
                    outbound: "builtin:direct".into(),
                },
                RuleOverride {
                    id: Uuid::new_v4(),
                    name: "GeoIP".into(),
                    enabled: true,
                    matcher: RuleMatcher::GeoIp("cn".into()),
                    outbound: "builtin:direct".into(),
                },
                RuleOverride {
                    id: Uuid::new_v4(),
                    name: "ProcName".into(),
                    enabled: true,
                    matcher: RuleMatcher::ProcessName("curl.exe".into()),
                    outbound: "builtin:direct".into(),
                },
                RuleOverride {
                    id: Uuid::new_v4(),
                    name: "ProcPath".into(),
                    enabled: true,
                    matcher: RuleMatcher::ProcessPath(r"C:\Tools\app.exe".into()),
                    outbound: "builtin:direct".into(),
                },
            ],
        };
        let settings = NetworkSettings {
            routing_policy: RoutingPolicy::FollowProfile,
            ..NetworkSettings::default()
        };
        RuntimeMaterializer::materialize_with_overrides(
            &generated,
            &candidate,
            &settings,
            &TunSettings::default(),
            "validation-secret",
            &overrides,
        )
        .unwrap();
        let output = Command::new(&binary)
            .args(["-t", "-d", root.path().to_str().unwrap(), "-f"])
            .arg(&candidate)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "mihomo rejected materialized overrides: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let value: serde_yaml_ng::Value =
            serde_yaml_ng::from_slice(&fs::read(&candidate).unwrap()).unwrap();
        assert_eq!(value["geodata-mode"].as_bool(), Some(false));
        assert_eq!(value["geo-auto-update"].as_bool(), Some(false));
    }
}
