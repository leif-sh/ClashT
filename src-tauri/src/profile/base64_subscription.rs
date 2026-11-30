use std::collections::HashMap;

use base64::{
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
    Engine as _,
};
use percent_encoding::percent_decode_str;
use serde_json::Value as JsonValue;
use serde_yaml_ng::{Mapping, Value};
use url::Url;

use super::subscription::MAX_SUBSCRIPTION_BYTES;

pub(crate) fn normalize_subscription_payload(body: &[u8]) -> Result<Vec<u8>, &'static str> {
    if is_mihomo_yaml(body) {
        return Ok(body.to_vec());
    }

    if let Ok(converted) = convert_uri_list(body) {
        return Ok(converted);
    }

    let decoded = decode_base64(body).ok_or("response is neither Mihomo YAML nor Base64")?;
    if decoded.is_empty() || decoded.len() as u64 > MAX_SUBSCRIPTION_BYTES {
        return Err("decoded Base64 subscription is empty or too large");
    }
    if is_mihomo_yaml(&decoded) {
        return Ok(decoded);
    }

    convert_uri_list(&decoded)
}

fn is_mihomo_yaml(body: &[u8]) -> bool {
    let Ok(Value::Mapping(mapping)) = serde_yaml_ng::from_slice(body) else {
        return false;
    };
    ["proxies", "proxy-providers"]
        .into_iter()
        .any(|key| mapping.contains_key(Value::String(key.to_owned())))
}

fn decode_base64(body: &[u8]) -> Option<Vec<u8>> {
    let compact = body
        .iter()
        .copied()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect::<Vec<_>>();
    if compact.is_empty() {
        return None;
    }
    [&STANDARD, &STANDARD_NO_PAD, &URL_SAFE, &URL_SAFE_NO_PAD]
        .into_iter()
        .find_map(|engine| engine.decode(&compact).ok())
}

fn convert_uri_list(decoded: &[u8]) -> Result<Vec<u8>, &'static str> {
    let text =
        std::str::from_utf8(decoded).map_err(|_| "decoded Base64 subscription is not UTF-8")?;
    let mut proxies = Vec::new();
    let mut names = HashMap::<String, usize>::new();

    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut proxy = parse_proxy_uri(line, index + 1)
            .ok_or("decoded Base64 subscription contains an unsupported proxy URI")?;
        make_name_unique(&mut proxy, &mut names);
        proxies.push(Value::Mapping(proxy));
    }

    if proxies.is_empty() {
        return Err("decoded Base64 subscription contains no proxy URIs");
    }
    let mut root = Mapping::new();
    root.insert(key("proxies"), Value::Sequence(proxies));
    root.insert(
        key("rules"),
        Value::Sequence(vec![Value::String("MATCH,GLOBAL".into())]),
    );
    let bytes = serde_yaml_ng::to_string(&Value::Mapping(root))
        .map_err(|_| "decoded Base64 subscription could not be converted")?
        .into_bytes();
    if bytes.len() as u64 > MAX_SUBSCRIPTION_BYTES {
        return Err("converted Base64 subscription is too large");
    }
    Ok(bytes)
}

fn parse_proxy_uri(line: &str, index: usize) -> Option<Mapping> {
    if line.starts_with("ss://") {
        parse_ss(line, index)
    } else if line.starts_with("vmess://") {
        parse_vmess(line, index)
    } else if line.starts_with("vless://") {
        parse_url_proxy(line, "vless", index)
    } else if line.starts_with("trojan://") {
        parse_url_proxy(line, "trojan", index)
    } else if line.starts_with("hysteria2://") || line.starts_with("hy2://") {
        parse_hysteria2(line, index)
    } else if line.starts_with("tuic://") {
        parse_tuic(line, index)
    } else if line.starts_with("socks5://") || line.starts_with("socks://") {
        parse_userinfo_proxy(line, "socks5", index)
    } else if line.starts_with("http://") || line.starts_with("https://") {
        parse_userinfo_proxy(line, "http", index)
    } else {
        None
    }
}

