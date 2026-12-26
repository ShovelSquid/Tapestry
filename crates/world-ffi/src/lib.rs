//! The C interface in `include/tapestry_world.h`.

use std::ffi::{CStr, CString, c_char, c_int};
use std::path::Path;

use serde_json::{Value, json};
use tapestry_world::World;

pub struct TWWorld {
    world: World,
}

fn text<'a>(s: *const c_char) -> Option<&'a str> {
    if s.is_null() {
        return None;
    }
    // SAFETY: the caller passes a valid NUL-terminated string.
    unsafe { CStr::from_ptr(s) }.to_str().ok()
}

fn out(value: Value) -> *mut c_char {
    CString::new(value.to_string()).map_or(std::ptr::null_mut(), CString::into_raw)
}

fn reply<T: serde::Serialize>(result: std::io::Result<T>) -> *mut c_char {
    match result {
        Ok(v) => out(json!({ "ok": v })),
        Err(e) => out(json!({ "error": e.to_string() })),
    }
}

fn bad(what: &str) -> *mut c_char {
    out(json!({ "error": format!("{what} is missing or not UTF-8") }))
}

fn with<'a>(world: *mut TWWorld) -> Option<&'a mut World> {
    // SAFETY: a pointer from tw_open, not yet closed, used by one thread.
    unsafe { world.as_mut() }.map(|w| &mut w.world)
}

#[unsafe(no_mangle)]
pub extern "C" fn tw_open(
    package: *const c_char,
    device: *const c_char,
    cache: *const c_char,
    create: c_int,
    error: *mut *mut c_char,
) -> *mut TWWorld {
    let fail = |why: String| {
        if !error.is_null() {
            // SAFETY: the caller passes somewhere to put the reason.
            unsafe { *error = CString::new(why).map_or(std::ptr::null_mut(), CString::into_raw) };
        }
        std::ptr::null_mut()
    };
    let (Some(package), Some(device), Some(cache)) = (text(package), text(device), text(cache)) else {
        return fail("a path or the device name is missing".into());
    };
    let root = Path::new(package);
    if create != 0 && !root.join("world.json").exists() {
        let name = root.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if let Err(e) = World::create(root, &name) {
            return fail(format!("Couldn't make a world at {package}: {e}"));
        }
    }
    match World::open(root, device, Path::new(cache)) {
        Ok(world) => Box::into_raw(Box::new(TWWorld { world })),
        Err(e) => fail(format!("Couldn't open the world at {package}: {e}")),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn tw_close(world: *mut TWWorld) {
    if !world.is_null() {
        // SAFETY: from tw_open, closed once.
        let mut w = unsafe { Box::from_raw(world) };
        let _ = w.world.save();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn tw_manifest(world: *mut TWWorld) -> *mut c_char {
    let Some(w) = with(world) else { return bad("the world") };
    let m = w.manifest();
    out(json!({ "ok": { "name": m.name, "id": m.id } }))
}

#[unsafe(no_mangle)]
pub extern "C" fn tw_list(world: *mut TWWorld) -> *mut c_char {
    let Some(w) = with(world) else { return bad("the world") };
    reply(Ok(w.list()))
}

#[unsafe(no_mangle)]
pub extern "C" fn tw_save_body(
    world: *mut TWWorld,
    rel: *const c_char,
    base: *const c_char,
    body: *const c_char,
) -> *mut c_char {
    let Some(w) = with(world) else { return bad("the world") };
    let (Some(rel), Some(base), Some(body)) = (text(rel), text(base), text(body)) else {
        return bad("the note");
    };
    reply(w.save_body(rel, base, body))
}

#[unsafe(no_mangle)]
pub extern "C" fn tw_create(
    world: *mut TWWorld,
    folder: *const c_char,
    body: *const c_char,
    created: *const c_char,
) -> *mut c_char {
    let Some(w) = with(world) else { return bad("the world") };
    let (Some(folder), Some(body), Some(created)) = (text(folder), text(body), text(created)) else {
        return bad("the new note");
    };
    reply(w.create_note(folder, body, created))
}

#[unsafe(no_mangle)]
pub extern "C" fn tw_delete(world: *mut TWWorld, rel: *const c_char) -> *mut c_char {
    let Some(w) = with(world) else { return bad("the world") };
    let Some(rel) = text(rel) else { return bad("the note") };
    reply(w.delete_note(rel).map(|()| Value::Null))
}

#[unsafe(no_mangle)]
pub extern "C" fn tw_poll(world: *mut TWWorld) -> *mut c_char {
    let Some(w) = with(world) else { return bad("the world") };
    let changed = w.poll();
    reply(w.save().map(|()| changed))
}

#[unsafe(no_mangle)]
pub extern "C" fn tw_free_string(s: *mut c_char) {
    if !s.is_null() {
        // SAFETY: a string this library returned, freed once.
        drop(unsafe { CString::from_raw(s) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take(s: *mut c_char) -> Value {
        let v = serde_json::from_str(unsafe { CStr::from_ptr(s) }.to_str().unwrap()).unwrap();
        tw_free_string(s);
        v
    }

    #[test]
    fn the_c_interface_makes_lists_saves_and_deletes() {
        let base = std::env::temp_dir().join(format!("tapestry-ffi-{}", tapestry_world::world::new_id()));
        let c = |s: &str| CString::new(s).unwrap();
        let (pkg, dev, cache) = (c(&base.join("W.tp").to_string_lossy()), c("phone"), c(&base.join("c").to_string_lossy()));
        let mut err = std::ptr::null_mut();
        let w = tw_open(pkg.as_ptr(), dev.as_ptr(), cache.as_ptr(), 1, &mut err);
        assert!(!w.is_null());
        assert_eq!(take(tw_manifest(w))["ok"]["name"], "W");
        let rel = take(tw_create(w, c("").as_ptr(), c("hi\n").as_ptr(), c("2026-12-26T09:00:00").as_ptr()));
        let rel = rel["ok"].as_str().unwrap().to_owned();
        let saved = take(tw_save_body(w, c(&rel).as_ptr(), c("hi\n").as_ptr(), c("hi *there*\n").as_ptr()));
        assert_eq!(saved["ok"], "hi *there*\n");
        assert_eq!(take(tw_list(w))["ok"][0]["body"], "hi *there*\n");
        assert_eq!(take(tw_poll(w))["ok"], json!([]));
        assert!(take(tw_delete(w, c(&rel).as_ptr()))["error"].is_null());
        assert_eq!(take(tw_list(w))["ok"], json!([]));
        tw_close(w);
        let bad = tw_open(c("/nonexistent/x.tp").as_ptr(), dev.as_ptr(), cache.as_ptr(), 0, &mut err);
        assert!(bad.is_null() && !err.is_null());
        tw_free_string(err);
        std::fs::remove_dir_all(base).unwrap();
    }
}
