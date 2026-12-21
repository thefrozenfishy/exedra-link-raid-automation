//! JNI bridge: the Android app runs the link raid bot (`lra_kernel::raid`, the same code as the
//! PC exe) with `Native.run(bridge, ini, friends, hates)` on a worker thread. The kernel calls
//! back into the Kotlin `Bridge` for screenshots, gestures, OCR, logging and screenshots to keep.
//! `Native.stop()` / `Native.setPaused()` come from the bubble's panel on the UI thread.
//! The settings screen is drawn from `Native.form()` and edits the ini through `Native.iniSet`,
//! so it shows exactly the settings (labels, help, checks) of the PC app.
//!
//! Kotlin side (io.github.thefrozenfishy.linkraid.Bridge):
//!   capture(): ByteArray           8-byte header (u32 LE width, height) + RGBA pixels
//!   tap(x: Float, y: Float): Boolean
//!   swipe(x: Float, y0: Float, y1: Float, ms: Int): Boolean
//!   back(): Boolean                 the Android back button (v1's right click)
//!   ocrLines(rgba: ByteArray, w: Int, h: Int): String         JSON [{"t": text, "r": [x0,y0,x1,y1]}]
//!   safeInset(): Float              display-cutout inset in px (used left and right)
//!   log(level: Int, msg: String)    0 debug, 1 info, 2 warn, 3 error
//!   saveImage(rgba: ByteArray, w: Int, h: Int, tag: String)   gold drops etc. -> Pictures
//!   httpGet(url: String): String?
//!
//! The crys reader (the app's other mode) has its own entry points in [`crys`].

pub mod crys;

use jni::objects::{JByteArray, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jint, jstring, JNI_TRUE};
use jni::JNIEnv;
use lra_kernel::form::{self, check, ini_get, ini_set, team_fields, Kind, Page};
use lra_kernel::layout::{list_swipes, Layout, Platform as Os, PxRect};
use lra_kernel::names::parse_name_list;
use lra_kernel::platform::{Action, LogLevel, OcrRequest, PResult, Platform, PlatformError, TextLine};
use lra_kernel::raid::{self, Lists, RaidBot};
use lra_kernel::settings::{complete_legacy_ini, Settings};
use lra_kernel::vision::Frame;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static STOP: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);

/// List distance of one v1 wheel notch on a phone, in reference px. [UNVERIFIED on mobile]
/// Same default as the PC tool's `--notch-px`.
const NOTCH_PX: f32 = 60.0;

struct Android<'a> {
    env: JNIEnv<'a>,
    bridge: JObject<'a>,
    layout: Layout,
    inset: f32,
}

type JResult<T> = jni::errors::Result<T>;

impl<'a> Android<'a> {
    /// Block while paused; Err(Stopped) once stopped.
    fn gate(&self) -> PResult<()> {
        while PAUSED.load(Ordering::Relaxed) && !STOP.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
        if STOP.load(Ordering::Relaxed) {
            Err(PlatformError::Stopped)
        } else {
            Ok(())
        }
    }

    /// Turn a JNI error into a PlatformError, clearing any pending Java exception.
    fn jerr(&mut self, e: jni::errors::Error) -> PlatformError {
        if self.env.exception_check().unwrap_or(false) {
            let _ = self.env.exception_describe();
            let _ = self.env.exception_clear();
        }
        PlatformError::Other(format!("Android bridge: {e}"))
    }

    fn capture_raw(&mut self) -> JResult<Vec<u8>> {
        let bridge = &self.bridge;
        self.env.with_local_frame(8, |env| -> JResult<Vec<u8>> {
            let v = env.call_method(bridge, "capture", "()[B", &[])?.l()?;
            if v.is_null() {
                return Ok(vec![]);
            }
            let arr = JByteArray::from(v);
            env.convert_byte_array(&arr)
        })
    }

