use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use gpui_kit::SharedString;
use serde_json::Value;

static CATALOGS: LazyLock<Mutex<HashMap<String, Value>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn catalog(locale: &str) -> &'static str {
    macro_rules! include_locale {
        ($tag:literal) => {
            include_str!(concat!("../../src-ui/locales/ui/", $tag, ".json"))
        };
    }
    match locale {
        "ar-AE" => include_locale!("ar-AE"),
        "de-DE" => include_locale!("de-DE"),
        "es-ES" => include_locale!("es-ES"),
        "fr-FR" => include_locale!("fr-FR"),
        "hi-IN" => include_locale!("hi-IN"),
        "id-ID" => include_locale!("id-ID"),
        "it-IT" => include_locale!("it-IT"),
        "ja-JP" => include_locale!("ja-JP"),
        "ko-KR" => include_locale!("ko-KR"),
        "pl-PL" => include_locale!("pl-PL"),
        "pt-BR" => include_locale!("pt-BR"),
        "ru-RU" => include_locale!("ru-RU"),
        "tr-TR" => include_locale!("tr-TR"),
        "vi-VN" => include_locale!("vi-VN"),
        "zh-CN" => include_locale!("zh-CN"),
        _ => include_locale!("en-US"),
    }
}

pub fn lookup(key: &str) -> Option<SharedString> {
    fn lookup_in(catalog: &Value, key: &str) -> Option<SharedString> {
        key.split('.')
            .try_fold(catalog, Value::get)?
            .as_str()
            .map(SharedString::from)
    }

    let locale = rust_i18n::locale();
    let mut catalogs = CATALOGS.lock().expect("translations");
    let selected = catalogs
        .entry(locale.to_string())
        .or_insert_with_key(|locale| {
            serde_json::from_str(catalog(locale)).expect("valid UI translation catalog")
        });
    lookup_in(selected, key).or_else(|| {
        let fallback = catalogs.entry("en-US".into()).or_insert_with_key(|locale| {
            serde_json::from_str(catalog(locale)).expect("valid English catalog")
        });
        lookup_in(fallback, key)
    })
}

pub fn text(key: &str) -> SharedString {
    lookup(key).unwrap_or_else(|| key.to_owned().into())
}

pub fn message(value: &crate::riot::state::LocalizedMessage) -> SharedString {
    let mut result = lookup(&value.key).map_or_else(
        || rust_i18n::t!(&value.key).into_owned(),
        |value| value.to_string(),
    );
    for (key, value) in &value.args {
        result = result.replace(&format!("{{{{{key}}}}}"), value);
    }
    if let Some(detail) = &value.detail {
        result.push_str(" · ");
        result.push_str(detail);
    }
    result.into()
}