fn parse_tuic(line: &str, index: usize) -> Option<Mapping> {
    let url = Url::parse(line).ok()?;
    let uuid = percent_decode(url.username())?;
    let password = percent_decode(url.password()?)?;
    if uuid.is_empty()
        || password.is_empty()
        || !query_allowed(
            &url,
            &[
                "congestion_control",
                "udp_relay_mode",
                "sni",
                "alpn",
                "allow_insecure",
            ],
        )
    {
        return None;
    }
    let query = url.query_pairs().into_owned().collect::<HashMap<_, _>>();
    let mut proxy = Mapping::new();
    insert(&mut proxy, "name", text(fragment_name(&url, "tuic", index)));
    insert(&mut proxy, "type", text("tuic"));
    insert(&mut proxy, "server", text(url.host_str()?.to_owned()));
    insert(&mut proxy, "port", number(url.port()?));
    insert(&mut proxy, "uuid", text(uuid));
    insert(&mut proxy, "password", text(password));
    copy_query(
        &query,
        &mut proxy,
        "congestion_control",
        "congestion-controller",
    );
    copy_query(&query, &mut proxy, "udp_relay_mode", "udp-relay-mode");
    copy_query(&query, &mut proxy, "sni", "sni");
    if query
        .get("allow_insecure")
        .is_some_and(|value| value == "1" || value.eq_ignore_ascii_case("true"))
    {
        insert(&mut proxy, "skip-cert-verify", Value::Bool(true));
    }
    Some(proxy)
}

fn parse_userinfo_proxy(line: &str, protocol: &str, index: usize) -> Option<Mapping> {
    let url = Url::parse(line).ok()?;
    if !query_allowed(&url, &["tls", "sni", "skip-cert-verify"]) {
        return None;
    }
    let username = percent_decode(url.username())?;
    let password = url.password().and_then(percent_decode);
    if username.is_empty() && password.is_some() {
        return None;
    }
    let mut proxy = Mapping::new();
    insert(
        &mut proxy,
        "name",
        text(fragment_name(&url, protocol, index)),
    );
    insert(&mut proxy, "type", text(protocol));
    insert(&mut proxy, "server", text(url.host_str()?.to_owned()));
    insert(&mut proxy, "port", number(url.port()?));
    if !username.is_empty() {
        insert(&mut proxy, "username", text(username));
    }
    if let Some(password) = password.filter(|value| !value.is_empty()) {
        insert(&mut proxy, "password", text(password));
    }
    if line.starts_with("https://") {
        insert(&mut proxy, "tls", Value::Bool(true));
    }
    Some(proxy)
}

fn query_allowed(url: &Url, allowed: &[&str]) -> bool {
    url.query_pairs()
        .all(|(key, _)| allowed.contains(&key.as_ref()))
}

fn fragment_name(url: &Url, protocol: &str, index: usize) -> String {
    url.fragment()
        .and_then(percent_decode)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| format!("{protocol}-{index}"))
}

fn parse_ss(line: &str, index: usize) -> Option<Mapping> {
    let (without_fragment, fragment) = split_fragment(line);
    let payload = without_fragment.strip_prefix("ss://")?;
    let mut proxy = Mapping::new();
    let (cipher, password, server, port) = if payload.contains('@') {
        let url = Url::parse(without_fragment).ok()?;
        if url.query_pairs().any(|(key, _)| key == "plugin") {
            return None;
        }
        let userinfo = payload.split_once('@')?.0;
        let credentials = decode_ss_credentials(userinfo)?;
        let (cipher, password) = credentials.split_once(':')?;
        (
            cipher.to_owned(),
            password.to_owned(),
            url.host_str()?.to_owned(),
            url.port()?,
        )
    } else {
        let decoded = decode_base64(payload.as_bytes())?;
        let decoded = std::str::from_utf8(&decoded).ok()?;
        let (credentials, endpoint) = decoded.rsplit_once('@')?;
        let (cipher, password) = credentials.split_once(':')?;
        let endpoint = Url::parse(&format!("ss://{endpoint}")).ok()?;
        (
            cipher.to_owned(),
            password.to_owned(),
            endpoint.host_str()?.to_owned(),
            endpoint.port()?,
        )
    };

    insert(
        &mut proxy,
        "name",
        text(name_or_default(fragment, "ss", index)),
    );
    insert(&mut proxy, "type", text("ss"));
    insert(&mut proxy, "server", text(server));
    insert(&mut proxy, "port", number(port));
    insert(&mut proxy, "cipher", text(cipher));
    insert(&mut proxy, "password", text(password));
    insert(&mut proxy, "udp", Value::Bool(true));
    Some(proxy)
}

fn decode_ss_credentials(userinfo: &str) -> Option<String> {
    let decoded = percent_decode(userinfo)?;
    if decoded.contains(':') {
        return Some(decoded);
    }
    let bytes = decode_base64(decoded.as_bytes())?;
    String::from_utf8(bytes).ok()
}