    fn ocr_lines_json(&mut self, img: &Frame) -> JResult<String> {
        let bridge = &self.bridge;
        self.env.with_local_frame(8, |env| -> JResult<String> {
            let arr = env.byte_array_from_slice(&img.rgba)?;
            let v = env
                .call_method(
                    bridge,
                    "ocrLines",
                    "([BII)Ljava/lang/String;",
                    &[JValue::Object(&arr), JValue::Int(img.width as i32), JValue::Int(img.height as i32)],
                )?
                .l()?;
            if v.is_null() {
                return Ok("[]".into());
            }
            let s = JString::from(v);
            let out: String = env.get_string(&s)?.into();
            Ok(out)
        })
    }

    fn call_bool(&mut self, name: &str, sig: &str, args: &[JValue]) -> JResult<bool> {
        let bridge = &self.bridge;
        self.env.with_local_frame(8, |env| -> JResult<bool> { env.call_method(bridge, name, sig, args)?.z() })
    }

    fn safe_inset(&mut self) -> JResult<f32> {
        let bridge = &self.bridge;
        self.env.with_local_frame(4, |env| -> JResult<f32> { env.call_method(bridge, "safeInset", "()F", &[])?.f() })
    }

    fn gesture_ok(&mut self, ok: JResult<bool>, what: &str) -> PResult<()> {
        match ok {
            Ok(true) => Ok(()),
            Ok(false) => Err(PlatformError::Other(format!("{what} was cancelled"))),
            Err(e) => Err(self.jerr(e)),
        }
    }

    fn grab(&mut self) -> PResult<Frame> {
        let raw = self.capture_raw().map_err(|e| self.jerr(e))?;
        frame_from(&raw).ok_or_else(|| PlatformError::NoGame("screenshot failed (is the accessibility service still on?)".into()))
    }
}

fn frame_from(raw: &[u8]) -> Option<Frame> {
    if raw.len() < 8 {
        return None;
    }
    let w = u32::from_le_bytes(raw[0..4].try_into().ok()?);
    let h = u32::from_le_bytes(raw[4..8].try_into().ok()?);
    if raw.len() != 8 + (w as usize * h as usize * 4) {
        return None;
    }
    Some(Frame::new(w, h, raw[8..].to_vec()))
}

fn parse_lines(json_text: &str) -> Vec<TextLine> {
    let Ok(Value::Array(a)) = serde_json::from_str::<Value>(json_text) else { return vec![] };
    a.iter()
        .filter_map(|l| {
            let t = l.get("t")?.as_str()?.to_string();
            let r = l.get("r")?.as_array()?;
            let f = |i: usize| r.get(i).and_then(Value::as_f64).map(|v| v as f32);
            Some(TextLine { text: t, rect: PxRect { x0: f(0)?, y0: f(1)?, x1: f(2)?, y1: f(3)? } })
        })
        .collect()
}

impl<'a> Platform for Android<'a> {
    fn capture(&mut self) -> PResult<Frame> {
        self.gate()?;
        self.grab()
    }

    fn ocr(&mut self, img: &Frame, _req: &OcrRequest) -> PResult<String> {
        Ok(self.ocr_lines(img)?.into_iter().map(|l| l.text).collect::<Vec<_>>().join("\n"))
    }

    fn ocr_lines(&mut self, img: &Frame) -> PResult<Vec<TextLine>> {
        self.gate()?;
        let j = self.ocr_lines_json(img).map_err(|e| self.jerr(e))?;
        Ok(parse_lines(&j))
    }

