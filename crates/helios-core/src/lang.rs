use std::sync::OnceLock;

static LANG: OnceLock<toml::Table> = OnceLock::new();

fn merge(dst: &mut toml::Table, src: toml::Table) {
    for (k, v) in src {
        let replace = match (dst.get_mut(&k), v) {
            (Some(toml::Value::Table(d)), toml::Value::Table(s)) => {
                merge(d, s);
                false
            }
            (_, v) => {
                dst.insert(k.clone(), v);
                false
            }
        };
        let _ = replace;
    }
}

pub fn table() -> &'static toml::Table {
    LANG.get_or_init(|| {
        let mut base: toml::Table =
            toml::from_str(include_str!("../../../assets/lang/en_US.toml")).unwrap_or_default();
        let custom: toml::Table =
            toml::from_str(include_str!("../../../assets/lang/_custom.toml")).unwrap_or_default();
        merge(&mut base, custom);
        base
    })
}

pub fn query(id: &str, ph: &[(&str, &str)]) -> String {
    let root = table();
    let mut cur: Option<&toml::Value> = None;
    for (i, part) in id.split('.').enumerate() {
        if i == 0 {
            cur = root.get(part);
        } else {
            cur = cur.and_then(|v| v.as_table()).and_then(|tb| tb.get(part));
        }
    }
    let mut text = match cur {
        Some(toml::Value::String(s)) => s.clone(),
        _ => String::new(),
    };
    for (k, v) in ph {
        text = text.replacen(&format!("{{{}}}", k), v, 1);
    }
    text
}

pub fn js(id: &str, ph: &[(&str, &str)]) -> String {
    query(&format!("js.{}", id), ph)
}

pub fn ejs(id: &str, ph: &[(&str, &str)]) -> String {
    query(&format!("ejs.{}", id), ph)
}