fn parse_vmess(line: &str, index: usize) -> Option<Mapping> {
    let encoded = line.strip_prefix("vmess://")?;
    let decoded = decode_base64(encoded.as_bytes())?;
    let value: JsonValue = serde_json::from_slice(&decoded).ok()?;
    let object = value.as_object()?;
    let server = json_string(object.get("add")?)?;
    let port = json_u16(object.get("port")?)?;
    let uuid = json_string(object.get("id")?)?;
    let mut proxy = Mapping::new();

    insert(
        &mut proxy,
        "name",
        text(
            object
                .get("ps")
                .and_then(JsonValue::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("vmess-{index}")),
        ),
    );
    insert(&mut proxy, "type", text("vmess"));
    insert(&mut proxy, "server", text(server));
    insert(&mut proxy, "port", number(port));
    insert(&mut proxy, "uuid", text(uuid));
    insert(
        &mut proxy,
        "alterId",
        Value::Number(object.get("aid").and_then(json_u64).unwrap_or(0).into()),
    );
    insert(
        &mut proxy,
        "cipher",
        text(
            object
                .get("scy")
                .and_then(JsonValue::as_str)
                .filter(|value| !value.is_empty())
                .unwrap_or("auto"),
        ),
    );
    apply_transport_from_json(&mut proxy, object);
    insert(&mut proxy, "udp", Value::Bool(true));
    Some(proxy)
}

fn parse_url_proxy(line: &str, protocol: &str, index: usize) -> Option<Mapping> {
    let url = Url::parse(line).ok()?;
    let server = url.host_str()?.to_owned();
    let port = url.port()?;
    let credential = percent_decode(url.username())?;
    if credential.is_empty() {
        return None;
    }
    let query = url.query_pairs().into_owned().collect::<HashMap<_, _>>();
    let name = url
        .fragment()
        .and_then(percent_decode)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| format!("{protocol}-{index}"));
    let mut proxy = Mapping::new();
    insert(&mut proxy, "name", text(name));
    insert(&mut proxy, "type", text(protocol));
    insert(&mut proxy, "server", text(server));
    insert(&mut proxy, "port", number(port));
    insert(
        &mut proxy,
        if protocol == "vless" {
            "uuid"
        } else {
            "password"
        },
        text(credential),
    );

    if protocol == "vless" {
        insert(
            &mut proxy,
            "encryption",
            text(
                query
                    .get("encryption")
                    .map(String::as_str)
                    .unwrap_or("none"),
            ),
        );
        copy_query(&query, &mut proxy, "flow", "flow");
    }
    apply_transport_from_query(&mut proxy, &query);
    insert(&mut proxy, "udp", Value::Bool(true));
    Some(proxy)
}

fn parse_hysteria2(line: &str, index: usize) -> Option<Mapping> {
    let url = Url::parse(line).ok()?;
    let server = url.host_str()?.to_owned();
    let port = url.port()?;
    let password = percent_decode(url.username())?;
    if password.is_empty() {
        return None;
    }
    let query = url.query_pairs().into_owned().collect::<HashMap<_, _>>();
    let name = url
        .fragment()
        .and_then(percent_decode)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| format!("hysteria2-{index}"));
    let mut proxy = Mapping::new();

    insert(&mut proxy, "name", text(name));
    insert(&mut proxy, "type", text("hysteria2"));
    insert(&mut proxy, "server", text(server));
    insert(&mut proxy, "port", number(port));
    insert(&mut proxy, "password", text(password));
    copy_first_query(&query, &mut proxy, &["sni", "peer"], "sni");
    copy_first_query(&query, &mut proxy, &["mport", "ports"], "ports");
    copy_first_query(
        &query,
        &mut proxy,
        &["hop-interval", "hopInterval"],
        "hop-interval",
    );
    copy_first_query(&query, &mut proxy, &["upmbps", "up"], "up");
    copy_first_query(&query, &mut proxy, &["downmbps", "down"], "down");
    copy_first_query(&query, &mut proxy, &["obfs"], "obfs");
    copy_first_query(
        &query,
        &mut proxy,
        &["obfs-password", "obfsParam"],
        "obfs-password",
    );
    copy_first_query(
        &query,
        &mut proxy,
        &["pinSHA256", "fingerprint"],
        "fingerprint",
    );
    if query
        .get("insecure")
        .or_else(|| query.get("allowInsecure"))
        .is_some_and(|value| value == "1" || value.eq_ignore_ascii_case("true"))
    {
        insert(&mut proxy, "skip-cert-verify", Value::Bool(true));
    }
    if let Some(alpn) = query.get("alpn").filter(|value| !value.is_empty()) {
        let protocols = alpn
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(text)
            .collect::<Vec<_>>();
        if !protocols.is_empty() {
            insert(&mut proxy, "alpn", Value::Sequence(protocols));
        }
    }
    Some(proxy)
}

