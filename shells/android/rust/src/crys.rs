//! The crys reader's JNI bridge: the app's crys mode calls `CrysNative.run(bridge, optionsJson,
//! existingJson)` on a worker thread; the kernel drives the reading loop and calls back into the
//! Kotlin `CrysBridge` object for screenshots, gestures, OCR, logging and saving.
//! `CrysNative.stop()` / `CrysNative.setPaused()` come from the overlay buttons on the UI thread.
//!
//! Kotlin side (io.github.thefrozenfishy.linkraid.crys.CrysBridge):
//!   capture(): ByteArray           8-byte header (u32 LE width, height) + RGBA pixels
//!   tap(x: Float, y: Float): Boolean
//!   swipe(x: Float, y0: Float, y1: Float, ms: Int): Boolean   drag, then hold still (no fling, no tap)
//!   ocrLines(rgba: ByteArray, w: Int, h: Int): String         JSON [{"t": text, "r": [x0,y0,x1,y1]}]
//!   safeInset(): Float              display-cutout inset in px (used left and right)
//!   log(level: Int, msg: String)    0 debug, 1 info, 2 warn, 3 error
//!   saveResult(json: String)
//!   httpGet(url: String): String?

use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jstring, JNI_TRUE};
use jni::{JNIEnv, JavaVM};
use crys_kernel::crys::{self, CrysNames, CrysOptions, CrysReader};
use crys_kernel::layout::{phone_swipes, Layout, Platform as Os, PxRect};
use crys_kernel::platform::{Action, LogLevel, OcrRequest, PResult, Platform, PlatformError, TextLine};
use crys_kernel::vision::Frame;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static STOP: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);

/// Same default as the PC tool's `--notch-px` (only used for exact grid paging).
const NOTCH_PX: f32 = 72.6;

struct Android<'a> {
    env: JNIEnv<'a>,
    bridge: JObject<'a>,
    layout: Layout,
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

    fn swipe(&mut self, x: f32, y0: f32, y1: f32, ms: i32) -> PResult<()> {
        let ok = self
            .call_bool("swipe", "(FFFI)Z", &[JValue::Float(x), JValue::Float(y0), JValue::Float(y1), JValue::Int(ms)])
            .map_err(|e| self.jerr(e))?;
        if ok {
            Ok(())
        } else {
            Err(PlatformError::Other("swipe was cancelled".into()))
        }
    }
}