    fn act(&mut self, action: Action) -> PResult<()> {
        self.gate()?;
        match action {
            Action::Tap { x, y } => {
                let ok = self.call_bool("tap", "(FF)Z", &[JValue::Float(x), JValue::Float(y)]);
                self.gesture_ok(ok, "tap")
            }
            Action::Back { .. } => {
                let ok = self.call_bool("back", "()Z", &[]);
                self.gesture_ok(ok, "back")
            }
            Action::Fling { x, y0, y1 } => {
                let ok = self.call_bool("swipe", "(FFFI)Z", &[JValue::Float(x), JValue::Float(y0), JValue::Float(y1), JValue::Int(150)]);
                self.gesture_ok(ok, "swipe")
            }
            Action::Scroll { x, y, notches, to_end } => {
                for sw in list_swipes(&self.layout, x, y, notches, to_end, NOTCH_PX) {
                    self.gate()?;
                    let msg = format!("swipe x={:.0} y {:.0} -> {:.0}", sw.x, sw.y0, sw.y1);
                    self.log(LogLevel::Debug, &msg);
                    let ok = self.call_bool(
                        "swipe",
                        "(FFFI)Z",
                        &[JValue::Float(sw.x), JValue::Float(sw.y0), JValue::Float(sw.y1), JValue::Int(800)],
                    );
                    self.gesture_ok(ok, "swipe")?;
                }
                Ok(())
            }
        }
    }

    fn sleep(&mut self, ms: u64) -> PResult<()> {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            self.gate()?;
            let now = Instant::now();
            if now >= end {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(50).min(end - now));
        }
    }

    fn now_ms(&self) -> i64 {
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
    }

    fn log(&mut self, level: LogLevel, msg: &str) {
        let lvl = match level {
            LogLevel::Debug => 0,
            LogLevel::Info => 1,
            LogLevel::Warn => 2,
            LogLevel::Error => 3,
        };
        let bridge = &self.bridge;
        let _ = self.env.with_local_frame(4, |env| -> JResult<()> {
            let s = env.new_string(msg)?;
            env.call_method(bridge, "log", "(ILjava/lang/String;)V", &[JValue::Int(lvl), JValue::Object(&s)])?;
            Ok(())
        });
        if self.env.exception_check().unwrap_or(false) {
            let _ = self.env.exception_clear();
        }
    }

    /// v1's `<tag>/<time>.png` screenshots (gold drops, EX drops, daily reward) go to the
    /// phone's Pictures/LinkRaid/<tag> folder.
    fn save_screenshot(&mut self, frame: &Frame, tag: &str) -> PResult<()> {
        let bridge = &self.bridge;
        let r = self.env.with_local_frame(8, |env| -> JResult<()> {
            let arr = env.byte_array_from_slice(&frame.rgba)?;
            let t = env.new_string(tag)?;
            env.call_method(
                bridge,
                "saveImage",
                "([BIILjava/lang/String;)V",
                &[JValue::Object(&arr), JValue::Int(frame.width as i32), JValue::Int(frame.height as i32), JValue::Object(&t)],
            )?;
            Ok(())
        });
        r.map_err(|e| self.jerr(e))
    }

    /// v1 `setup_text_locations`: re-read the screen size (rotation, split screen).
    fn layout(&mut self) -> PResult<Layout> {
        let f = self.grab()?;
        if f.width >= f.height {
            self.layout = Layout::new(f.width, f.height, Os::Mobile).with_safe_area(self.inset, self.inset);
        }
        Ok(self.layout)
    }

    fn load_text(&mut self, name: &str) -> Option<String> {
        let bridge = &self.bridge;
        let r = self.env.with_local_frame(4, |env| -> JResult<Option<String>> {
            let n = env.new_string(name)?;
            let v = env.call_method(bridge, "loadText", "(Ljava/lang/String;)Ljava/lang/String;", &[JValue::Object(&n)])?.l()?;
            if v.is_null() {
                return Ok(None);
            }
            let s: String = env.get_string(&JString::from(v))?.into();
            Ok(Some(s))
        });
        if self.env.exception_check().unwrap_or(false) {
            let _ = self.env.exception_clear();
        }
        r.ok().flatten()
    }

    fn save_text(&mut self, name: &str, text: &str) -> PResult<()> {
        let bridge = &self.bridge;
        let r = self.env.with_local_frame(4, |env| -> JResult<()> {
            let n = env.new_string(name)?;
            let t = env.new_string(text)?;
            env.call_method(bridge, "saveText", "(Ljava/lang/String;Ljava/lang/String;)V", &[JValue::Object(&n), JValue::Object(&t)])?;
            Ok(())
        });
        r.map_err(|e| self.jerr(e))
    }

    fn http_get(&mut self, url: &str) -> Option<String> {
        let bridge = &self.bridge;
        let r = self.env.with_local_frame(4, |env| -> JResult<Option<String>> {
            let u = env.new_string(url)?;
            let v = env.call_method(bridge, "httpGet", "(Ljava/lang/String;)Ljava/lang/String;", &[JValue::Object(&u)])?.l()?;
            if v.is_null() {
                return Ok(None);
            }
            let s = JString::from(v);
            let out: String = env.get_string(&s)?.into();
            Ok(Some(out))
        });
        match r {
            Ok(v) => v,
            Err(_) => {
                let _ = self.env.exception_clear();
                None
            }
        }
    }
}

