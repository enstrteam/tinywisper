use crate::config::models_dir;
use flate2::read::GzDecoder;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const HF_BASE_URL: &str = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models";

#[derive(Clone, Debug)]
pub struct ModelSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub languages: &'static [&'static str],
    pub gz_size_mb: f32,
}

pub const SUPPORT_FILES: &[(&str, &str)] = &[
    ("silero_vad.onnx", "silero_vad.onnx.gz"),
    ("tinylid.bin", "tinylid.bin.gz"),
    ("tinypar.tpar", "tinypar.tpar.gz"),
];

pub const MODEL_CATALOG: &[ModelSpec] = &[
    ModelSpec {
        id: "en-ru-uk",
        title: "English, Russian, Ukrainian",
        languages: &["en", "ru", "uk"],
        gz_size_mb: 31.9,
    },
    ModelSpec {
        id: "en-es-it-pt",
        title: "English, Spanish, Italian, Portuguese",
        languages: &["en", "es", "it", "pt"],
        gz_size_mb: 30.7,
    },
    ModelSpec {
        id: "fr-de",
        title: "French, German",
        languages: &["fr", "de"],
        gz_size_mb: 30.8,
    },
    ModelSpec {
        id: "pl-cs-sk",
        title: "Polish, Czech, Slovak",
        languages: &["pl", "cs", "sk"],
        gz_size_mb: 30.3,
    },
    ModelSpec {
        id: "nl-sv-no-da-is-af",
        title: "Dutch, Swedish, Norwegian, Danish, Icelandic, Afrikaans",
        languages: &["nl", "sv", "no-Bokmål", "no-Nynorsk", "da", "is", "af"],
        gz_size_mb: 36.5,
    },
    ModelSpec {
        id: "bg-sr-hr-bs-sl-mk",
        title: "Bulgarian, Serbian, Croatian, Bosnian, Slovenian, Macedonian",
        languages: &["bg", "sr-Cyrl", "sr-Latn", "hr", "bs", "sl", "mk"],
        gz_size_mb: 35.1,
    },
    ModelSpec {
        id: "ro-sq",
        title: "Romanian, Albanian",
        languages: &["ro", "sq"],
        gz_size_mb: 35.1,
    },
    ModelSpec {
        id: "hu-fi-et",
        title: "Hungarian, Finnish, Estonian",
        languages: &["hu", "fi", "et"],
        gz_size_mb: 36.0,
    },
    ModelSpec {
        id: "lt-lv",
        title: "Lithuanian, Latvian",
        languages: &["lt", "lv"],
        gz_size_mb: 35.1,
    },
    ModelSpec {
        id: "el",
        title: "Greek",
        languages: &["el"],
        gz_size_mb: 34.2,
    },
    ModelSpec {
        id: "be",
        title: "Belarusian",
        languages: &["be"],
        gz_size_mb: 35.1,
    },
    ModelSpec {
        id: "tr-az",
        title: "Turkish, Azerbaijani",
        languages: &["tr", "az"],
        gz_size_mb: 29.9,
    },
    ModelSpec {
        id: "ka-hy",
        title: "Georgian, Armenian",
        languages: &["ka", "hy"],
        gz_size_mb: 35.1,
    },
    ModelSpec {
        id: "kk-ky",
        title: "Kazakh, Kyrgyz",
        languages: &["kk", "ky"],
        gz_size_mb: 36.0,
    },
    ModelSpec {
        id: "uz",
        title: "Uzbek",
        languages: &["uz-Latn", "uz-Cyrl"],
        gz_size_mb: 32.6,
    },
    ModelSpec {
        id: "tg",
        title: "Tajik",
        languages: &["tg"],
        gz_size_mb: 35.0,
    },
    ModelSpec {
        id: "tk",
        title: "Turkmen",
        languages: &["tk"],
        gz_size_mb: 35.1,
    },
    ModelSpec {
        id: "tt-ba",
        title: "Tatar, Bashkir",
        languages: &["tt", "ba"],
        gz_size_mb: 36.0,
    },
    ModelSpec {
        id: "ar",
        title: "Arabic",
        languages: &["ar"],
        gz_size_mb: 29.8,
    },
    ModelSpec {
        id: "he",
        title: "Hebrew",
        languages: &["he"],
        gz_size_mb: 36.0,
    },
    ModelSpec {
        id: "fa",
        title: "Persian",
        languages: &["fa"],
        gz_size_mb: 34.2,
    },
    ModelSpec {
        id: "en-fa",
        title: "English, Persian",
        languages: &["en", "fa"],
        gz_size_mb: 28.7,
    },
    ModelSpec {
        id: "ku",
        title: "Kurdish",
        languages: &["ku-Latn", "ku-Arab"],
        gz_size_mb: 35.1,
    },
    ModelSpec {
        id: "am",
        title: "Amharic",
        languages: &["am"],
        gz_size_mb: 35.0,
    },
    ModelSpec {
        id: "hi-mr-ur",
        title: "Hindi, Marathi, Urdu",
        languages: &["hi", "mr", "ur"],
        gz_size_mb: 30.4,
    },
    ModelSpec {
        id: "bn",
        title: "Bengali",
        languages: &["bn"],
        gz_size_mb: 34.2,
    },
    ModelSpec {
        id: "gu-bn-pa-si-or-as",
        title: "Gujarati, Bengali, Punjabi, Sinhala, Odia, Assamese",
        languages: &["gu", "bn", "pa", "si", "or", "as"],
        gz_size_mb: 36.5,
    },
    ModelSpec {
        id: "ta-te-kn-ml",
        title: "Tamil, Telugu, Kannada, Malayalam",
        languages: &["ta", "te", "kn", "ml"],
        gz_size_mb: 37.0,
    },
    ModelSpec {
        id: "zh",
        title: "Chinese (Simplified & Traditional)",
        languages: &["zh-Hans", "zh-Hant"],
        gz_size_mb: 35.5,
    },
    ModelSpec {
        id: "yue",
        title: "Cantonese",
        languages: &["yue"],
        gz_size_mb: 37.9,
    },
    ModelSpec {
        id: "ja",
        title: "Japanese",
        languages: &["ja"],
        gz_size_mb: 37.0,
    },
    ModelSpec {
        id: "ko",
        title: "Korean",
        languages: &["ko"],
        gz_size_mb: 36.0,
    },
    ModelSpec {
        id: "vi",
        title: "Vietnamese",
        languages: &["vi"],
        gz_size_mb: 35.1,
    },
    ModelSpec {
        id: "id-ms",
        title: "Indonesian, Malay",
        languages: &["id", "ms"],
        gz_size_mb: 29.9,
    },
    ModelSpec {
        id: "th-lo",
        title: "Thai, Lao",
        languages: &["th", "lo"],
        gz_size_mb: 35.1,
    },
    ModelSpec {
        id: "my",
        title: "Burmese",
        languages: &["my"],
        gz_size_mb: 34.2,
    },
    ModelSpec {
        id: "en-km",
        title: "English, Khmer",
        languages: &["en", "km"],
        gz_size_mb: 28.7,
    },
    ModelSpec {
        id: "mn",
        title: "Mongolian",
        languages: &["mn"],
        gz_size_mb: 35.0,
    },
];

