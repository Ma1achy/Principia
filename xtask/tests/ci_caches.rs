//! A dependency cache that one workflow keeps and another restores: `rust-cache` hashes the `CARGO_*` and `RUST*`
//! variables into the key, so with other variables the restore never finds it, and says so only in the log.

use std::collections::{BTreeMap, BTreeSet};

use validation::negative_control;
use yaml_rust2::{Yaml, YamlLoader};

const CI: &str = include_str!("../../.github/workflows/ci.yml");
const PAGES: &str = include_str!("../../.github/workflows/pages.yml");

/// The variables a cache's key is made from, for each cache a workflow keeps and each it restores.
type Caches = BTreeMap<String, BTreeSet<Vec<(String, String)>>>;

fn caches(workflows: &[&str]) -> (Caches, Caches) {
    let (mut kept, mut restored) = (Caches::new(), Caches::new());
    for text in workflows {
        let workflow = YamlLoader::load_from_str(text).expect("YAML").remove(0);
        for (_, job) in workflow["jobs"].as_hash().expect("jobs") {
            let mut env = BTreeMap::new();
            for vars in [&workflow["env"], &job["env"]] {
                for (name, value) in vars.as_hash().into_iter().flatten() {
                    let name = name.as_str().expect("a name");
                    if name.starts_with("CARGO") || name.starts_with("RUST") {
                        env.insert(name.to_owned(), format!("{value:?}"));
                    }
                }
            }
            let env: Vec<_> = env.into_iter().collect();
            for step in job["steps"].as_vec().into_iter().flatten() {
                let Some(key) = step["with"]["shared-key"].as_str() else {
                    continue;
                };
                let keeps = step["with"]["save-if"] != Yaml::String("false".to_owned());
                let caches = if keeps { &mut kept } else { &mut restored };
                caches
                    .entry(key.to_owned())
                    .or_default()
                    .insert(env.clone());
            }
        }
    }
    (kept, restored)
}

fn check_found_again(workflows: &[&str]) {
    let (kept, restored) = caches(workflows);
    assert!(restored.contains_key("pages"), "web-smoke restores nothing");
    for (key, envs) in &restored {
        assert_eq!(
            Some(envs),
            kept.get(key),
            "the cache `{key}` is restored under other variables than it is kept under"
        );
    }
}

#[test]
fn a_restored_cache_is_one_that_is_kept() {
    check_found_again(&[CI, PAGES]);
}

negative_control!(
    a_restored_cache_is_one_that_is_kept,
    "the site's workflow without a variable ci.yml sets",
    expected = "the cache `pages` is restored under other variables",
    check_found_again(&[CI, &PAGES.replacen("  CARGO_TERM_COLOR: always\n", "", 1)])
);
