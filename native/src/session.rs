use crate::workbench::Workbench;
use bmcbl_plugin_api::native::abi::{self, EventWake};
use serde_json::{Value, json};
use std::{
    ffi::c_void,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{SyncSender, sync_channel},
    },
    thread::{self, JoinHandle},
};
pub struct Events(Mutex<Vec<u8>>);
impl Events {
    pub fn read_batch(&self, cap: usize) -> Result<Vec<u8>, usize> {
        let mut q = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() > cap {
            return Err(q.len());
        }
        Ok(std::mem::take(&mut *q))
    }
}
pub struct Session {
    tx: SyncSender<(u64, Value)>,
    pub events: Arc<Events>,
    active: Arc<Mutex<Option<u64>>>,
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}
impl Session {
    pub fn start(w: EventWake) -> std::io::Result<Self> {
        let (tx, rx) = sync_channel::<(u64, Value)>(1);
        let events = Arc::new(Events(Mutex::new(vec![])));
        let active = Arc::new(Mutex::new(None));
        let cancel = Arc::new(AtomicBool::new(false));
        let (ctx, notify) = (w.context as usize, w.notify);
        let (e, a, c) = (events.clone(), active.clone(), cancel.clone());
        let thread = thread::Builder::new()
            .name("bedrock-l10n".into())
            .spawn(move || {
                let mut bench = Workbench::default();
                while let Ok((id, cmd)) = rx.recv() {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        bench.dispatch(&cmd, &c)
                    }));
                    let v = match result {
                        Ok(Ok(v)) => v,
                        Ok(Err(err)) => json!({"error":format!("{err:#}")}),
                        Err(_) => json!({"error":"本次操作失败，未发布输出"}),
                    };
                    let mut buf = serde_json::to_vec(&v).unwrap();
                    if buf.len() > abi::MAX_EVENT_BATCH {
                        buf = br#"{"error":"page is too large; narrow the search"}"#.to_vec()
                    }
                    *e.0.lock().unwrap_or_else(|v| v.into_inner()) = buf;
                    let mut lock = a.lock().unwrap_or_else(|v| v.into_inner());
                    if *lock == Some(id) {
                        *lock = None
                    }
                    drop(lock);
                    if let Some(f) = notify {
                        unsafe { f(ctx as *mut c_void) }
                    }
                }
            })?;
        Ok(Self {
            tx,
            events,
            active,
            cancel,
            thread: Some(thread),
        })
    }
    pub fn submit(&self, id: u64, buf: &[u8]) -> i32 {
        let Ok(v) = serde_json::from_slice(buf) else {
            return abi::INVALID_ARGUMENT;
        };
        let mut a = self.active.lock().unwrap_or_else(|v| v.into_inner());
        if a.is_some()
            || !self
                .events
                .0
                .lock()
                .unwrap_or_else(|v| v.into_inner())
                .is_empty()
        {
            return abi::BUSY;
        }
        self.cancel.store(false, Ordering::Relaxed);
        *a = Some(id);
        if self.tx.try_send((id, v)).is_err() {
            *a = None;
            return abi::BUSY;
        }
        abi::OK
    }
    pub fn cancel(&self, id: u64) -> i32 {
        if *self.active.lock().unwrap_or_else(|e| e.into_inner()) == Some(id) {
            self.cancel.store(true, Ordering::Relaxed)
        }
        abi::OK
    }
    pub fn stop(mut self) -> i32 {
        self.cancel.store(true, Ordering::Relaxed);
        drop(self.tx);
        if let Some(t) = self.thread.take() {
            if t.join().is_err() {
                return abi::INTERNAL;
            }
        }
        abi::OK
    }
}