fn run_inner(env: JNIEnv, bridge: JObject, ini: &str, friends: &str, hates: &str, version: &str) -> Value {
    STOP.store(false, Ordering::Relaxed);
    PAUSED.store(false, Ordering::Relaxed);
    let settings = match Settings::from_legacy_ini(&complete_legacy_ini(ini)).and_then(|s| s.resolve().map(|_| s)) {
        Ok(s) => s,
        Err(e) => return json!({"ok": false, "error": format!("Settings: {}", e.0)}),
    };
    let mut shell = Android { env, bridge, layout: Layout::new(1, 1, Os::Mobile), inset: 0.0 };
    // The app starts the run and then opens the game: wait for it to be in front (landscape).
    let first = loop {
        let f = match shell.capture() {
            Ok(f) => f,
            Err(PlatformError::Stopped) => return json!({"ok": true, "stopped": true}),
            Err(e) => return json!({"ok": false, "error": e.to_string()}),
        };
        if f.width >= f.height {
            break f;
        }
        if shell.sleep(1000).is_err() {
            return json!({"ok": true, "stopped": true});
        }
    };
    shell.inset = shell.safe_inset().unwrap_or(0.0);
    shell.layout = Layout::new(first.width, first.height, Os::Mobile).with_safe_area(shell.inset, shell.inset);
    let msg = format!("layout {}x{} safe {}", first.width, first.height, shell.inset);
    shell.log(LogLevel::Info, &msg);

    // v1 module setup: boss schedule, friends / hates / community
    let schedule = match shell.http_get(raid::BOSS_SCHEDULE_URL) {
        Some(s) => {
            let v = raid::parse_boss_schedule(&s);
            let msg = format!("Fetched boss schedule with {} entries", v.len());
            shell.log(LogLevel::Info, &msg);
            v
        }
        None => {
            shell.log(LogLevel::Warn, "Could not fetch boss schedule, falling back to config.");
            vec![]
        }
    };
    let mut lists = Lists { friends: parse_name_list(friends), hates: parse_name_list(hates), community: vec![] };
    if settings.general.join_community {
        match shell.http_get(raid::COMMUNITY_URL) {
            Some(t) => lists.community = parse_name_list(&t),
            None => shell.log(LogLevel::Error, "Failed to fetch community members list."),
        }
    }
    let mut bot = match RaidBot::new(&mut shell, lra_kernel::regions::builtin(), settings, lists, schedule, version) {
        Ok(b) => b,
        Err(e) => return json!({"ok": false, "error": e.to_string()}),
    };
    match bot.run() {
        Ok(()) | Err(PlatformError::Stopped) => json!({"ok": true, "stopped": true}),
        Err(e) => json!({"ok": false, "error": e.to_string()}),
    }
}

fn jstr(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(|v| v.into()).unwrap_or_default()
}

