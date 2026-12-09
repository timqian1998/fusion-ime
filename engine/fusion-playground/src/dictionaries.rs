use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use fusion_cli::DictionaryPack;
use fusion_core::LanguageOptions;
use serde_json::{Value, json};

type Pack = Result<Arc<DictionaryPack>, String>;

pub struct Dictionaries {
    fixtures: Pack,
    directory: PathBuf,
    full: Mutex<Option<(LanguageOptions, Pack)>>,
}

impl Dictionaries {
    pub fn new(home: &Path) -> Self {
        Self {
            fixtures: DictionaryPack::fixtures().map(Arc::new),
            directory: home.join("dict"),
            full: Mutex::new(None),
        }
    }

    pub fn get(
        &self,
        requested: &str,
        languages: LanguageOptions,
    ) -> (Option<Arc<DictionaryPack>>, Value) {
        let full = {
            let mut full = self.full.lock().expect("dictionary cache lock");
            if full
                .as_ref()
                .is_some_and(|(enabled, _)| *enabled != languages)
            {
                *full = None;
            }
            (requested == "full").then(|| {
                full.get_or_insert_with(|| {
                    // SAFETY: The local trial app uses generated dictionaries.
                    // Updates replace files by rename, preserving live mappings.
                    let pack =
                        unsafe { DictionaryPack::map_with_languages(&self.directory, languages) };
                    (languages, pack.map(Arc::new))
                })
                .1
                .clone()
            })
        };
        let (effective, pack, message) = match (full, &self.fixtures) {
            (Some(Ok(pack)), _) => ("full", Some(pack), "已启用语言的完整词典已加载".into()),
            (Some(Err(error)), Ok(pack)) => (
                "fixtures",
                Some(Arc::clone(pack)),
                format!("现在用的是测试词典，只有几千个词。完整词典不可用（{error}），已回退"),
            ),
            (Some(Err(full)), Err(fixtures)) => (
                "none",
                None,
                format!("完整词典不可用（{full}），测试词典也不可用（{fixtures}）"),
            ),
            (None, Ok(pack)) => (
                "fixtures",
                Some(Arc::clone(pack)),
                "现在用的是测试词典，只有几千个词".into(),
            ),
            (None, Err(error)) => ("none", None, format!("测试词典不可用（{error}）")),
        };
        (
            pack,
            json!({"requested": requested, "effective": effective, "message": message}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_dictionary_choice_and_fallback() {
        let mut dictionaries = Dictionaries::new(Path::new("missing"));
        let languages = LanguageOptions::default();
        let status = dictionaries.get("full", languages).1;
        assert_eq!(status["effective"], "fixtures");
        assert!(status["message"].as_str().unwrap().contains("回退"));
        *dictionaries.full.get_mut().unwrap() = Some((languages, dictionaries.fixtures.clone()));
        assert_eq!(dictionaries.get("full", languages).1["effective"], "full");
        assert_eq!(
            dictionaries.get("fixtures", languages).1["effective"],
            "fixtures"
        );
        dictionaries.fixtures = Err("无法加载".into());
        assert_eq!(
            dictionaries.get("fixtures", languages).1["effective"],
            "none"
        );
    }
}
