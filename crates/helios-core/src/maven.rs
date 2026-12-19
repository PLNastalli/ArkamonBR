use regex::Regex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MavenComponents {
    pub group: String,
    pub artifact: String,
    pub version: String,
    pub classifier: Option<String>,
    pub extension: String,
}

fn id_regex() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^([^@:]+):([^@:]+):?([^@:]+)?:?(?:([^@:]+))?:?(?:@([^@:]+))?$").unwrap()
    })
}

pub fn is_maven_identifier(id: &str) -> bool {
    id_regex().is_match(id)
}

pub fn get_maven_components(id: &str, default_extension: &str) -> Option<MavenComponents> {
    let caps = id_regex().captures(id)?;
    Some(MavenComponents {
        group: caps.get(1)?.as_str().to_string(),
        artifact: caps.get(2)?.as_str().to_string(),
        version: caps.get(3).map(|m| m.as_str().to_string()).unwrap_or_default(),
        classifier: caps.get(4).map(|m| m.as_str().to_string()),
        extension: caps
            .get(5)
            .map(|m| m.as_str().to_string())
            .unwrap_or_else(|| default_extension.to_string()),
    })
}

pub fn maven_components_to_identifier(c: &MavenComponents) -> String {
    let mut s = format!("{}:{}:{}", c.group, c.artifact, c.version);
    if let Some(cl) = &c.classifier {
        s.push(':');
        s.push_str(cl);
    }
    s.push('@');
    s.push_str(&c.extension);
    s
}

pub fn maven_components_to_extensionless(c: &MavenComponents) -> String {
    let mut s = format!("{}:{}:{}", c.group, c.artifact, c.version);
    if let Some(cl) = &c.classifier {
        s.push(':');
        s.push_str(cl);
    }
    s
}

pub fn maven_components_to_versionless(c: &MavenComponents) -> String {
    let mut s = format!("{}:{}", c.group, c.artifact);
    if let Some(cl) = &c.classifier {
        s.push(':');
        s.push_str(cl);
    }
    s
}

pub fn maven_components_as_normalized_path(c: &MavenComponents) -> String {
    let mut name = format!("{}-{}", c.artifact, c.version);
    if let Some(cl) = &c.classifier {
        name.push('-');
        name.push_str(cl);
    }
    format!(
        "{}/{}/{}/{}.{}",
        c.group.replace('.', "/"),
        c.artifact,
        c.version,
        name,
        c.extension
    )
}
