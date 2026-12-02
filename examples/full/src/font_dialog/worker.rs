//! One in-flight CPU font job. The dialog retains the newest draft while this worker is busy.
use super::preview::{Mask, PreviewFailure, Request, rasterize};
use super::{FontChoice, Rasterizer, writer};

pub(super) enum Job {
    #[cfg(target_os = "linux")]
    Catalog(u64),
    Preview(Request),
    Writer(u64, FontChoice),
}

pub(super) enum Reply {
    #[cfg(target_os = "linux")]
    Catalog(u64, Vec<super::catalog::Face>),
    Preview(Request, Result<Mask, PreviewFailure>),
    Writer(u64, FontChoice, Option<writer::Sheet>),
    #[cfg(not(target_arch = "wasm32"))]
    Disconnected,
}

/// Reads the selected source and returns owned CPU data using the shared GFX service.
fn run(rasterizer: &Rasterizer, job: Job) -> Reply {
    match job {
        #[cfg(target_os = "linux")]
        Job::Catalog(session) => Reply::Catalog(session, super::catalog::installed()),
        Job::Preview(request) => {
            let mask = rasterize(rasterizer, &request);
            Reply::Preview(request, mask)
        }
        Job::Writer(session, choice) => {
            let sheet = writer::rasterize(rasterizer, &choice);
            Reply::Writer(session, choice, sheet)
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct Worker {
    send: std::sync::mpsc::SyncSender<Job>,
    receive: std::sync::mpsc::Receiver<Reply>,
    busy: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl Worker {
    /// Creates a single detached worker whose lifetime is bounded by its channel owner.
    pub(super) fn new(rasterizer: Rasterizer) -> std::io::Result<Self> {
        let (send, jobs) = std::sync::mpsc::sync_channel(1);
        let (results, receive) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new().name("font preview".into()).spawn(move || {
            while let Ok(job) = jobs.recv() {
                if results.send(run(&rasterizer, job)).is_err() {
                    break;
                }
            }
        })?;
        Ok(Self { send, receive, busy: false })
    }

    /// At most one in-flight job, with back pressure handled outside UI dispatch.
    pub(super) fn idle(&self) -> bool {
        !self.busy
    }

    pub(super) fn start(&mut self, job: Job) -> bool {
        debug_assert!(self.idle());
        self.busy = self.send.try_send(job).is_ok();
        self.busy
    }

    /// A completion clears the in-flight slot even when the UI later discards it.
    pub(super) fn poll(&mut self) -> Option<Reply> {
        use std::sync::mpsc::TryRecvError;
        if !self.busy {
            return None;
        }
        let result = match self.receive.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Reply::Disconnected,
        };
        self.busy = false;
        Some(result)
    }
}

/// The browser has no native worker threads in this demo. It uses the same bounded bundled preview
/// on the host after-update path and still coalesces navigation before doing raster work.
#[cfg(target_arch = "wasm32")]
pub(super) struct Worker {
    /// Shared GFX rasterizer used on the browser's after-update path.
    rasterizer: Rasterizer,
    /// Single completed result awaiting the normal polling boundary.
    result: Option<Reply>,
}

#[cfg(target_arch = "wasm32")]
impl Worker {
    /// Retains the provider for synchronous browser calls.
    pub(super) fn new(rasterizer: Rasterizer) -> std::io::Result<Self> {
        Ok(Self { rasterizer, result: None })
    }
    pub(super) fn idle(&self) -> bool {
        self.result.is_none()
    }
    pub(super) fn start(&mut self, job: Job) -> bool {
        self.result = Some(run(&self.rasterizer, job));
        true
    }
    pub(super) fn poll(&mut self) -> Option<Reply> {
        self.result.take()
    }
}
