//! Asking the desktop to blur what shows through the window.
//!
//! A theme whose background is not solid lets the desktop show; blurred,
//! what shows no longer fights with the text over it. Blurring is the
//! compositor's to do. A window asks for it with `ext-background-effect`,
//! which KWin and niri both speak, and says what shape to blur behind. The
//! window toolkit does not ask, so this does: on the window's own
//! connection, as drag and drop does.
//!
//! The shape is worked out here and can be tested; the asking can only be
//! tried in a real window.

use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1;
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1;

/// The rectangles, as (x, y, width, height), that together are a window
/// this size with corners this round: what is blurred behind, so that
/// nothing is blurred outside a round corner.
pub fn shape(width: i32, height: i32, radius: f32) -> Vec<(i32, i32, i32, i32)> {
    if width <= 0 || height <= 0 {
        return Vec::new();
    }
    let radius = radius.clamp(0.0, width.min(height) as f32 / 2.0);
    let rows = radius.ceil() as i32;
    let mut rectangles = Vec::with_capacity(2 * rows as usize + 1);
    for row in 0..rows {
        // How far in the corner's curve is, half way down this row.
        let up = radius - (row as f32 + 0.5);
        let inset = (radius - (radius * radius - up * up).max(0.0).sqrt()).ceil() as i32;
        let across = width - 2 * inset;
        if across > 0 {
            rectangles.push((inset, row, across, 1));
            rectangles.push((inset, height - 1 - row, across, 1));
        }
    }
    if height > 2 * rows {
        rectangles.push((0, rows, width, height - 2 * rows));
    }
    rectangles
}

/// The compositor's ear for it, for one window.
pub struct Blur {
    conn: Connection,
    /// Nothing is ever heard that is acted on, but what was bound has to
    /// have somewhere to be heard, and what is heard is cleared away.
    queue: std::cell::RefCell<EventQueue<Bound>>,
    handle: QueueHandle<Bound>,
    compositor: WlCompositor,
    _manager: ExtBackgroundEffectManagerV1,
    effect: ExtBackgroundEffectSurfaceV1,
}

impl std::fmt::Debug for Blur {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Blur")
    }
}

impl Blur {
    /// Readies it for the window with this Wayland display and surface.
    /// `None` where the compositor does not blur behind windows that ask.
    /// To be done once for a window: a second asking is an error the
    /// compositor ends the program for.
    ///
    /// # Safety
    ///
    /// `display` must be the window's live `wl_display` and `surface` its
    /// `wl_surface`, and both must stay so for as long as the program runs.
    pub unsafe fn start(display: usize, surface: usize) -> Option<Self> {
        if display == 0 || surface == 0 {
            return None;
        }
        // SAFETY: the caller's promise about `display`.
        let backend = unsafe { Backend::from_foreign_display((display as *mut ()).cast()) };
        let conn = Connection::from_backend(backend);
        // SAFETY: the caller's promise about `surface`.
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), (surface as *mut ()).cast()) }
            .ok()?;
        let surface = WlSurface::from_id(&conn, id).ok()?;

        let (globals, queue) = registry_queue_init::<Bound>(&conn).ok()?;
        let handle = queue.handle();
        let manager: ExtBackgroundEffectManagerV1 = globals.bind(&handle, 1..=1, ()).ok()?;
        let compositor: WlCompositor = globals.bind(&handle, 1..=4, ()).ok()?;
        let effect = manager.get_background_effect(&surface, &handle, ());
        Some(Self {
            conn,
            queue: std::cell::RefCell::new(queue),
            handle,
            compositor,
            _manager: manager,
            effect,
        })
    }

    /// Blurs behind a window this size with corners this round. It shows
    /// from the next time the window is drawn.
    pub fn behind(&self, width: i32, height: i32, radius: f32) {
        let region = self.compositor.create_region(&self.handle, ());
        for (x, y, across, down) in shape(width, height, radius) {
            region.add(x, y, across, down);
        }
        self.effect.set_blur_region(Some(&region));
        // The compositor has taken a copy.
        region.destroy();
        self.sent();
    }

    /// Blurs nothing, from the next time the window is drawn.
    pub fn off(&self) {
        self.effect.set_blur_region(None);
        self.sent();
    }

    /// Sends what was asked, and clears away what has been heard since the
    /// last time. Neither waits for the compositor.
    fn sent(&self) {
        let _ = self.conn.flush();
        if let Ok(mut queue) = self.queue.try_borrow_mut() {
            let _ = queue.dispatch_pending(&mut Bound);
        }
    }
}

/// Who hears from what is bound here. None of it says anything that is
/// acted on: the compositor says what it can do, and blurs or does not.
struct Bound;

impl Dispatch<WlRegistry, GlobalListContents> for Bound {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

wayland_client::delegate_noop!(Bound: WlCompositor);
wayland_client::delegate_noop!(Bound: WlRegion);
wayland_client::delegate_noop!(Bound: ignore ExtBackgroundEffectManagerV1);
wayland_client::delegate_noop!(Bound: ExtBackgroundEffectSurfaceV1);

#[cfg(test)]
mod tests {
    use super::shape;

    #[test]
    fn the_shape_blurred_behind_is_the_windows() {
        // Square corners: the whole window, as one.
        assert_eq!(shape(800, 600, 0.0), [(0, 0, 800, 600)]);
        assert_eq!(shape(0, 600, 10.0), []);

        // Round ones: a row at a time through the corners, top and bottom
        // alike, and the rest as one.
        let round = shape(800, 600, 10.0);
        assert_eq!(round.len(), 21);
        assert_eq!(round.last(), Some(&(0, 10, 800, 580)));
        let top: Vec<_> = round.iter().step_by(2).take(10).copied().collect();
        for (row, (x, y, across, down)) in top.iter().enumerate() {
            assert_eq!((*y, *down), (row as i32, 1));
            assert_eq!(*across, 800 - 2 * x, "as far in on the right as the left");
        }
        // Furthest in at the very top, and not at all where the curve ends.
        let insets: Vec<i32> = top.iter().map(|(x, ..)| *x).collect();
        assert!(
            insets.windows(2).all(|pair| pair[0] >= pair[1]),
            "{insets:?}"
        );
        assert_eq!(insets[0], 7);
        assert_eq!(insets[9], 1);
        assert_eq!(round[1], (7, 599, 786, 1));
        // Every row of the window is covered once.
        let covered: i32 = round.iter().map(|(.., down)| down).sum();
        assert_eq!(covered, 600);
        // Nothing is blurred outside the curve: the corner of each row's
        // rectangle is no further from the curve's middle than the radius.
        for (x, y, ..) in &top {
            let (dx, dy) = (10.0 - *x as f32, 10.0 - (*y as f32 + 0.5));
            assert!(dx * dx + dy * dy <= 100.0 + 0.01, "row {y} starts at {x}");
        }

        // A radius the window is too small for is as round as it can be.
        let pill = shape(40, 20, 32.0);
        assert_eq!(pill.iter().map(|(.., down)| down).sum::<i32>(), 20);
        assert!(
            pill.iter()
                .all(|(x, _, across, _)| *x >= 0 && x + across <= 40)
        );
    }
}