fn apply_transport_from_json(proxy: &mut Mapping, object: &serde_json::Map<String, JsonValue>) {
    let network = object
        .get("net")
        .and_then(JsonValue::as_str)
        .filter(|value| !value.is_empty())
        .unwrap_or("tcp");
    if network != "tcp" {
        insert(proxy, "network", text(network));
    }
    let tls = object
        .get("tls")
        .and_then(JsonValue::as_str)
        .is_some_and(|value| !value.is_empty() && value != "none");
    if tls {
        insert(proxy, "tls", Value::Bool(true));
    }
    if let Some(servername) = object
        .get("sni")
        .and_then(JsonValue::as_str)
        .filter(|value| !value.is_empty())
    {
        insert(proxy, "servername", text(servername));
    }
    if object
        .get("allowInsecure")
        .and_then(json_bool)
        .unwrap_or(false)
    {
        insert(proxy, "skip-cert-verify", Value::Bool(true));
    }
    if network == "ws" {
        let mut options = Mapping::new();
        if let Some(path) = object
            .get("path")
            .and_then(JsonValue::as_str)
            .filter(|value| !value.is_empty())
        {
            insert(&mut options, "path", text(path));
        }
        if let Some(host) = object
            .get("host")
            .and_then(JsonValue::as_str)
            .filter(|value| !value.is_empty())
        {
            let mut headers = Mapping::new();
            insert(&mut headers, "Host", text(host));
            insert(&mut options, "headers", Value::Mapping(headers));
        }
        if !options.is_empty() {
            insert(proxy, "ws-opts", Value::Mapping(options));
        }
    } else if network == "grpc" {
        if let Some(service) = object
            .get("path")
            .and_then(JsonValue::as_str)
            .filter(|value| !value.is_empty())
        {
            let mut options = Mapping::new();
            insert(&mut options, "grpc-service-name", text(service));
            insert(proxy, "grpc-opts", Value::Mapping(options));
        }
    }
}

fn apply_transport_from_query(proxy: &mut Mapping, query: &HashMap<String, String>) {
    let network = query.get("type").map(String::as_str).unwrap_or("tcp");
    if network != "tcp" {
        insert(proxy, "network", text(network));
    }
    match query.get("security").map(String::as_str) {
        Some("tls") | Some("reality") => insert(proxy, "tls", Value::Bool(true)),
        _ => {}
    }
    copy_query(query, proxy, "sni", "servername");
    copy_query(query, proxy, "fp", "client-fingerprint");
    if query
        .get("allowInsecure")
        .or_else(|| query.get("insecure"))
        .is_some_and(|value| value == "1" || value.eq_ignore_ascii_case("true"))
    {
        insert(proxy, "skip-cert-verify", Value::Bool(true));
    }
    if network == "ws" {
        let mut options = Mapping::new();
        copy_query(query, &mut options, "path", "path");
        if let Some(host) = query.get("host").filter(|value| !value.is_empty()) {
            let mut headers = Mapping::new();
            insert(&mut headers, "Host", text(host));
            insert(&mut options, "headers", Value::Mapping(headers));
        }
        if !options.is_empty() {
            insert(proxy, "ws-opts", Value::Mapping(options));
        }
    } else if network == "grpc" {
        let service = query
            .get("serviceName")
            .or_else(|| query.get("path"))
            .filter(|value| !value.is_empty());
        if let Some(service) = service {
            let mut options = Mapping::new();
            insert(&mut options, "grpc-service-name", text(service));
            insert(proxy, "grpc-opts", Value::Mapping(options));
        }
    }
    if query
        .get("security")
        .is_some_and(|value| value == "reality")
    {
        let mut options = Mapping::new();
        copy_query(query, &mut options, "pbk", "public-key");
        copy_query(query, &mut options, "sid", "short-id");
        if !options.is_empty() {
            insert(proxy, "reality-opts", Value::Mapping(options));
        }
    }
}