pub fn find_spec(id: &str) -> Option<&'static ModelSpec> {
    MODEL_CATALOG.iter().find(|m| m.id == id)
}

pub fn asr_model_path(id: &str) -> PathBuf {
    models_dir().join(format!("{id}.tzf"))
}

pub fn vad_model_path() -> PathBuf {
    models_dir().join("silero_vad.onnx")
}

pub fn lid_model_path() -> PathBuf {
    models_dir().join("tinylid.bin")
}

pub fn para_model_path() -> PathBuf {
    models_dir().join("tinypar.tpar")
}

pub fn is_model_installed(id: &str) -> bool {
    asr_model_path(id).is_file()
}

pub fn are_support_files_installed() -> bool {
    vad_model_path().is_file() && lid_model_path().is_file() && para_model_path().is_file()
}

pub fn installed_model_ids() -> Vec<String> {
    MODEL_CATALOG
        .iter()
        .filter(|m| is_model_installed(m.id))
        .map(|m| m.id.to_string())
        .collect()
}

pub fn delete_model(id: &str) -> Result<(), String> {
    let path = asr_model_path(id);
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("remove {}: {e}", path.display()))?;
    }
    Ok(())
}

pub fn ensure_model_and_support(
    model_id: &str,
    on_progress: &(dyn Fn(&str, f32) + Send + Sync),
) -> Result<(), String> {
    let dir = models_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("create models dir: {e}"))?;

    let mut pending: Vec<(String, PathBuf, String)> = Vec::new();
    for &(local_name, remote_name) in SUPPORT_FILES {
        let dest = dir.join(local_name);
        if !dest.is_file() {
            pending.push((
                local_name.to_string(),
                dest,
                format!("{HF_BASE_URL}/{remote_name}"),
            ));
        }
    }

    let asr_dest = asr_model_path(model_id);
    if !asr_dest.is_file() {
        pending.push((
            format!("{model_id}.tzf"),
            asr_dest,
            format!("{HF_BASE_URL}/{model_id}.tzf.gz"),
        ));
    }

    let total_files = pending.len();
    for (idx, (label, dest, url)) in pending.into_iter().enumerate() {
        let base_frac = idx as f32 / total_files.max(1) as f32;
        let span = 1.0 / total_files.max(1) as f32;
        download_and_gunzip(&url, &dest, &|file_frac| {
            on_progress(&label, (base_frac + file_frac * span).clamp(0.0, 1.0));
        })?;
    }

    Ok(())
}

