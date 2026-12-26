//! Morneye sandboxed QuickJS runtime for `.sflx` addons, matching Electron's
//! `electron/morneye/worker.js` and `runtime.js`.

use futures::channel::oneshot;
use futures::future::BoxFuture;
use rquickjs::context::EvalOptions;
use rquickjs::{Context, Ctx, Exception, Function, Object, Persistent, Runtime, Value};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub type Host = Arc<dyn Fn(String, String) -> BoxFuture<'static, String> + Send + Sync>;

const NO_DEADLINE: u64 = u64::MAX;
#[cfg(test)]
const MEMORY_LIMIT: usize = 64 * 1024 * 1024;
#[cfg(test)]
const MAX_DOWNLOAD_MEMORY_LIMIT: usize = 256 * 1024 * 1024;
const STACK_LIMIT: usize = 512 * 1024;
const START_TIMEOUT_MS: u64 = 30_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MorneyeManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub entry: String,
}

/// Parses a Morneye `.sflx` JSON manifest string.
pub fn parse_morneye_manifest(raw: &str) -> Result<MorneyeManifest, String> {
    let m: MorneyeManifest =
        serde_json::from_str(raw).map_err(|e| format!("Invalid Morneye manifest: {e}"))?;
    if m.id.trim().is_empty() || m.name.trim().is_empty() {
        return Err("Morneye manifest missing required `id` or `name`".into());
    }
    Ok(m)
}