fn frame_from(raw: &[u8]) -> Option<Frame> {
    if raw.len() < 8 {
        return None;
    }
    let w = u32::from_le_bytes(raw[0..4].try_into().ok()?);
    let h = u32::from_le_bytes(raw[4..8].try_into().ok()?);
    if raw.len() != 8 + (w * h * 4) as usize {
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
        let raw = self.capture_raw().map_err(|e| self.jerr(e))?;
        frame_from(&raw).ok_or_else(|| PlatformError::NoGame("screenshot failed (is the accessibility service still on?)".into()))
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
                let ok = self.call_bool("tap", "(FF)Z", &[JValue::Float(x), JValue::Float(y)]).map_err(|e| self.jerr(e))?;
                if ok {
                    Ok(())
                } else {
                    Err(PlatformError::Other("tap was cancelled".into()))
                }
            }
            Action::Scroll { x, y, notches, to_end } => {
                for sw in phone_swipes(&self.layout, x, y, notches, to_end, NOTCH_PX) {
                    self.gate()?;
                    let msg = format!("swipe x={:.0} y {:.0} -> {:.0}", sw.x, sw.y0, sw.y1);
                    self.log(LogLevel::Debug, &msg);
                    self.swipe(sw.x, sw.y0, sw.y1, 800)?;
                }
                Ok(())
            }
            Action::Back { .. } | Action::Fling { .. } => Err(PlatformError::Other("not used by the crys reader".into())),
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

    fn save_screenshot(&mut self, _frame: &Frame, _tag: &str) -> PResult<()> {
        Ok(()) // debug image dumps are a PC feature
    }

    fn layout(&mut self) -> PResult<Layout> {
        Ok(self.layout)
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

/// Call `Bridge.saveResult(json)` from inside the kernel's save callback (which can't borrow the
/// platform): fetch this thread's JNIEnv again from the VM.
fn save_via(vm: &JavaVM, bridge: &GlobalRef, json_text: &str) {
    let Ok(mut env) = vm.get_env() else { return };
    let _ = env.with_local_frame(4, |env| -> JResult<()> {
        let s = env.new_string(json_text)?;
        env.call_method(bridge.as_obj(), "saveResult", "(Ljava/lang/String;)V", &[JValue::Object(&s)])?;
        Ok(())
    });
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
}

fn run_inner(env: JNIEnv, bridge: JObject, options: &str, existing: &str) -> Value {
    STOP.store(false, Ordering::Relaxed);
    PAUSED.store(false, Ordering::Relaxed);
    let opts: Value = serde_json::from_str(options).unwrap_or(json!({}));
    let vm = match env.get_java_vm() {
        Ok(vm) => vm,
        Err(e) => return json!({"ok": false, "error": format!("JNI: {e}")}),
    };
    let global = match env.new_global_ref(&bridge) {
        Ok(g) => g,
        Err(e) => return json!({"ok": false, "error": format!("JNI: {e}")}),
    };

    let mut shell = Android { env, bridge, layout: Layout::new(1, 1, Os::Mobile) };
    let first = match shell.capture() {
        Ok(f) => f,
        Err(e) => return json!({"ok": false, "error": format!("{e:?}")}),
    };
    if first.height > first.width {
        return json!({"ok": false, "error": "The screen is in portrait. Open the game first."});
    }
    let inset = shell.safe_inset().unwrap_or(0.0);
    shell.layout = Layout::new(first.width, first.height, Os::Mobile).with_safe_area(inset, inset);
    let msg = format!("layout {}x{} safe {inset}", first.width, first.height);
    shell.log(LogLevel::Debug, &msg);

    // the crys reroller: same overlay, same bridge; targets in the options
    if opts.get("tool").and_then(Value::as_str) == Some("reroll") {
        let targets: Vec<crys_kernel::reroll::Target> = opts
            .get("targets")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|t| {
                        let effect = crys_kernel::reroll::Effect::from_key(t.get("effect")?.as_str()?)?;
                        let min_tier = t.get("min_tier").and_then(Value::as_u64).unwrap_or(10).clamp(9, 10) as u8;
                        Some(crys_kernel::reroll::Target { effect, min_tier })
                    })
                    .collect()
            })
            .unwrap_or_default();
        if targets.is_empty() {
            return json!({"ok": false, "error": "No reroll targets set"});
        }
        let ro = crys_kernel::reroll::RerollOptions {
            targets,
            sleep_multiplier: opts.get("sleep").and_then(Value::as_f64).unwrap_or(1.0) as f32,
            debug: false,
        };
        let mut r = match crys_kernel::reroll::Reroller::new(&mut shell, ro) {
            Ok(r) => r,
            Err(e) => return json!({"ok": false, "error": format!("{e:?}")}),
        };
        return match r.run() {
            Ok(()) => json!({"ok": true, "stopped": false, "kioku": 0}),
            Err(PlatformError::Stopped) => json!({"ok": true, "stopped": true, "kioku": 0}),
            Err(PlatformError::NoGame(m)) | Err(PlatformError::Other(m)) => json!({"ok": false, "error": m}),
        };
    }

    let names = match (shell.http_get(crys::STYLE_URL), shell.http_get(crys::ABILITY_URL)) {
        (Some(s), Some(a)) => CrysNames::from_master_lists(&s, &a).unwrap_or_else(|_| CrysNames::bundled()),
        _ => CrysNames::bundled(),
    };
    let crys_opts = CrysOptions {
        skip_crys: opts.get("skip_crys").and_then(Value::as_bool).unwrap_or(false),
        sleep_multiplier: opts.get("sleep").and_then(Value::as_f64).unwrap_or(1.0) as f32,
        version: opts.get("version").and_then(Value::as_str).unwrap_or("apk").to_string(),
        debug: false,
    };
    let existing = crys::load_result(existing);
    let save = |m: &serde_json::Map<String, Value>| save_via(&vm, &global, &crys::result_to_json(m));
    let mut reader = match CrysReader::new(&mut shell, crys_kernel::regions::crys(), names, crys_opts, existing, save) {
        Ok(r) => r,
        Err(e) => return json!({"ok": false, "error": format!("{e:?}")}),
    };
    let res = reader.run();
    let result = crys::result_to_json(&reader.result);
    let kioku = reader.result.len();
    drop(reader);
    save_via(&vm, &global, &result);
    match res {
        Ok(()) => json!({"ok": true, "stopped": false, "kioku": kioku}),
        Err(PlatformError::Stopped) => json!({"ok": true, "stopped": true, "kioku": kioku}),
        Err(PlatformError::NoGame(m)) | Err(PlatformError::Other(m)) => json!({"ok": false, "error": m, "kioku": kioku}),
    }
}

/// `CrysNative.run(bridge, optionsJson, existingJson): String` (JSON: ok, stopped, kioku, error).
/// Blocks until the run ends; call it on a worker thread.
#[no_mangle]
pub extern "system" fn Java_io_github_thefrozenfishy_linkraid_crys_CrysNative_run<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    bridge: JObject<'l>,
    options: JString<'l>,
    existing: JString<'l>,
) -> jstring {
    let read = |env: &mut JNIEnv, s: &JString| -> String { env.get_string(s).map(|v| v.into()).unwrap_or_default() };
    let options = read(&mut env, &options);
    let existing = read(&mut env, &existing);
    // SAFETY of unsafe_clone: the clone is only used on this thread for the duration of the call.
    let env2 = unsafe { env.unsafe_clone() };
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_inner(env2, bridge, &options, &existing)))
        .unwrap_or_else(|p| {
            let msg = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            json!({"ok": false, "error": format!("internal error: {msg}")})
        });
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    env.new_string(out.to_string()).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// `CrysNative.stop()`: ends the run after the current step (progress is saved per kioku).
#[no_mangle]
pub extern "system" fn Java_io_github_thefrozenfishy_linkraid_crys_CrysNative_stop(_env: JNIEnv, _class: JClass) {
    STOP.store(true, Ordering::Relaxed);
}

/// `CrysNative.setPaused(paused)`.
#[no_mangle]
pub extern "system" fn Java_io_github_thefrozenfishy_linkraid_crys_CrysNative_setPaused(_env: JNIEnv, _class: JClass, paused: jboolean) {
    PAUSED.store(paused == JNI_TRUE, Ordering::Relaxed);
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
        let l = parse_lines(r#"[{"t":"Boost Effect","r":[10,20,110,40]},{"t":"x"}]"#);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].rect.center(), (60.0, 30.0));
    }
}
