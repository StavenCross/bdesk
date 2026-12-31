use super::*;
#[test]
fn recipe_is_discoverable_in_both_catalogs() {
    for compact in [true, false] {
        let out = catalog(
            compact,
            &[
                ("recipe", json!({"action":"list"})),
                ("recipe", json!({"action":"enable","id":"x"})),
            ],
        );
        assert!(
            out[1]["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["name"] == "recipe")
        );
        assert_eq!(out[2]["result"]["isError"], false);
        assert_eq!(out[3]["error"]["code"], -32602);
    }
}
