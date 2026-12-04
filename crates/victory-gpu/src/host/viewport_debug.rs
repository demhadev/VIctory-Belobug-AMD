//! Attribute ID 1378 callbacks received during a tagged DrawInstanced call.

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{Interface, PCSTR};

#[derive(Clone, Copy)]
pub(crate) enum Source {
    Unknown,
    Ordinary,
    Compose,
    DepthPlane,
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
thread_local! {
    static DRAW: Cell<(Source, bool)> = const { Cell::new((Source::Unknown, false)) };
}

pub(crate) struct Tag((Source, bool));

impl Tag {
    pub(crate) fn warned(&self) -> bool {
        DRAW.try_with(|draw| draw.get().1).unwrap_or(false)
    }
}

impl Drop for Tag {
    fn drop(&mut self) {
        let _ = DRAW.try_with(|draw| draw.set(self.0));
    }
}

pub(crate) fn enter(source: Source) -> Option<Tag> {
    if !ACTIVE.load(Relaxed) {
        return None;
    }
    DRAW.try_with(|draw| Tag(draw.replace((source, false)))).ok()
}

unsafe extern "system" fn callback(
    _: D3D12_MESSAGE_CATEGORY,
    _: D3D12_MESSAGE_SEVERITY,
    id: D3D12_MESSAGE_ID,
    _: PCSTR,
    _: *mut c_void,
) {
    if id == D3D12_MESSAGE_ID_DRAW_POTENTIALLY_OUTSIDE_OF_VALID_RENDER_AREA {
        // The runtime may call on another thread or after the draw returned.
        let source = DRAW.try_with(|draw| {
            let (source, _) = draw.get();
            draw.set((source, true));
            source
        }).unwrap_or(Source::Unknown);
        COUNTS[source as usize].fetch_add(1, Relaxed);
    }
}

pub(super) struct Registration {
    queue: ID3D12InfoQueue1,
    cookie: u32,
}

impl Registration {
    pub(super) fn register(queue: &ID3D12InfoQueue) -> Option<Self> {
        let Ok(queue) = queue.cast::<ID3D12InfoQueue1>() else {
            tracing::info!("D3D12 viewport warning callback unavailable");
            return None;
        };
        let mut cookie = 0;
        // SAFETY: the callback has static lifetime and uses no context pointer.
        let registered = unsafe {
            queue.RegisterMessageCallback(
                Some(callback),
                D3D12_MESSAGE_CALLBACK_FLAG_NONE,
                std::ptr::null_mut(),
                &mut cookie,
            )
        };
        if let Err(error) = registered {
            tracing::info!(%error, "D3D12 viewport warning callback unavailable");
            return None;
        }
        ACTIVE.store(true, Relaxed);
        tracing::info!("D3D12 viewport warning callback registered");
        Some(Self { queue, cookie })
    }

    pub(super) fn log_counts(&self) {
        let take = |source: Source| COUNTS[source as usize].swap(0, Relaxed);
        let unknown = take(Source::Unknown);
        let ordinary = take(Source::Ordinary);
        let compose = take(Source::Compose);
        let depth_plane = take(Source::DepthPlane);
        if [unknown, ordinary, compose, depth_plane] != [0; 4] {
            tracing::info!(unknown, ordinary, compose, depth_plane, "D3D12 viewport warning sources (ID 1378)");
        }
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        ACTIVE.store(false, Relaxed);
        // SAFETY: this registration owns the cookie and retains its queue.
        let _ = unsafe { self.queue.UnregisterMessageCallback(self.cookie) };
    }
}
