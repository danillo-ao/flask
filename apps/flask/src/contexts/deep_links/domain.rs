//! Domínio da validação local de deep links (SPEC-0014). Rust puro: sem relógio, sem I/O.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Platform {
    Android,
    Ios,
}

/// A URL the project declares to open the app. `path_pattern` is `*` when none is declared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeepLink {
    pub platform: Platform,
    pub variant: String,
    pub scheme: String,
    pub host: String,
    pub path_pattern: String,
    /// Android only.
    pub auto_verify: Option<bool>,
}

/// One `deeplinks` entry of `--output-app-link-settings`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AndroidIntentLink {
    pub scheme: String,
    pub host: String,
    pub path: Option<String>,
    pub has_auto_verify: bool,
    pub has_default_category: bool,
    pub has_browsable_category: bool,
}

/// `--output-universal-link-settings`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IosLinkSettings {
    pub team_identifier: Option<String>,
    pub associated_domains: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeepLinkRule {
    NotHttps,
    MissingAutoVerify,
    MissingBrowsable,
    MissingApplinksPrefix,
    NoTeamId,
    WildcardHost,
}

impl DeepLinkRule {
    pub fn code(self) -> &'static str {
        match self {
            Self::NotHttps => "not-https",
            Self::MissingAutoVerify => "missing-autoverify",
            Self::MissingBrowsable => "missing-browsable",
            Self::MissingApplinksPrefix => "missing-applinks-prefix",
            Self::NoTeamId => "no-team-id",
            Self::WildcardHost => "wildcard-host",
        }
    }

    pub fn severity(self) -> Severity {
        if self == Self::WildcardHost { Severity::Warning } else { Severity::Error }
    }

    /// What is wrong, for the selected link's panel.
    pub fn explanation(self) -> &'static str {
        match self {
            Self::NotHttps => "App Links só são verificados com https; um link http abre no navegador.",
            Self::MissingAutoVerify => "Sem autoVerify o Android não verifica o domínio e mostra o seletor de apps.",
            Self::MissingBrowsable => {
                "Sem as categorias BROWSABLE e DEFAULT o link não é entregue ao app a partir do navegador."
            }
            Self::MissingApplinksPrefix => "Domínios associados precisam do prefixo applinks: para Universal Links.",
            Self::NoTeamId => "Sem Team ID o iOS não consegue associar o app ao arquivo do domínio.",
            Self::WildcardHost => "*. cobre só subdomínios; o domínio raiz precisa de uma entrada própria.",
        }
    }

    /// The snippet to fix it.
    pub fn fix(self) -> &'static str {
        match self {
            Self::NotHttps => "<data android:scheme=\"https\" … />",
            Self::MissingAutoVerify => "<intent-filter android:autoVerify=\"true\">",
            Self::MissingBrowsable => {
                "<category android:name=\"android.intent.category.DEFAULT\"/>\n<category android:name=\"android.intent.category.BROWSABLE\"/>"
            }
            Self::MissingApplinksPrefix => "applinks:example.com",
            Self::NoTeamId => "DEVELOPMENT_TEAM = <seu Team ID> (Signing & Capabilities no Xcode)",
            Self::WildcardHost => "<data android:host=\"example.com\" /> ou applinks:example.com",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeepLinkIssue {
    pub rule: DeepLinkRule,
}

/// One analysis run: links and their issues, index by index. Nothing of an earlier run mixes in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeepLinkReport {
    pub links: Vec<DeepLink>,
    pub issues: Vec<Vec<DeepLinkIssue>>,
    pub generated_at: i64,
}

impl DeepLinkReport {
    pub fn worst(&self, i: usize) -> Option<Severity> {
        self.issues.get(i)?.iter().map(|x| x.rule.severity()).min()
    }
}

fn issues(rules: impl IntoIterator<Item = DeepLinkRule>) -> Vec<DeepLinkIssue> {
    let mut v: Vec<DeepLinkIssue> = rules.into_iter().map(|rule| DeepLinkIssue { rule }).collect();
    v.sort_by_key(|i| i.rule.severity());
    v
}

fn wildcard(host: &str) -> Option<DeepLinkRule> {
    host.starts_with("*.").then_some(DeepLinkRule::WildcardHost)
}

