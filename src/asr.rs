use crate::models::{asr_model_path, lid_model_path, para_model_path, vad_model_path};
#[cfg(target_os = "macos")]
use std::ffi::CString;
use std::fs;
use tinyasr::{Event, Models, Session, Word, lid};

const AUTO_LID_BUFFER_SAMPLES: usize = (tinyasr::SAMPLE_RATE as usize * 13) / 10; // ~1.3s

pub struct LoadedEngine {
    pub models: Models,
    pub lid: Option<lid::Model>,
    pub langs: Vec<String>,
}

impl LoadedEngine {
    pub fn load(model_id: &str, use_paragraphing: bool) -> Result<Self, String> {
        let asr_path = asr_model_path(model_id);
        let vad_path = vad_model_path();
        let mut models = Models::load_file(&asr_path, &vad_path).map_err(|e| e.to_string())?;

        if use_paragraphing {
            let para_path = para_model_path();
            if para_path.is_file() {
                models
                    .set_para_file(Some(&para_path))
                    .map_err(|e| format!("load tinypar: {e}"))?;
            }
        }

        let threads = apple_perf_cores();
        models.set_threads(threads);

        let langs = models
            .langs()
            .into_iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>();

        let lid = if lid_model_path().is_file() {
            let bytes = fs::read(lid_model_path()).map_err(|e| format!("read tinylid: {e}"))?;
            let mut m = lid::Model::from_bytes(&bytes).map_err(|e| e.to_string())?;
            if let Ok(vad_bytes) = fs::read(&vad_path) {
                let _ = m.set_vad(&vad_bytes);
            }
            m.set_threads(threads);
            Some(m)
        } else {
            None
        };

        Ok(Self {
            models,
            lid,
            langs,
        })
    }

    pub fn set_paragraphing(&mut self, enabled: bool) -> Result<(), String> {
        if enabled {
            let para_path = para_model_path();
            if para_path.is_file() {
                self.models
                    .set_para_file(Some(&para_path))
                    .map_err(|e| format!("enable tinypar: {e}"))?;
            }
        } else {
            self.models
                .set_para_file(None)
                .map_err(|e| format!("disable tinypar: {e}"))?;
        }
        Ok(())
    }
}

pub struct LiveUpdate {
    pub text: String,
    pub language: String,
}

pub struct DictationStream<'m> {
    engine: &'m LoadedEngine,
    session: Option<Session<'m>>,
    pending_audio: Vec<f32>,
    active_lang: String,
    committed: Vec<Word>,
    partial_open: Vec<Word>,
    partial_tail: Vec<Word>,
}

impl<'m> DictationStream<'m> {
    pub fn new(engine: &'m LoadedEngine, requested_lang: &str) -> Result<Self, String> {
        let auto_mode = requested_lang.eq_ignore_ascii_case("auto");
        let single_lang = engine.langs.len() == 1;

        if !auto_mode || single_lang || engine.lid.is_none() {
            let lang = if auto_mode || !engine.langs.iter().any(|l| l.eq_ignore_ascii_case(requested_lang)) {
                pick_fallback_lang(&engine.langs)
            } else {
                requested_lang.to_string()
            };
            let session = Session::new(&engine.models, &lang, Default::default())?;
            return Ok(Self {
                engine,
                session: Some(session),
                pending_audio: Vec::new(),
                active_lang: lang,
                committed: Vec::new(),
                partial_open: Vec::new(),
                partial_tail: Vec::new(),
            });
        }

        Ok(Self {
            engine,
            session: None,
            pending_audio: Vec::with_capacity(AUTO_LID_BUFFER_SAMPLES),
            active_lang: "auto".to_string(),
            committed: Vec::new(),
            partial_open: Vec::new(),
            partial_tail: Vec::new(),
        })
    }

    pub fn push_audio(&mut self, samples: &[f32]) -> Result<Option<LiveUpdate>, String> {
        if samples.is_empty() {
            return Ok(None);
        }

        if let Some(ref mut session) = self.session {
            let events = session.push(samples);
            if events.is_empty() {
                return Ok(None);
            }
            self.apply_events(events);
            return Ok(Some(LiveUpdate {
                text: self.current_text(),
                language: self.active_lang.clone(),
            }));
        }

        self.pending_audio.extend_from_slice(samples);
        if self.pending_audio.len() >= AUTO_LID_BUFFER_SAMPLES {
            self.resolve_auto_language()?;
            return Ok(Some(LiveUpdate {
                text: self.current_text(),
                language: self.active_lang.clone(),
            }));
        }

        Ok(None)
    }