fn make_name_unique(proxy: &mut Mapping, names: &mut HashMap<String, usize>) {
    let name_key = key("name");
    let Some(Value::String(name)) = proxy.get(&name_key).cloned() else {
        return;
    };
    let count = names.entry(name.clone()).or_default();
    *count += 1;
    if *count > 1 {
        proxy.insert(name_key, text(format!("{name} ({count})")));
    }
}

fn split_fragment(value: &str) -> (&str, Option<String>) {
    match value.split_once('#') {
        Some((body, fragment)) => (body, percent_decode(fragment)),
        None => (value, None),
    }
}

fn name_or_default(name: Option<String>, protocol: &str, index: usize) -> String {
    name.filter(|value| !value.is_empty())
        .unwrap_or_else(|| format!("{protocol}-{index}"))
}

fn percent_decode(value: &str) -> Option<String> {
    percent_decode_str(value)
        .decode_utf8()
        .ok()
        .map(|value| value.into_owned())
}

fn json_string(value: &JsonValue) -> Option<String> {
    value
        .as_str()
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn json_u16(value: &JsonValue) -> Option<u16> {
    json_u64(value).and_then(|value| u16::try_from(value).ok())
}

fn json_u64(value: &JsonValue) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str()?.parse::<u64>().ok())
}

fn json_bool(value: &JsonValue) -> Option<bool> {
    value.as_bool().or_else(|| match value.as_str()? {
        "1" | "true" => Some(true),
        "0" | "false" => Some(false),
        _ => None,
    })
}

fn copy_query(
    query: &HashMap<String, String>,
    target: &mut Mapping,
    source: &str,
    destination: &str,
) {
    if let Some(value) = query.get(source).filter(|value| !value.is_empty()) {
        insert(target, destination, text(value));
    }
}

fn copy_first_query(
    query: &HashMap<String, String>,
    target: &mut Mapping,
    sources: &[&str],
    destination: &str,
) {
    if let Some(value) = sources
        .iter()
        .find_map(|source| query.get(*source))
        .filter(|value| !value.is_empty())
    {
        insert(target, destination, text(value));
    }
}

fn insert(mapping: &mut Mapping, name: &str, value: Value) {
    mapping.insert(key(name), value);
}

fn key(value: &str) -> Value {
    text(value)
}

fn text(value: impl Into<String>) -> Value {
    Value::String(value.into())
}