/// `DeepLinkRules` for an Android variant.
pub fn android_report(variant: &str, links: &[AndroidIntentLink], now_ms: i64) -> DeepLinkReport {
    let mut report = DeepLinkReport { generated_at: now_ms, ..Default::default() };
    for l in links {
        let web = matches!(l.scheme.as_str(), "http" | "https");
        let rules = [
            (l.scheme == "http").then_some(DeepLinkRule::NotHttps),
            (web && !l.has_auto_verify).then_some(DeepLinkRule::MissingAutoVerify),
            (!l.has_browsable_category || !l.has_default_category).then_some(DeepLinkRule::MissingBrowsable),
            wildcard(&l.host),
        ];
        report.issues.push(issues(rules.into_iter().flatten()));
        report.links.push(DeepLink {
            platform: Platform::Android,
            variant: variant.to_string(),
            scheme: l.scheme.clone(),
            host: l.host.clone(),
            path_pattern: l.path.clone().filter(|p| !p.is_empty()).unwrap_or_else(|| "*".into()),
            auto_verify: Some(l.has_auto_verify),
        });
    }
    report
}

/// `DeepLinkRules` for an iOS configuration. Entries of other services (`webcredentials:`) are not links.
pub fn ios_report(configuration: &str, settings: &IosLinkSettings, now_ms: i64) -> DeepLinkReport {
    let mut report = DeepLinkReport { generated_at: now_ms, ..Default::default() };
    let no_team = settings.team_identifier.as_deref().is_none_or(|t| t.trim().is_empty());
    for entry in &settings.associated_domains {
        let (host, prefixed) = match entry.split_once(':') {
            Some(("applinks", rest)) => (rest, true),
            Some(_) => continue,
            None => (entry.as_str(), false),
        };
        let host = host.split('?').next().unwrap_or(host).to_string(); // drop `?mode=developer`
        let rules = [
            (!prefixed).then_some(DeepLinkRule::MissingApplinksPrefix),
            no_team.then_some(DeepLinkRule::NoTeamId),
            wildcard(&host),
        ];
        report.issues.push(issues(rules.into_iter().flatten()));
        report.links.push(DeepLink {
            platform: Platform::Ios,
            variant: configuration.to_string(),
            scheme: "https".into(),
            host,
            path_pattern: "*".into(),
            auto_verify: None,
        });
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn android(scheme: &str, host: &str, auto_verify: bool) -> AndroidIntentLink {
        AndroidIntentLink {
            scheme: scheme.into(),
            host: host.into(),
            path: None,
            has_auto_verify: auto_verify,
            has_default_category: true,
            has_browsable_category: true,
        }
    }

    fn rules(r: &DeepLinkReport) -> Vec<DeepLinkRule> {
        r.issues[0].iter().map(|i| i.rule).collect()
    }

    #[test]
    fn spec_0014_ca_01_http_scheme_is_not_https() {
        let r = android_report("debug", &[android("http", "example.com", true)], 0);
        assert_eq!(rules(&r), [DeepLinkRule::NotHttps]);
    }

    #[test]
    fn spec_0014_ca_02_web_intent_filter_without_auto_verify() {
        let r = android_report("debug", &[android("https", "example.com", false)], 0);
        assert_eq!(rules(&r), [DeepLinkRule::MissingAutoVerify]);
        assert_eq!((r.links[0].path_pattern.as_str(), r.links[0].auto_verify), ("*", Some(false)));
    }

    #[test]
    fn missing_browsable_or_default_category() {
        let mut l = android("https", "example.com", true);
        l.has_default_category = false;
        assert_eq!(rules(&android_report("debug", &[l], 0)), [DeepLinkRule::MissingBrowsable]);
    }

    #[test]
    fn spec_0014_ca_03_domain_without_applinks_prefix() {
        let s = IosLinkSettings { team_identifier: Some("T1".into()), associated_domains: vec!["example.com".into()] };
        assert_eq!(rules(&ios_report("Debug", &s, 0)), [DeepLinkRule::MissingApplinksPrefix]);
    }

    #[test]
    fn spec_0014_ca_04_prefixed_domain_with_team_id_has_no_issues() {
        let s = IosLinkSettings {
            team_identifier: Some("ZC4EFK9NBM".into()),
            associated_domains: vec!["applinks:example.com?mode=developer".into(), "webcredentials:example.com".into()],
        };
        let r = ios_report("Debug", &s, 0);
        assert_eq!((r.links.len(), r.links[0].host.as_str()), (1, "example.com"));
        assert!(r.issues[0].is_empty());
        let none = IosLinkSettings { team_identifier: None, ..s };
        assert_eq!(rules(&ios_report("Debug", &none, 0)), [DeepLinkRule::NoTeamId]);
    }

    #[test]
    fn spec_0014_ca_05_wildcard_host_is_a_warning() {
        let r = android_report("debug", &[android("https", "*.example.com", true)], 0);
        assert_eq!(rules(&r), [DeepLinkRule::WildcardHost]);
        assert_eq!(r.worst(0), Some(Severity::Warning));
    }
}
