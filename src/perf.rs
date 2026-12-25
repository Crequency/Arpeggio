//! Opt-in timing only. Never put clipboard data or search strings in events.
use std::sync::{
    mpsc::{sync_channel, SyncSender},
    OnceLock,
};
use std::time::Instant;

struct Trace {
    start: Instant,
    tx: SyncSender<(&'static str, u64, u64)>,
}
static TRACE: OnceLock<Trace> = OnceLock::new();

pub fn init(root: &std::path::Path) {
    if std::env::var("ARPEGGIO_PERF").as_deref() != Ok("1") {
        return;
    }
    let path = root.join("perf.csv");
    let (tx, rx) = sync_channel(4096);
    let _ = TRACE.set(Trace {
        start: Instant::now(),
        tx,
    });
    std::thread::spawn(move || {
        use std::io::Write;
        let Ok(mut f) = std::fs::File::create(path) else {
            return;
        };
        let _ = writeln!(f, "event,start_us,duration_us");
        for (name, t, duration) in rx {
            if writeln!(f, "{name},{t},{duration}").is_err() {
                break;
            }
        }
    });
}

pub struct Span(Option<(&'static Trace, &'static str, Instant)>);
pub fn span(name: &'static str) -> Span {
    Span(TRACE.get().map(|trace| (trace, name, Instant::now())))
}
impl Drop for Span {
    fn drop(&mut self) {
        if let Some((trace, name, start)) = self.0 {
            let _ = trace.tx.try_send((
                name,
                start.duration_since(trace.start).as_micros() as u64,
                start.elapsed().as_micros() as u64,
            ));
        }
    }
}
/// Slint accepts one rendering notifier, shared by pacing and opt-in tracing.
pub fn install_frame_notifier(window: &slint::Window, after: Option<fn()>) -> bool {
    let tracing = TRACE.get().is_some();
    if !tracing && after.is_none() {
        return false;
    }
    let mut frame = None;
    let installed = window
        .set_rendering_notifier(move |stage, _| match stage {
            slint::RenderingState::BeforeRendering if tracing => frame = Some(span("render")),
            slint::RenderingState::AfterRendering => {
                drop(frame.take());
                if let Some(callback) = after {
                    callback();
                }
            }
            _ => {}
        })
        .is_ok();
    if !installed {
        drop(span("render_unavailable"));
    }
    installed
}

pub fn enabled() -> bool {
    TRACE.get().is_some()
}