pub fn download_and_gunzip(
    url: &str,
    dest: &Path,
    on_progress: &(dyn Fn(f32) + Send + Sync),
) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create dir: {e}"))?;
    }
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(120))
        .build();

    let resp = agent
        .get(url)
        .call()
        .map_err(|e| format!("download {url}: {e}"))?;

    let total_bytes: u64 = resp
        .header("Content-Length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);

    let tmp_gz = dest.with_extension("tmp.gz");
    let tmp_out = dest.with_extension("tmp");

    {
        let mut reader = resp.into_reader();
        let mut gz_file =
            File::create(&tmp_gz).map_err(|e| format!("create {}: {e}", tmp_gz.display()))?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut downloaded: u64 = 0;
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("read stream {url}: {e}"))?;
            if n == 0 {
                break;
            }
            gz_file
                .write_all(&buf[..n])
                .map_err(|e| format!("write {}: {e}", tmp_gz.display()))?;
            downloaded += n as u64;
            if total_bytes > 0 {
                on_progress((downloaded as f32 / total_bytes as f32) * 0.9);
            }
        }
        gz_file.flush().map_err(|e| format!("flush gz: {e}"))?;
    }

    on_progress(0.92);
    {
        let gz_file = File::open(&tmp_gz).map_err(|e| format!("open gz: {e}"))?;
        let mut decoder = GzDecoder::new(gz_file);
        let mut out_file =
            File::create(&tmp_out).map_err(|e| format!("create {}: {e}", tmp_out.display()))?;
        std::io::copy(&mut decoder, &mut out_file)
            .map_err(|e| format!("decompress {url}: {e}"))?;
        out_file.flush().map_err(|e| format!("flush out: {e}"))?;
    }

    let _ = fs::remove_file(&tmp_gz);
    fs::rename(&tmp_out, dest).map_err(|e| format!("rename to {}: {e}", dest.display()))?;
    on_progress(1.0);
    Ok(())
}

pub fn lang_display_name(code: &str) -> &'static str {
    match code {
        "auto" => "Auto (LID)",
        "en" => "English",
        "ru" => "Русский",
        "uk" => "Українська",
        "es" => "Español",
        "it" => "Italiano",
        "pt" => "Português",
        "fr" => "Français",
        "de" => "Deutsch",
        "pl" => "Polski",
        "cs" => "Čeština",
        "sk" => "Slovenčina",
        "nl" => "Nederlands",
        "sv" => "Svenska",
        "da" => "Dansk",
        "no" | "no-Bokmål" | "no-Nynorsk" => "Norsk",
        "is" => "Íslenska",
        "af" => "Afrikaans",
        "bg" => "Български",
        "sr-Cyrl" | "sr-Latn" | "sr" => "Srpski",
        "hr" => "Hrvatski",
        "bs" => "Bosanski",
        "sl" => "Slovenščina",
        "mk" => "Македонски",
        "ro" => "Română",
        "sq" => "Shqip",
        "hu" => "Magyar",
        "fi" => "Suomi",
        "et" => "Eesti",
        "lt" => "Lietuvių",
        "lv" => "Latviešu",
        "el" => "Ελληνικά",
        "be" => "Беларуская",
        "tr" => "Türkçe",
        "az" => "Azərbaycan",
        "ka" => "ქართული",
        "hy" => "Հայերեն",
        "kk" => "Қазақша",
        "ky" => "Кыргызча",
        "uz" | "uz-Latn" | "uz-Cyrl" => "Oʻzbek",
        "tg" => "Тоҷикӣ",
        "tk" => "Türkmen",
        "tt" => "Татарча",
        "ba" => "Башҡортса",
        "ar" => "العربية",
        "he" => "עברית",
        "fa" => "فارسی",
        "ku" | "ku-Latn" | "ku-Arab" => "Kurdî",
        "am" => "አማርኛ",
        "hi" => "हिन्दी",
        "mr" => "मराठी",
        "ur" => "اردو",
        "bn" => "বাংলা",
        "gu" => "ગુજરાતી",
        "pa" => "ਪੰਜਾਬੀ",
        "si" => "සිංහල",
        "or" => "ଓଡ଼ିଆ",
        "as" => "অসমীয়া",
        "ta" => "தமிழ்",
        "te" => "తెలుగు",
        "kn" => "ಕನ್ನಡ",
        "ml" => "മലയാളം",
        "zh" | "zh-Hans" | "zh-Hant" => "中文",
        "yue" => "粵語",
        "ja" => "日本語",
        "ko" => "한국어",
        "vi" => "Tiếng Việt",
        "id" => "Bahasa Indonesia",
        "ms" => "Bahasa Melayu",
        "th" => "ไทย",
        "lo" => "ລາວ",
        "my" => "မြန်မာ",
        "km" => "ភាសាខ្មែរ",
        "mn" => "Монгол",
        _ => "Unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_has_en_ru_uk_first_and_unique_ids() {
        assert_eq!(MODEL_CATALOG[0].id, "en-ru-uk");
        let mut seen = HashSet::new();
        for spec in MODEL_CATALOG {
            assert!(seen.insert(spec.id), "duplicate model id: {}", spec.id);
            assert!(!spec.languages.is_empty());
        }
        assert_eq!(MODEL_CATALOG.len(), 38);
    }
}
