//! Совместимость с прежними ID оформления. Затрагивает только ID основы.
use super::Json;

pub(super) fn migrate(saved: &mut Json) {
    fn retired(id: &Json) -> bool {
        matches!(id.as_str(), Some("orbit" | "terminal"))
    }
    if retired(saved.get("look_style")) {
        saved.set("look_style", "precision");
    }
    if let Some(Json::Arr(styles)) = saved.get_mut("custom_styles") {
        for style in styles {
            if retired(style.get("base")) {
                style.set("base", "precision");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retired_ids_preserve_all_other_preferences() {
        for id in ["orbit", "terminal"] {
            let custom = Json::obj()
                .with("id", "my-style")
                .with("base", id)
                .with("opts", Json::obj().with("radius", 17));
            let original = Json::obj()
                .with("look_style", id)
                .with("theme", "my-palette")
                .with("font_ui", "Example font")
                .with("font_head", "Bitter")
                .with("font_size", 19)
                .with("custom_styles", Json::Arr(vec![custom.clone()]));
            let expected = original.clone().with("look_style", "precision").with(
                "custom_styles",
                Json::Arr(vec![custom.with("base", "precision")]),
            );
            let mut actual = original;
            migrate(&mut actual);
            assert_eq!(actual, expected);
            migrate(&mut actual);
            assert_eq!(actual, expected);
            actual.set("look_style", "my-style");
            let saved = actual.clone();
            migrate(&mut actual);
            assert_eq!(actual, saved);
        }
    }
}