fn out(env: &mut JNIEnv, s: &str) -> jstring {
    env.new_string(s).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// `Native.run(bridge, ini, friends, hates, version): String` (JSON: ok, stopped, error).
/// Blocks until the bot stops; call it on a worker thread.
#[no_mangle]
pub extern "system" fn Java_io_github_thefrozenfishy_linkraid_Native_run<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    bridge: JObject<'l>,
    ini: JString<'l>,
    friends: JString<'l>,
    hates: JString<'l>,
    version: JString<'l>,
) -> jstring {
    let (ini, friends, hates, version) = (jstr(&mut env, &ini), jstr(&mut env, &friends), jstr(&mut env, &hates), jstr(&mut env, &version));
    // SAFETY of unsafe_clone: the clone is only used on this thread for the duration of the call.
    let env2 = unsafe { env.unsafe_clone() };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_inner(env2, bridge, &ini, &friends, &hates, &version)))
        .unwrap_or_else(|p| {
            let msg = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            json!({"ok": false, "error": format!("internal error: {msg}")})
        });
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    out(&mut env, &res.to_string())
}

/// `Native.stop()`: ends the run after the current step.
#[no_mangle]
pub extern "system" fn Java_io_github_thefrozenfishy_linkraid_Native_stop(_env: JNIEnv, _class: JClass) {
    STOP.store(true, Ordering::Relaxed);
}

/// `Native.setPaused(paused)`.
#[no_mangle]
pub extern "system" fn Java_io_github_thefrozenfishy_linkraid_Native_setPaused(_env: JNIEnv, _class: JClass, paused: jboolean) {
    PAUSED.store(paused == JNI_TRUE, Ordering::Relaxed);
}

// ------------------------------------------------------------------ the settings screen

fn kind_json(k: Kind) -> Value {
    match k {
        Kind::Bool => json!({"type": "bool"}),
        Kind::Text => json!({"type": "text"}),
        Kind::OptText => json!({"type": "text", "optional": true}),
        Kind::Diff => json!({"type": "level"}),
        Kind::OptDiff => json!({"type": "level", "optional": true}),
        Kind::DiffList => json!({"type": "levels"}),
        // the elements are shown as their icons (res/drawable-nodpi/element_<name>.png)
        Kind::Choice(o) => json!({"type": "choice", "options": o, "icons": std::ptr::eq(o, form::ELEMENTS)}),
        Kind::Speed => json!({"type": "speed"}),
    }
}

/// The settings screen as JSON: pages (title, intro, fields) without the PC-only settings, and
/// the per-level team keys.
pub fn form_json() -> Value {
    let pages: Vec<Value> = Page::ALL
        .iter()
        .map(|p| {
            let fields: Vec<Value> = form::FIELDS
                .iter()
                .filter(|f| f.page == *p && !form::pc_only(f))
                .map(|f| {
                    json!({
                        "section": f.section,
                        "key": f.key,
                        "label": f.label,
                        "help": f.help,
                        "kind": kind_json(f.kind),
                        "needs": f.needs,
                    })
                })
                .collect();
            json!({
                "id": format!("{p:?}"),
                "title": p.title(),
                "intro": p.intro(),
                "teams": *p == Page::Teams,
                "lists": *p == Page::Joining,
                "pvp_list": *p == Page::Chores,
                "fields": fields,
            })
        })
        .collect();
    let teams: Vec<Value> = team_fields().into_iter().map(|(k, l)| json!({"key": k, "label": l})).collect();
    json!({"pages": pages, "teams": teams})
}

/// Why the bot would refuse these settings ("" = fine).
pub fn problems(ini: &str) -> String {
    match Settings::from_legacy_ini(&complete_legacy_ini(ini)).and_then(|s| s.resolve().map(|_| ())) {
        Ok(()) => String::new(),
        Err(e) => e.0,
    }
}