fn guest_memory_limit(config_json: &str) -> usize {
    let requested = serde_json::from_str::<serde_json::Value>(config_json)
        .ok()
        .and_then(|config| config.get("heapMb")?.as_u64())
        .unwrap_or(64);
    requested.clamp(64, 256) as usize * 1024 * 1024
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

enum Msg {
    Invoke {
        method: String,
        args: String,
        timeout_ms: u64,
        reply: oneshot::Sender<Result<String, String>>,
    },
    Reply {
        call: u64,
        json: String,
    },
    Callback {
        id: u64,
        args: String,
        ack: oneshot::Sender<String>,
    },
    Close,
}

pub struct Engine {
    tx: Mutex<mpsc::Sender<Msg>>,
    closed: Arc<AtomicBool>,
    methods: Vec<String>,
}

impl Engine {
    pub fn start(
        code: String,
        bootstrap: String,
        config_json: String,
        host: Host,
    ) -> Result<Engine, String> {
        let (tx, rx) = mpsc::channel::<Msg>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<Vec<String>, String>>();
        let closed = Arc::new(AtomicBool::new(false));
        let thread_tx = tx.clone();
        let thread_closed = closed.clone();
        std::thread::Builder::new()
            .name("morneye".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                run(
                    code,
                    bootstrap,
                    config_json,
                    host,
                    rx,
                    thread_tx,
                    thread_closed,
                    ready_tx,
                )
            })
            .map_err(|e| e.to_string())?;
        let methods = match ready_rx.recv_timeout(Duration::from_millis(START_TIMEOUT_MS + 2_000)) {
            Ok(result) => result,
            Err(_) => Err("Extension loading timed out".to_string()),
        };
        match methods {
            Ok(methods) => Ok(Engine {
                tx: Mutex::new(tx),
                closed,
                methods,
            }),
            Err(error) => {
                closed.store(true, Ordering::SeqCst);
                let _ = tx.send(Msg::Close);
                Err(error)
            }
        }
    }

    pub fn methods(&self) -> Vec<String> {
        self.methods.clone()
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    fn send(&self, msg: Msg) -> bool {
        !self.is_closed() && self.tx.lock().map(|tx| tx.send(msg).is_ok()).unwrap_or(false)
    }

    pub async fn invoke(
        &self,
        method: String,
        args: String,
        timeout_ms: u64,
    ) -> Result<String, String> {
        let (reply, answer) = oneshot::channel();
        if !self.send(Msg::Invoke {
            method,
            args,
            timeout_ms,
            reply,
        }) {
            return Err("Extension runtime closed".into());
        }
        answer
            .await
            .unwrap_or_else(|_| Err("Extension runtime closed".into()))
    }

    pub async fn callback(&self, id: u64, args: String) -> String {
        let (ack, answer) = oneshot::channel();
        if !self.send(Msg::Callback { id, args, ack }) {
            return "Extension operation cancelled".into();
        }
        answer
            .await
            .unwrap_or_else(|_| "Extension operation cancelled".into())
    }

    pub fn close(&self) {
        if !self.closed.swap(true, Ordering::SeqCst)
            && let Ok(tx) = self.tx.lock()
        {
            let _ = tx.send(Msg::Close);
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.close();
    }
}

struct Shared {
    rx: mpsc::Receiver<Msg>,
    tx: mpsc::Sender<Msg>,
    host: Host,
    closed: Arc<AtomicBool>,
    deadline: Arc<AtomicU64>,
    next_call: RefCell<u64>,
    queued: RefCell<VecDeque<Msg>>,
    replies: RefCell<HashMap<u64, String>>,
    api: RefCell<Option<Persistent<Object<'static>>>>,
}

fn message(ctx: &Ctx<'_>, error: rquickjs::Error) -> String {
    let text = if let rquickjs::Error::Exception = error {
        let value = ctx.catch();
        if let Some(exception) = value.as_exception() {
            exception.message().unwrap_or_else(|| "Extension error".into())
        } else if let Some(text) = value.as_string().and_then(|s| s.to_string().ok()) {
            text
        } else {
            "Extension error".into()
        }
    } else {
        error.to_string()
    };
    if text.to_lowercase().contains("interrupted") {
        "Extension execution timed out".into()
    } else {
        text
    }
}

fn bridge<'js>(
    ctx: Ctx<'js>,
    shared: &Shared,
    method: String,
    json: String,
) -> rquickjs::Result<String> {
    let call = {
        let mut next = shared.next_call.borrow_mut();
        *next += 1;
        *next
    };
    let host = shared.host.clone();
    let tx = shared.tx.clone();
    std::thread::spawn(move || {
        let json = futures::executor::block_on(host(method, json));
        let _ = tx.send(Msg::Reply { call, json });
    });
    loop {
        if let Some(json) = shared.replies.borrow_mut().remove(&call) {
            return Ok(json);
        }
        if shared.closed.load(Ordering::SeqCst) {
            return Err(Exception::throw_message(&ctx, "Extension operation cancelled"));
        }
        if now_ms() > shared.deadline.load(Ordering::SeqCst) {
            return Err(Exception::throw_message(&ctx, "Extension execution timed out"));
        }
        match shared.rx.recv_timeout(Duration::from_millis(250)) {
            Ok(Msg::Reply { call: id, json }) if id == call => return Ok(json),
            Ok(Msg::Reply { call: id, json }) => {
                shared.replies.borrow_mut().insert(id, json);
            }
            Ok(Msg::Callback { id, args, ack }) => {
                let _ = ack.send(run_callback(&ctx, shared, id, args));
            }
            Ok(Msg::Close) => {
                shared.closed.store(true, Ordering::SeqCst);
                return Err(Exception::throw_message(&ctx, "Extension operation cancelled"));
            }
            Ok(invoke @ Msg::Invoke { .. }) => shared.queued.borrow_mut().push_back(invoke),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(Exception::throw_message(&ctx, "Extension operation cancelled"));
            }
        }
    }
}

fn api<'js>(ctx: &Ctx<'js>, shared: &Shared) -> rquickjs::Result<Object<'js>> {
    let saved = shared.api.borrow().clone();
    match saved {
        Some(api) => api.restore(ctx),
        None => Err(rquickjs::Error::new_from_js("undefined", "object")),
    }
}