fn number(value: u16) -> Value {
    Value::Number(value.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_mihomo_yaml_and_decodes_base64_wrapped_yaml() {
        let yaml = b"proxies:\n  - name: direct\n    type: direct\n";
        assert_eq!(normalize_subscription_payload(yaml).unwrap(), yaml);

        let encoded = STANDARD.encode(yaml);
        assert_eq!(
            normalize_subscription_payload(encoded.as_bytes()).unwrap(),
            yaml
        );
    }

    #[test]
    fn converts_common_base64_proxy_uris_to_mihomo_yaml() {
        let vmess = STANDARD.encode(
            br#"{"v":"2","ps":"VMess","add":"vm.example.com","port":"443","id":"00000000-0000-0000-0000-000000000001","aid":"0","scy":"auto","net":"ws","host":"cdn.example.com","path":"/ws","tls":"tls","sni":"vm.example.com"}"#,
        );
        let lines = format!(
            "ss://{}@ss.example.com:8388#SS\nvmess://{vmess}\nvless://00000000-0000-0000-0000-000000000002@vl.example.com:443?security=reality&type=tcp&sni=vl.example.com&fp=chrome&pbk=public&sid=01#VLESS\ntrojan://secret@tr.example.com:443?security=tls&type=grpc&sni=tr.example.com&serviceName=proxy#Trojan",
            STANDARD.encode("aes-256-gcm:password")
        );
        let encoded = STANDARD.encode(lines);
        let normalized = normalize_subscription_payload(encoded.as_bytes()).unwrap();
        let document: Value = serde_yaml_ng::from_slice(&normalized).unwrap();
        let proxies = document["proxies"].as_sequence().unwrap();

        assert_eq!(proxies.len(), 4);
        assert_eq!(proxies[0]["type"], text("ss"));
        assert_eq!(proxies[1]["network"], text("ws"));
        assert_eq!(proxies[2]["reality-opts"]["public-key"], text("public"));
        assert_eq!(proxies[3]["grpc-opts"]["grpc-service-name"], text("proxy"));
    }

    #[test]
    fn rejects_non_base64_and_unsupported_uri_lists() {
        assert_eq!(
            normalize_subscription_payload(b"<html>not a subscription</html>"),
            Err("response is neither Mihomo YAML nor Base64")
        );
        let encoded = STANDARD.encode("unknown://user:pass@example.com:1080");
        assert_eq!(
            normalize_subscription_payload(encoded.as_bytes()),
            Err("decoded Base64 subscription contains an unsupported proxy URI")
        );
    }

    #[test]
    fn makes_duplicate_proxy_names_unique() {
        let credential = STANDARD.encode("aes-128-gcm:secret");
        let lines = format!(
            "ss://{credential}@one.example.com:443#Same\nss://{credential}@two.example.com:443#Same"
        );
        let normalized = normalize_subscription_payload(STANDARD.encode(lines).as_bytes()).unwrap();
        let document: Value = serde_yaml_ng::from_slice(&normalized).unwrap();
        let proxies = document["proxies"].as_sequence().unwrap();

        assert_eq!(proxies[0]["name"], text("Same"));
        assert_eq!(proxies[1]["name"], text("Same (2)"));
    }

    #[test]
    fn converts_mixed_hysteria2_and_vless_subscription() {
        let lines = "hysteria2://secret@hy.example.com:443?sni=hy.example.com&insecure=1&obfs=salamander&obfs-password=mask&upmbps=30&downmbps=200#HY2\nvless://00000000-0000-0000-0000-000000000002@vl.example.com:443?security=tls&type=ws&sni=vl.example.com&path=%2Fws#VLESS";
        let normalized = normalize_subscription_payload(STANDARD.encode(lines).as_bytes()).unwrap();
        let document: Value = serde_yaml_ng::from_slice(&normalized).unwrap();
        let proxies = document["proxies"].as_sequence().unwrap();

        assert_eq!(proxies.len(), 2);
        assert_eq!(proxies[0]["type"], text("hysteria2"));
        assert_eq!(proxies[0]["password"], text("secret"));
        assert_eq!(proxies[0]["obfs"], text("salamander"));
        assert_eq!(proxies[0]["obfs-password"], text("mask"));
        assert_eq!(proxies[0]["skip-cert-verify"], Value::Bool(true));
        assert_eq!(proxies[1]["type"], text("vless"));
    }

    #[test]
    fn converts_tuic_socks5_and_authenticated_http_uris() {
        let lines = "tuic://00000000-0000-0000-0000-000000000003:secret@tuic.example.com:443?sni=tuic.example.com&allow_insecure=true#TUIC\nsocks5://user:pass@socks.example.com:1080#SOCKS\nhttps://user:pass@http.example.com:8443#HTTP";
        let normalized = normalize_subscription_payload(lines.as_bytes()).unwrap();
        let document: Value = serde_yaml_ng::from_slice(&normalized).unwrap();
        let proxies = document["proxies"].as_sequence().unwrap();

        assert_eq!(proxies.len(), 3);
        assert_eq!(proxies[0]["type"], text("tuic"));
        assert_eq!(
            proxies[0]["uuid"],
            text("00000000-0000-0000-0000-000000000003")
        );
        assert_eq!(proxies[0]["skip-cert-verify"], Value::Bool(true));
        assert_eq!(proxies[1]["type"], text("socks5"));
        assert_eq!(proxies[1]["username"], text("user"));
        assert_eq!(proxies[2]["type"], text("http"));
        assert_eq!(proxies[2]["tls"], Value::Bool(true));
    }

    #[test]
    fn rejects_unknown_query_fields_for_new_uri_protocols() {
        assert!(normalize_subscription_payload(
            b"tuic://id:secret@example.com:443?unexpected=value"
        )
        .is_err());
        assert!(normalize_subscription_payload(
            b"socks5://user:pass@example.com:1080?unexpected=value"
        )
        .is_err());
    }

    #[test]
    fn converted_uri_list_includes_default_match_global_rule() {
        let lines = "socks5://user:pass@socks.example.com:1080#SOCKS";
        let normalized = normalize_subscription_payload(STANDARD.encode(lines).as_bytes()).unwrap();
        let document: Value = serde_yaml_ng::from_slice(&normalized).unwrap();
        let rules = document["rules"]
            .as_sequence()
            .unwrap()
            .iter()
            .map(|rule| rule.as_str().unwrap())
            .collect::<Vec<_>>();

        assert_eq!(rules, ["MATCH,GLOBAL"]);
        assert!(document.get("proxy-groups").is_none());
    }
}