/// Why `value` is not valid for `[section] key` ("" = fine).
pub fn check_field(section: &str, key: &str, value: &str) -> String {
    match form::FIELDS.iter().find(|f| f.section == section && f.key == key) {
        Some(f) => check(f.kind, value).err().unwrap_or_default(),
        None => String::new(),
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_thefrozenfishy_linkraid_Native_form<'l>(mut env: JNIEnv<'l>, _class: JClass<'l>) -> jstring {
    out(&mut env, &form_json().to_string())
}

/// `Native.aspectTested(width, height)`: whether the tools have been tested on this screen shape
/// (exedra_core::layout::TESTED_ASPECT); the app warns when not.
#[no_mangle]
pub extern "system" fn Java_io_github_thefrozenfishy_linkraid_Native_aspectTested<'l>(_env: JNIEnv<'l>, _class: JClass<'l>, w: jint, h: jint) -> jboolean {
    (w > 0 && h > 0 && lra_kernel::layout::aspect_tested(w as u32, h as u32)) as jboolean
}

/// `Native.complete(ini)`: the ini with every default filled in (v1 writes it back like this).
#[no_mangle]
pub extern "system" fn Java_io_github_thefrozenfishy_linkraid_Native_complete<'l>(mut env: JNIEnv<'l>, _class: JClass<'l>, ini: JString<'l>) -> jstring {
    let ini = jstr(&mut env, &ini);
    out(&mut env, &complete_legacy_ini(&ini))
}

#[no_mangle]
pub extern "system" fn Java_io_github_thefrozenfishy_linkraid_Native_iniGet<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    ini: JString<'l>,
    section: JString<'l>,
    key: JString<'l>,
) -> jstring {
    let (i, s, k) = (jstr(&mut env, &ini), jstr(&mut env, &section), jstr(&mut env, &key));
    out(&mut env, &ini_get(&i, &s, &k))
}

#[no_mangle]
pub extern "system" fn Java_io_github_thefrozenfishy_linkraid_Native_iniSet<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    ini: JString<'l>,
    section: JString<'l>,
    key: JString<'l>,
    value: JString<'l>,
) -> jstring {
    let (i, s, k, v) = (jstr(&mut env, &ini), jstr(&mut env, &section), jstr(&mut env, &key), jstr(&mut env, &value));
    out(&mut env, &ini_set(&i, &s, &k, &v))
}

#[no_mangle]
pub extern "system" fn Java_io_github_thefrozenfishy_linkraid_Native_check<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    section: JString<'l>,
    key: JString<'l>,
    value: JString<'l>,
) -> jstring {
    let (s, k, v) = (jstr(&mut env, &section), jstr(&mut env, &key), jstr(&mut env, &value));
    out(&mut env, &check_field(&s, &k, &v))
}

#[no_mangle]
pub extern "system" fn Java_io_github_thefrozenfishy_linkraid_Native_problems<'l>(mut env: JNIEnv<'l>, _class: JClass<'l>, ini: JString<'l>) -> jstring {
    let i = jstr(&mut env, &ini);
    out(&mut env, &problems(&i))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bridge_formats() {
        let mut raw = vec![];
        raw.extend_from_slice(&2u32.to_le_bytes());
        raw.extend_from_slice(&1u32.to_le_bytes());
        raw.extend_from_slice(&[1, 2, 3, 255, 4, 5, 6, 255]);
        let f = frame_from(&raw).unwrap();
        assert_eq!((f.width, f.height, f.pixel(1, 0)), (2, 1, [4, 5, 6, 255]));
        assert!(frame_from(&raw[..10]).is_none());
        let l = parse_lines(r#"[{"t":"Join","r":[10,20,110,40]},{"t":"x"}]"#);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].rect.center(), (60.0, 30.0));
    }

    #[test]
    fn form_has_no_pc_only_settings() {
        let f = form_json().to_string();
        assert!(f.contains("\"join_diff\"") && f.contains("Who to join"));
        assert!(!f.contains("exe_name") && !f.contains("document_crys_when_out_of_qp"));
        assert_eq!(form_json()["teams"].as_array().unwrap().len(), 21);
    }

    #[test]
    fn checks_and_problems() {
        assert_eq!(check_field("general", "join_diff", "4,8-12"), "");
        assert_ne!(check_field("general", "join_diff", "4-x"), "");
        assert_eq!(problems(""), "");
    }
}