fn run_callback(ctx: &Ctx<'_>, shared: &Shared, id: u64, args: String) -> String {
    let result = (|| -> rquickjs::Result<()> {
        let callback: Function = api(ctx, shared)?.get("callback")?;
        let value: Value = callback.call((id as f64, args))?;
        if let Some(promise) = value.as_promise() {
            promise.finish::<Value>()?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => String::new(),
        Err(error) => message(ctx, error),
    }
}

fn invoke(ctx: &Ctx<'_>, shared: &Shared, method: &str, args: &str) -> Result<String, String> {
    let result = (|| -> rquickjs::Result<String> {
        let invoke: Function = api(ctx, shared)?.get("invoke")?;
        let value: Value = invoke.call((method, args))?;
        let value = match value.as_promise() {
            Some(promise) => promise.finish::<Value>()?,
            None => value,
        };
        Ok(value
            .as_string()
            .map(|s| s.to_string())
            .transpose()?
            .unwrap_or_else(|| "null".into()))
    })();
    result.map_err(|error| match error {
        rquickjs::Error::WouldBlock => "Extension never finished its work".to_string(),
        error => message(ctx, error),
    })
}

#[allow(clippy::too_many_arguments)]
fn run(
    code: String,
    bootstrap: String,
    config_json: String,
    host: Host,
    rx: mpsc::Receiver<Msg>,
    tx: mpsc::Sender<Msg>,
    closed: Arc<AtomicBool>,
    ready: mpsc::Sender<Result<Vec<String>, String>>,
) {
    let deadline = Arc::new(AtomicU64::new(now_ms() + START_TIMEOUT_MS));
    let memory_limit = guest_memory_limit(&config_json);
    let setup = (|| -> Result<(Runtime, Context), String> {
        let runtime = Runtime::new().map_err(|e| e.to_string())?;
        runtime.set_memory_limit(memory_limit);
        runtime.set_max_stack_size(STACK_LIMIT);
        let watch = deadline.clone();
        let stop = closed.clone();
        runtime.set_interrupt_handler(Some(Box::new(move || {
            stop.load(Ordering::SeqCst) || now_ms() > watch.load(Ordering::SeqCst)
        })));
        let context = Context::full(&runtime).map_err(|e| e.to_string())?;
        Ok((runtime, context))
    })();
    let (runtime, context) = match setup {
        Ok(pair) => pair,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let shared = Rc::new(Shared {
        rx,
        tx,
        host,
        closed: closed.clone(),
        deadline: deadline.clone(),
        next_call: RefCell::new(0),
        queued: RefCell::new(VecDeque::new()),
        replies: RefCell::new(HashMap::new()),
        api: RefCell::new(None),
    });

    let started = context.with(|ctx| -> Result<Vec<String>, String> {
        let guest = shared.clone();
        let host = Function::new(ctx.clone(), move |ctx: Ctx<'_>, method: String, json: String| {
            bridge(ctx, &guest, method, json)
        })
        .map_err(|e| message(&ctx, e))?;
        let factory: Function = ctx.eval(bootstrap).map_err(|e| message(&ctx, e))?;
        let config = ctx.json_parse(config_json).map_err(|e| message(&ctx, e))?;
        let api: Object = factory.call((host, config)).map_err(|e| message(&ctx, e))?;
        shared.api.replace(Some(Persistent::save(&ctx, api.clone())));
        let mut options = EvalOptions::default();
        options.global = true;
        options.strict = false;
        options.filename = Some("extension.js".into());
        ctx.eval_with_options::<Value, _>(code, options)
            .map_err(|e| message(&ctx, e))?;
        while ctx.execute_pending_job() {}
        let registered: Function = api.get("registered").map_err(|e| message(&ctx, e))?;
        if !registered.call::<_, bool>(()).map_err(|e| message(&ctx, e))? {
            return Err("Package did not call registerExtension()".into());
        }
        let methods: Function = api.get("methods").map_err(|e| message(&ctx, e))?;
        let json: String = methods.call(()).map_err(|e| message(&ctx, e))?;
        serde_json::from_str(&json).map_err(|e| e.to_string())
    });
    let failed = started.is_err();
    let _ = ready.send(started);
    deadline.store(NO_DEADLINE, Ordering::SeqCst);

    while !failed {
        let next = shared.queued.borrow_mut().pop_front();
        let msg = match next {
            Some(msg) => msg,
            None => match shared.rx.recv() {
                Ok(msg) => msg,
                Err(_) => break,
            },
        };
        match msg {
            Msg::Invoke {
                method,
                args,
                timeout_ms,
                reply,
            } => {
                deadline.store(now_ms().saturating_add(timeout_ms.max(1)), Ordering::SeqCst);
                let result = context.with(|ctx| invoke(&ctx, &shared, &method, &args));
                deadline.store(NO_DEADLINE, Ordering::SeqCst);
                let timed_out =
                    matches!(&result, Err(e) if e.contains("timed out") || e.contains("cancelled"));
                let _ = reply.send(result);
                if timed_out || closed.load(Ordering::SeqCst) {
                    break;
                }
            }
            Msg::Callback { ack, .. } => {
                let _ = ack.send(String::new());
            }
            Msg::Reply { .. } => {}
            Msg::Close => break,
        }
    }
    closed.store(true, Ordering::SeqCst);
    for msg in shared.queued.borrow_mut().drain(..) {
        if let Msg::Invoke { reply, .. } = msg {
            let _ = reply.send(Err("Extension runtime closed".into()));
        }
    }
    while let Ok(msg) = shared.rx.try_recv() {
        if let Msg::Invoke { reply, .. } = msg {
            let _ = reply.send(Err("Extension runtime closed".into()));
        }
    }
    shared.api.replace(None);
    drop(shared);
    drop(context);
    runtime.run_gc();
}

/// Default Morneye bootstrap script exposing `host()`, `registerExtension()`, and callbacks.
pub const DEFAULT_BOOTSTRAP: &str = r#"(function(bridge, config) {
  globalThis.host = (m, a) => JSON.parse(bridge(m, JSON.stringify(a)));
  globalThis.registerExtension = v => { globalThis.ext = v; };
  const callbacks = new Map(); let next = 0;
  globalThis.withCallback = fn => { const id = ++next; callbacks.set(id, fn); return id; };
  return {
    registered: () => !!globalThis.ext,
    methods: () => JSON.stringify(Object.keys(globalThis.ext || {})),
    callback: (id, args) => callbacks.get(id)(...JSON.parse(args)),
    invoke: (name, args) => {
      const r = globalThis.ext[name](...JSON.parse(args));
      return r && typeof r.then === 'function' ? r.then(v => JSON.stringify(v)) : JSON.stringify(r);
    },
  };
})"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn echo_host() -> Host {
        Arc::new(|method, json| {
            Box::pin(async move { format!("{{\"method\":{method:?},\"args\":{json}}}") })
        })
    }

    #[test]
    fn quickjs_sandbox_registers_invokes_and_enforces_timeouts() {
        assert_eq!(guest_memory_limit("{}"), MEMORY_LIMIT);
        assert_eq!(guest_memory_limit(r#"{"heapMb":256}"#), MAX_DOWNLOAD_MEMORY_LIMIT);

        let engine = Engine::start(
            "registerExtension({ add: (a, b) => a + b, ask: () => host('http.get', ['u']).args[0] })".into(),
            DEFAULT_BOOTSTRAP.into(),
            "{}".into(),
            echo_host(),
        )
        .unwrap();
        assert_eq!(engine.methods(), vec!["add", "ask"]);
        let sum = futures::executor::block_on(engine.invoke("add".into(), "[2,5]".into(), 1000)).unwrap();
        assert_eq!(sum, "7");
        let asked = futures::executor::block_on(engine.invoke("ask".into(), "[]".into(), 1000)).unwrap();
        assert_eq!(asked, "\"u\"");
        engine.close();

        let spin = Engine::start(
            "registerExtension({ spin: () => { for (;;) {} } })".into(),
            DEFAULT_BOOTSTRAP.into(),
            "{}".into(),
            echo_host(),
        )
        .unwrap();
        let err = futures::executor::block_on(spin.invoke("spin".into(), "[]".into(), 150)).unwrap_err();
        assert!(err.contains("timed out"), "{err}");
    }

    #[test]
    fn parses_sflx_manifest() {
        let m = parse_morneye_manifest(r#"{"id":"demo","name":"Demo Addon","version":"1.0.0"}"#).unwrap();
        assert_eq!(m.id, "demo");
        assert!(parse_morneye_manifest(r#"{"name":"No ID"}"#).is_err());
    }
}
