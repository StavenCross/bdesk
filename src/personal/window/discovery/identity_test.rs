use super::*;
#[test]
fn shared_class_cannot_choose_between_registrations() {
    for id in ["org.example.First", "org.example.Second"] {
        let mut props = Props::new();
        props.insert(
            "resourceClass".into(),
            zbus::zvariant::Str::from("org.example.First").into(),
        );
        assert_eq!(map_id(&props), None);
        props.insert("desktopFile".into(), zbus::zvariant::Str::from(id).into());
        assert_eq!(map_id(&props).as_deref(), Some(id));
    }
}