    pub fn finish(mut self) -> Result<(String, String), String> {
        if self.session.is_none() {
            self.resolve_auto_language()?;
        }
        if let Some(mut session) = self.session.take() {
            let events = session.finish();
            self.apply_events(events);
        }
        self.partial_open.clear();
        self.partial_tail.clear();
        Ok((format_words(&self.committed).trim().to_string(), self.active_lang))
    }

    fn resolve_auto_language(&mut self) -> Result<(), String> {
        let lang_refs: Vec<&str> = self.engine.langs.iter().map(|s| s.as_str()).collect();
        let detected = if let Some(ref lid_model) = self.engine.lid {
            lid_model
                .detect(&self.pending_audio, &lang_refs)
                .map(|(code, _prob)| code)
                .unwrap_or_else(|| pick_fallback_lang(&self.engine.langs))
        } else {
            pick_fallback_lang(&self.engine.langs)
        };

        self.active_lang = detected.clone();
        let mut session = Session::new(&self.engine.models, &detected, Default::default())?;
        let buffered = std::mem::take(&mut self.pending_audio);
        if !buffered.is_empty() {
            let events = session.push(&buffered);
            self.apply_events(events);
        }
        self.session = Some(session);
        Ok(())
    }

    fn apply_events(&mut self, events: Vec<Event>) {
        for ev in events {
            match ev {
                Event::Commit(ws) => {
                    self.committed.extend(ws);
                    self.partial_open.clear();
                    self.partial_tail.clear();
                }
                Event::Replace(ws) => {
                    self.committed = ws;
                    self.partial_open.clear();
                    self.partial_tail.clear();
                }
                Event::Partial { open, tail } => {
                    self.partial_open = open;
                    self.partial_tail = tail;
                }
                Event::Eou { .. } => {}
            }
        }
    }

    fn current_text(&self) -> String {
        let mut all = Vec::with_capacity(
            self.committed.len() + self.partial_open.len() + self.partial_tail.len(),
        );
        all.extend(self.committed.iter().cloned());
        all.extend(self.partial_open.iter().cloned());
        all.extend(self.partial_tail.iter().cloned());
        format_words(&all).trim().to_string()
    }
}

fn pick_fallback_lang(langs: &[String]) -> String {
    if let Some(en) = langs.iter().find(|l| l.eq_ignore_ascii_case("en")) {
        return en.clone();
    }
    langs
        .first()
        .cloned()
        .unwrap_or_else(|| "en".to_string())
}

pub fn format_words(words: &[Word]) -> String {
    let mut out = String::new();
    for w in words {
        if w.text.is_empty() {
            continue;
        }
        if !out.is_empty()
            && !w.join
            && !out.ends_with('\n')
            && !out.ends_with(' ')
            && !w.text.starts_with('\n')
        {
            out.push(' ');
        }
        out.push_str(&w.text);
    }
    out
}

#[cfg(target_os = "macos")]
pub fn apple_perf_cores() -> usize {
    let name = CString::new("hw.perflevel0.physicalcpu").unwrap();
    let mut count: i32 = 0;
    let mut len = std::mem::size_of::<i32>();
    let rc = unsafe {
        libc_sysctlbyname(
            name.as_ptr(),
            &mut count as *mut i32 as *mut std::ffi::c_void,
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc == 0 && count > 0 {
        (count as usize).min(6)
    } else {
        std::thread::available_parallelism()
            .map(|n| n.get().min(4))
            .unwrap_or(2)
    }
}

#[cfg(not(target_os = "macos"))]
pub fn apple_perf_cores() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 6))
        .unwrap_or(4)
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    #[link_name = "sysctlbyname"]
    fn libc_sysctlbyname(
        name: *const std::ffi::c_char,
        oldp: *mut std::ffi::c_void,
        oldlenp: *mut usize,
        newp: *mut std::ffi::c_void,
        newlen: usize,
    ) -> std::ffi::c_int;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_words_respects_join_and_newlines() {
        let words = vec![
            Word { text: "Привет,".into(), start: 0.0, end: 0.4, join: false },
            Word { text: "мир!".into(), start: 0.5, end: 0.9, join: false },
            Word { text: "\n\n".into(), start: 0.9, end: 0.9, join: true },
            Word { text: "Тест".into(), start: 1.0, end: 1.4, join: false },
        ];
        assert_eq!(format_words(&words), "Привет, мир!\n\nТест");
    }

    #[test]
    fn perf_cores_is_positive() {
        assert!(apple_perf_cores() >= 1);
    }
}
