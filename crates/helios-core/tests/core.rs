use helios_core::distro::DistributionApi;
use helios_core::java::{parse_java_runtime_version, satisfies};
use helios_core::maven;
use helios_core::news;
use helios_core::paths;

#[test]
fn semver_ranges() {
    assert!(satisfies("17.0.5", ">=17.x"));
    assert!(satisfies("21.0.1", ">=21.x"));
    assert!(satisfies("8.0.352", "8.x"));
    assert!(!satisfies("11.0.2", ">=17.x"));
    assert!(satisfies("17.0.1", ">=16 <20"));
    assert!(!satisfies("20.0.1", ">=16 <20"));
    assert!(satisfies("17.0.9", ">=17.0.0, <18.0.0"));
}

#[test]
fn java_versions() {
    let v = parse_java_runtime_version("1.8.0_352").unwrap();
    assert_eq!((v.major, v.minor, v.patch), (8, 0, 352));
    let v = parse_java_runtime_version("17.0.5").unwrap();
    assert_eq!((v.major, v.minor, v.patch), (17, 0, 5));
    let v = parse_java_runtime_version("21").unwrap();
    assert_eq!((v.major, v.minor, v.patch), (21, 0, 0));
}

#[test]
fn maven_ids() {
    let c = maven::get_maven_components("squeek.appleskin:appleskin:2.4.3+mc1.19.4@jar", "jar").unwrap();
    assert_eq!(c.group, "squeek.appleskin");
    assert_eq!(c.version, "2.4.3+mc1.19.4");
    assert_eq!(c.extension, "jar");
    assert_eq!(
        maven::maven_components_as_normalized_path(&c),
        "squeek/appleskin/appleskin/2.4.3+mc1.19.4/appleskin-2.4.3+mc1.19.4.jar"
    );
    let c2 = maven::get_maven_components("net.minecraftforge:forge:1.12.2-14.23.5.2859:universal", "jar").unwrap();
    assert_eq!(c2.classifier.as_deref(), Some("universal"));
    assert_eq!(maven::maven_components_to_versionless(&c2), "net.minecraftforge:forge:universal");
    let c3 = maven::get_maven_components("me.jellysquid.mods:sodium:0.5.8+mc1.20.4@jar", "jar").unwrap();
    assert_eq!(c3.version, "0.5.8+mc1.20.4");
}

#[test]
fn distro_remote_load() {
    let launcher_dir = std::env::temp_dir().join("helios-rs-test");
    let data = launcher_dir.join("data");
    let api = DistributionApi::new(
        &launcher_dir,
        &paths::common_dir(&data),
        &paths::instance_dir(&data),
        helios_core::distro::REMOTE_DISTRO_URL,
    );
    let distro = api.load_initial().expect("distro load");
    assert!(distro.servers.len() >= 4);
    let demo = distro.server_by_id("Demo-1.19.4").expect("demo server");
    assert_eq!(demo.effective_java.suggested_major, 17);
    assert_eq!(demo.effective_java.supported, ">=17.x");
    assert_eq!(demo.hostname, "localhost");
    assert_eq!(demo.port, 25565);
    let forge = &demo.modules[0];
    assert!(forge.path.to_string_lossy().replace('\\', "/").ends_with("libraries/net/minecraftforge/lowcodelanguage/1.19.4-45.0.9/lowcodelanguage-1.19.4-45.0.9.jar"));
    let fabric_serv = distro.server_by_id("Fabric-Demo-1.20.4").expect("fabric");
    let fabric_mod = fabric_serv.modules.iter().find(|m| m.raw.module_type == "FabricMod").unwrap();
    assert!(fabric_mod.path.to_string_lossy().replace('\\', "/").contains("common/mods/fabric/"));
    assert!(distro.main_server().is_some());
}

#[test]
fn offline_accounts() {
    assert_eq!(
        helios_core::util::offline_uuid("Notch"),
        "b50ad385829d3141a2167e7d7539ba7f"
    );
    assert!(helios_core::auth::is_valid_offline_username("PLGOAT"));
    assert!(helios_core::auth::is_valid_offline_username("Steve_123"));
    assert!(!helios_core::auth::is_valid_offline_username("ab"));
    assert!(!helios_core::auth::is_valid_offline_username("bad name!"));
    let mut cfg = helios_core::config::Config::default();
    let uuid = helios_core::auth::add_offline_account(&mut cfg, "Steve");
    assert_eq!(cfg.selected_account.as_deref(), Some(uuid.as_str()));
    assert!(cfg.selected_account_obj().unwrap().is_offline());
    assert!(helios_core::auth::validate_selected_account(&mut cfg));
}

#[test]
fn news_parse() {
    let rss = "https://helios-files.geekcorner.eu.org/rss.xml";
    if let Some(articles) = news::load_news(rss) {
        assert!(!articles.is_empty());
        let a = &articles[0];
        assert!(!a.title.is_empty());
        assert!(a.comments.contains("Comment"));
    }
}
