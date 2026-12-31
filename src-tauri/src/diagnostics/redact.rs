use crate::config::Config;

pub(crate) fn redact(text: &str, cfg: &Config, tailnet_domain: Option<&str>) -> String {
    let text = redact_home(text);
    let text = redact_configured(&text, cfg);
    let text = redact_ipv4(&text);
    let text = redact_ipv6(&text);
    let text = match tailnet_domain {
        Some(domain) => redact_domain(&text, domain),
        None => text,
    };
    redact_magicdns(&text)
}

pub(crate) fn tailnet_domain(dns_name: &str) -> Option<String> {
    let name = dns_name.trim().trim_end_matches('.');
    let (_, domain) = name.split_once('.')?;
    let domain = domain.to_ascii_lowercase();
    if domain.is_empty() || domain == "ts.net" || domain.ends_with(".ts.net") {
        return None;
    }
    Some(domain)
}

fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-'
}

fn redact_configured(text: &str, cfg: &Config) -> String {
    match cfg
        .handle
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(handle) => text.replace(handle, "<handle>"),
        None => text.to_string(),
    }
}

fn redact_home(text: &str) -> String {
    let Some(home) = crate::env::home_dir() else {
        return text.to_string();
    };
    let home = home.to_string_lossy();
    if home.is_empty() {
        return text.to_string();
    }
    text.replace(home.as_ref(), "~")
}

fn redact_ipv4(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut token = String::new();
    for ch in text.chars() {
        if ch.is_ascii_digit() || ch == '.' {
            token.push(ch);
        } else {
            push_redacted_token(&mut token, &mut out);
            out.push(ch);
        }
    }
    push_redacted_token(&mut token, &mut out);
    out
}

fn push_redacted_token(token: &mut String, out: &mut String) {
    if token.is_empty() {
        return;
    }
    if token.parse::<std::net::Ipv4Addr>().is_ok() {
        out.push_str("100.x.x.x");
    } else {
        out.push_str(token);
    }
    token.clear();
}

fn redact_ipv6(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut token = String::new();
    for ch in text.chars() {
        if ch.is_ascii_hexdigit() || ch == ':' {
            token.push(ch);
        } else {
            push_redacted_ipv6_token(&mut token, &mut out);
            out.push(ch);
        }
    }
    push_redacted_ipv6_token(&mut token, &mut out);
    out
}

fn push_redacted_ipv6_token(token: &mut String, out: &mut String) {
    if token.is_empty() {
        return;
    }
    if token.contains(':') && token.parse::<std::net::Ipv6Addr>().is_ok() {
        out.push_str("fdxx::x");
    } else {
        out.push_str(token);
    }
    token.clear();
}

fn redact_magicdns(text: &str) -> String {
    redact_names(text, "ts.net", "example-tailnet.ts.net")
}

fn redact_domain(text: &str, domain: &str) -> String {
    redact_names(text, domain, "example-tailnet.ts.net")
}

fn redact_names(text: &str, domain: &str, replacement: &str) -> String {
    let suffix = format!(".{}", domain.to_ascii_lowercase());
    let lower = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut from = 0;
    while let Some(found) = lower[from..].find(&suffix) {
        let index = from + found;
        let mut end = index + suffix.len();
        if end < bytes.len() && is_name_byte(bytes[end]) {
            from = index + 1;
            continue;
        }
        let mut start = index;
        while start > copied && (is_name_byte(bytes[start - 1]) || bytes[start - 1] == b'.') {
            start -= 1;
        }
        if start == index {
            from = index + 1;
            continue;
        }
        if end < bytes.len()
            && bytes[end] == b'.'
            && !bytes.get(end + 1).copied().is_some_and(is_name_byte)
        {
            end += 1;
        }
        out.push_str(&text[copied..start]);
        out.push_str(replacement);
        copied = end;
        from = end;
    }
    out.push_str(&text[copied..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_ipv4_addresses() {
        assert_eq!(
            redact_ipv4("connected to 100.64.0.2:41641 via 192.0.2.101"),
            "connected to 100.x.x.x:41641 via 100.x.x.x"
        );
    }

    #[test]
    fn redacts_ipv6_addresses() {
        assert_eq!(
            redact_ipv6("via [fd7a:115c:a1e0::f801:3fab]:41641 at 12:34:56"),
            "via [fdxx::x]:41641 at 12:34:56"
        );
    }

    #[test]
    fn redacts_magicdns_names() {
        assert_eq!(
            redact_magicdns(
                "self mac-host.example-tailnet.ts.net. peer windows-host.example-tailnet.ts.net."
            ),
            "self example-tailnet.ts.net peer example-tailnet.ts.net"
        );
    }

    #[test]
    fn redacts_names_under_a_custom_tailnet_domain() {
        assert_eq!(
            redact_domain(
                "self mac-host.cabinet.example. peer windows-host.Cabinet.Example, ok",
                "cabinet.example"
            ),
            "self example-tailnet.ts.net peer example-tailnet.ts.net, ok"
        );
    }

    #[test]
    fn leaves_names_that_only_contain_the_domain_alone() {
        assert_eq!(
            redact_domain(
                "com.the-cabinet.helper and cabinet.examples",
                "cabinet.example"
            ),
            "com.the-cabinet.helper and cabinet.examples"
        );
    }

    #[test]
    fn finds_the_tailnet_domain_from_this_machines_name() {
        assert_eq!(
            tailnet_domain("mac-host.cabinet.example."),
            Some("cabinet.example".to_string())
        );
        assert_eq!(tailnet_domain("mac-host.example-tailnet.ts.net."), None);
        assert_eq!(tailnet_domain("mac-host"), None);
    }

    #[test]
    fn redact_uses_the_tailnet_domain() {
        let cfg = Config::default();
        assert_eq!(
            redact(
                "peer windows-host.cabinet.example",
                &cfg,
                Some("cabinet.example")
            ),
            "peer example-tailnet.ts.net"
        );
    }

    #[test]
    fn redacts_the_configured_handle() {
        let cfg = Config {
            handle: Some("player-one".into()),
            ..Config::default()
        };
        assert_eq!(redact_configured("hi player-one", &cfg), "hi <handle>");
    }

    #[test]
    fn leaves_version_like_tokens_alone() {
        assert_eq!(redact_ipv4("v1.0.0.03 GIT6bb3167"), "v1.0.0.03 GIT6bb3167");
        assert_eq!(redact_ipv4("RetroArch 1.22.2"), "RetroArch 1.22.2");
    }
}
