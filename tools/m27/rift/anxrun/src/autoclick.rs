use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_void};

type Id = *mut c_void;

extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Id;
    fn objc_msgSend();
    fn dispatch_time(when: u64, delta: i64) -> u64;
    fn dispatch_after_f(when: u64, queue: Id, ctx: *mut c_void, work: extern "C" fn(*mut c_void));
    static _dispatch_main_q: c_void;
}

unsafe fn sel(s: &str) -> Id {
    let c = CString::new(s).unwrap();
    sel_registerName(c.as_ptr())
}

unsafe fn cls(s: &str) -> Id {
    let c = CString::new(s).unwrap();
    objc_getClass(c.as_ptr())
}

unsafe fn send0(o: Id, s: &str) -> Id {
    let f: unsafe extern "C" fn(Id, Id) -> Id = std::mem::transmute(objc_msgSend as *const ());
    f(o, sel(s))
}

unsafe fn send1(o: Id, s: &str, a: Id) -> Id {
    let f: unsafe extern "C" fn(Id, Id, Id) -> Id = std::mem::transmute(objc_msgSend as *const ());
    f(o, sel(s), a)
}

unsafe fn send_idx(o: Id, s: &str, i: usize) -> Id {
    let f: unsafe extern "C" fn(Id, Id, usize) -> Id = std::mem::transmute(objc_msgSend as *const ());
    f(o, sel(s), i)
}

unsafe fn count(o: Id) -> usize {
    let f: unsafe extern "C" fn(Id, Id) -> usize = std::mem::transmute(objc_msgSend as *const ());
    f(o, sel("count"))
}

unsafe fn is_kind(o: Id, c: Id) -> bool {
    let f: unsafe extern "C" fn(Id, Id, Id) -> u8 = std::mem::transmute(objc_msgSend as *const ());
    f(o, sel("isKindOfClass:"), c) != 0
}

unsafe fn title(o: Id) -> String {
    let t = send0(o, "title");
    if t.is_null() {
        return String::new();
    }
    let p = send0(t, "UTF8String") as *const c_char;
    if p.is_null() {
        return String::new();
    }
    CStr::from_ptr(p).to_string_lossy().into_owned()
}

unsafe fn find(v: Id, want: &str, button: Id, seen: &mut Vec<String>) -> Id {
    if v.is_null() {
        return std::ptr::null_mut();
    }
    if is_kind(v, button) {
        let t = title(v);
        if t == want {
            let en: unsafe extern "C" fn(Id, Id) -> u8 = std::mem::transmute(objc_msgSend as *const ());
            if en(v, sel("isEnabled")) != 0 {
                return v;
            }
        }
        if !t.is_empty() {
            seen.push(t);
        }
    }
    let subs = send0(v, "subviews");
    if subs.is_null() {
        return std::ptr::null_mut();
    }
    for i in 0..count(subs) {
        let r = find(send_idx(subs, "objectAtIndex:", i), want, button, seen);
        if !r.is_null() {
            return r;
        }
    }
    std::ptr::null_mut()
}

struct Job {
    title: String,
}

extern "C" fn fire(ctx: *mut c_void) {
    let job = unsafe { Box::from_raw(ctx as *mut Job) };
    unsafe {
        let button = cls("NSButton");
        let app = send0(cls("NSApplication"), "sharedApplication");
        let wins = send0(app, "windows");
        let mut seen = vec![];
        let n = if wins.is_null() { 0 } else { count(wins) };
        let key = send0(app, "keyWindow");
        let mut order: Vec<Id> = vec![];
        if !key.is_null() { order.push(key); }
        for i in 0..n {
            let w = send_idx(wins, "objectAtIndex:", i);
            let sheet = send0(w, "attachedSheet");
            if !sheet.is_null() { order.push(sheet); }
            order.push(w);
        }
        for w in order {
            let root = send0(send0(w, "contentView"), "superview");
            let root = if root.is_null() { send0(w, "contentView") } else { root };
            let b = find(root, &job.title, button, &mut seen);
            if !b.is_null() {
                let act = send0(b, "action");
                let tgt = send0(b, "target");
                eprintln!("anxrun: autoclick '{}' -> invoke (tgt {} act {})", job.title, !tgt.is_null(), !act.is_null());
                if !act.is_null() {
                    let f: unsafe extern "C" fn(Id, Id, Id, Id, Id) -> Id = std::mem::transmute(objc_msgSend as *const ());
                    f(app, sel("sendAction:to:from:"), act, tgt, b);
                } else {
                    send1(b, "performClick:", std::ptr::null_mut());
                }
                return;
            }
        }
        eprintln!("anxrun: autoclick '{}' not found in {} windows, buttons seen: {:?}", job.title, n, seen);
    }
}

extern "C" fn poll(_ctx: *mut c_void) {
    if let Ok(t) = std::fs::read_to_string("/tmp/anx_click") {
        let _ = std::fs::remove_file("/tmp/anx_click");
        for line in t.lines() {
            let line = line.trim();
            if !line.is_empty() {
                fire(Box::into_raw(Box::new(Job { title: line.to_string() })) as *mut c_void);
            }
        }
    }
    unsafe {
        let when = dispatch_time(0, 1_000_000_000);
        dispatch_after_f(when, &_dispatch_main_q as *const c_void as Id, std::ptr::null_mut(), poll);
    }
}

pub fn arm() {
    let spec = match std::env::var("ANX_AUTOCLICK") {
        Ok(s) => s,
        Err(_) => return,
    };
    unsafe {
        let when = dispatch_time(0, 5_000_000_000);
        dispatch_after_f(when, &_dispatch_main_q as *const c_void as Id, std::ptr::null_mut(), poll);
    }
    for part in spec.split(',') {
        let (t, secs) = match part.rsplit_once('@') {
            Some((t, s)) => (t.to_string(), s.parse::<i64>().unwrap_or(60)),
            None => (part.to_string(), 60),
        };
        eprintln!("anxrun: autoclick armed '{}' at +{}s", t, secs);
        let job = Box::into_raw(Box::new(Job { title: t }));
        unsafe {
            let when = dispatch_time(0, secs * 1_000_000_000);
            dispatch_after_f(when, &_dispatch_main_q as *const c_void as Id, job as *mut c_void, fire);
        }
    }
}
