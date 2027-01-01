use super::*;
#[test]
fn staged_usage_skill_is_covered_by_the_release_manifest() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    resources(root).unwrap();
    let skill = "skills/bdesk/SKILL.md";
    let before = manifest(root).unwrap();
    assert!(before.contains("examples/hello-world/recipe.json"));
    assert!(before.contains("examples/hello-world/run"));
    assert!(
        before
            .lines()
            .any(|line| line.ends_with(&format!("  {skill}")))
    );
    let core = fs::read_to_string(root.join(skill)).unwrap();
    for name in &bdesk::skill::FILES[1..] {
        assert!(core.contains(&format!("]({name})")));
        assert!(before.contains(&format!("  skills/bdesk/{name}\n")));
    }
    let path = root.join(skill);
    assert_eq!(
        fs::read(&path).unwrap(),
        fs::read(Path::new("packaging").join(skill)).unwrap()
    );
    fs::write(path, b"changed").unwrap();
    assert_ne!(manifest(root).unwrap(), before);
}
