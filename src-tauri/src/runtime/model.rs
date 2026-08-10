use std::{collections::HashSet, net::IpAddr};

use serde::{Deserialize, Serialize};
use url::Url;

use crate::proxy::RuntimeMode;

pub(crate) const NETWORK_SETTINGS_VERSION: u16 = 3;
pub(crate) const DNS_SETTINGS_VERSION: u16 = 1;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DnsSource {
    FollowProfile,
    #[default]
    Managed,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DnsEnhancedMode {
    #[default]
    FakeIp,
    RedirHost,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DnsServer {
    pub id: String,
    pub endpoint: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DnsHost {
    pub domain: String,
    pub address: IpAddr,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DnsSettings {
    pub schema_version: u16,
    pub source: DnsSource,
    pub ipv6: bool,
    pub enhanced_mode: DnsEnhancedMode,
    pub ecs: Option<String>,
    pub cache_ttl: Option<u32>,
    pub bootstrap: Vec<DnsServer>,
    pub direct: Vec<DnsServer>,
    pub proxy: Vec<DnsServer>,
    pub final_servers: Vec<DnsServer>,
    pub hosts: Vec<DnsHost>,
    pub fake_ip_filters: Vec<String>,
}

impl Default for DnsSettings {
    fn default() -> Self {
        let servers = |values: &[(&str, &str)]| {
            values
                .iter()
                .map(|(id, endpoint)| DnsServer {
                    id: (*id).into(),
                    endpoint: (*endpoint).into(),
                })
                .collect()
        };
        Self {
            schema_version: DNS_SETTINGS_VERSION,
            // v2 implicitly followed profile DNS unless Smart routing or TUN required a managed policy.
            source: DnsSource::FollowProfile,
            ipv6: false,
            enhanced_mode: DnsEnhancedMode::FakeIp,
            ecs: None,
            cache_ttl: None,
            bootstrap: servers(&[
                ("bootstrap-aliyun", "223.5.5.5"),
                ("bootstrap-dnspod", "119.29.29.29"),
            ]),
            direct: servers(&[
                ("direct-aliyun", "https://dns.alidns.com/dns-query"),
                ("direct-dnspod", "https://doh.pub/dns-query"),
            ]),
            proxy: servers(&[
                ("proxy-cloudflare", "https://1.1.1.1/dns-query"),
                ("proxy-google", "https://8.8.8.8/dns-query"),
            ]),
            final_servers: servers(&[
                ("final-cloudflare", "https://1.1.1.1/dns-query"),
                ("final-google", "https://8.8.8.8/dns-query"),
            ]),
            hosts: Vec::new(),
            fake_ip_filters: Vec::new(),
        }
    }
}

impl DnsSettings {
    pub(crate) fn validate(&self) -> bool {
        if self.schema_version != DNS_SETTINGS_VERSION
            || self.hosts.len() > 128
            || self.fake_ip_filters.len() > 128
            || self
                .cache_ttl
                .is_some_and(|ttl| !(30..=86_400).contains(&ttl))
            || self.ecs.as_deref().is_some_and(|value| !valid_ecs(value))
        {
            return false;
        }
        let groups = [
            &self.bootstrap,
            &self.direct,
            &self.proxy,
            &self.final_servers,
        ];
        let mut ids = HashSet::new();
        if groups.iter().any(|group| {
            group.is_empty()
                || group.len() > 8
                || group.iter().any(|server| {
                    server.id.is_empty()
                        || server.id.len() > 64
                        || !server
                            .id
                            .chars()
                            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
                        || !ids.insert(server.id.as_str())
                        || !valid_dns_endpoint(&server.endpoint)
                })
        }) {
            return false;
        }
        self.hosts.iter().all(|host| valid_domain(&host.domain))
            && self.fake_ip_filters.iter().all(|value| {
                !value.is_empty()
                    && value.len() <= 253
                    && !value.contains(',')
                    && !value.chars().any(char::is_control)
            })
    }
}

fn valid_dns_endpoint(value: &str) -> bool {
    if value.is_empty() || value.len() > 512 || value.chars().any(char::is_control) {
        return false;
    }
    if !value.contains("://") {
        return value.parse::<IpAddr>().is_ok() || value.parse::<std::net::SocketAddr>().is_ok();
    }
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    if !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.query().is_some_and(|query| query.len() > 256)
    {
        return false;
    }
    match url.scheme() {
        "https" => url.host().is_some() && !url.path().is_empty(),
        "tls" => url.host().is_some(),
        "udp" | "tcp" => url
            .host_str()
            .is_some_and(|host| host.parse::<IpAddr>().is_ok()),
        _ => false,
    }
}

fn valid_ecs(value: &str) -> bool {
    let Some((address, prefix)) = value.split_once('/') else {
        return false;
    };
    match (address.parse::<IpAddr>(), prefix.parse::<u8>()) {
        (Ok(IpAddr::V4(_)), Ok(prefix)) => prefix <= 32,
        (Ok(IpAddr::V6(_)), Ok(prefix)) => prefix <= 128,
        _ => false,
    }
}

fn valid_domain(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 253
        && value.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '*')
        })
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RoutingPolicy {
    #[default]
    Smart,
    FollowProfile,
    GlobalProxy,
    Direct,
}

impl RoutingPolicy {
    pub(crate) const fn mihomo_mode(self) -> RuntimeMode {
        match self {
            Self::Smart | Self::FollowProfile => RuntimeMode::Rule,
            Self::GlobalProxy => RuntimeMode::Global,
            Self::Direct => RuntimeMode::Direct,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NetworkSettings {
    pub(crate) schema_version: u16,
    pub(crate) routing_policy: RoutingPolicy,
    pub(crate) allow_lan: bool,
    pub(crate) bypass: Vec<String>,
    pub(crate) dns: DnsSettings,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        Self {
            schema_version: NETWORK_SETTINGS_VERSION,
            routing_policy: RoutingPolicy::Smart,
            allow_lan: false,
            bypass: vec!["localhost".into(), "127.*".into(), "<local>".into()],
            dns: DnsSettings::default(),
        }
    }
}

impl NetworkSettings {
    pub(crate) fn validate(&self) -> bool {
        self.schema_version == NETWORK_SETTINGS_VERSION
            && self.bypass.len() <= 128
            && self.bypass.iter().all(|entry| {
                !entry.is_empty()
                    && entry.chars().count() <= 255
                    && !entry.contains(';')
                    && !entry.chars().any(char::is_control)
            })
            && self.bypass.iter().map(String::len).sum::<usize>() <= 4096
            && self.dns.validate()
    }

    pub(crate) fn set_bypass(
        &mut self,
        entries: Vec<String>,
    ) -> Result<(), crate::error::AppError> {
        self.bypass = crate::system_proxy::normalize_bypass(entries)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{DnsServer, DnsSettings};

    #[test]
    fn dns_endpoints_are_protocol_bounded_and_ids_are_unique() {
        let mut settings = DnsSettings::default();
        assert!(settings.validate());

        settings.bootstrap.push(DnsServer {
            id: "bootstrap-aliyun".into(),
            endpoint: "https://example.com/dns-query".into(),
        });
        assert!(!settings.validate());

        settings.bootstrap.pop();
        settings.bootstrap[0].endpoint = "http://127.0.0.1/admin".into();
        assert!(!settings.validate());
        settings.bootstrap[0].endpoint = "https://user@example.com/dns-query".into();
        assert!(!settings.validate());
        settings.bootstrap[0].endpoint = "tcp://dns.example.com:53".into();
        assert!(!settings.validate());
    }

    #[test]
    fn dns_limits_cover_ecs_ttl_hosts_and_filters() {
        let mut settings = DnsSettings {
            ecs: Some("203.0.113.0/24".into()),
            cache_ttl: Some(300),
            ..DnsSettings::default()
        };
        assert!(settings.validate());
        settings.ecs = Some("203.0.113.0/99".into());
        assert!(!settings.validate());
        settings.ecs = None;
        settings.cache_ttl = Some(29);
        assert!(!settings.validate());
        settings.cache_ttl = None;
        settings.fake_ip_filters = vec!["safe.example".into(); 129];
        assert!(!settings.validate());
    }
}
