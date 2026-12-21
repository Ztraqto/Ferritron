# External windows (`gpu_view`, 2.2)

**English** | [日本語](external-windows.md)

A GPU editor can open top-level windows of its own beside the host's editor window, at any time
on the UI thread. Each window has its own content: an editor type of its own (any `GpuEditor`,
`FngAdapter<_>` included) with its own `Ui`, on the same plugin parameters, instance, data streams
and GPU device as the editor.

```rust
use ferritron::gpu_view::{Decorations, HitTest, Placement, WindowId, WindowOptions};

// In the editor's `input` (or `new`, `render`):
ui.open_window::<FngAdapter<Meters>>(
    WindowId(1),
    WindowOptions {
        title: "メーター".into(),
        size: (360.0, 200.0),
        placement: Placement::Editor { x: ui.width(), y: 0.0 }, // right of the editor
        decorations: Decorations::Frameless { rounded: true, shadow: true, resize_border: 6.0 },
        ..Default::default()
    },
)?;

// The frameless window's editor says which parts move the window:
fn hit_test(&self, _x: f64, y: f64, _ui: &Ui) -> HitTest {
    if y < 28.0 { HitTest::Caption } else { HitTest::Client }
}
```

Working example: [examples/gpu-windows](../examples/gpu-windows) (a framed window with a slider,
a frameless panel with a drag bar and a close button).

## API

| Item | What it does |
|---|---|
| `Ui::open_window::<E>(id, options)` | Opens window `id`, drawn by `E`. Errors: `Unsupported`, `InvalidOptions`, `IdInUse`, `NoEditorWindow`, `Failed` |
| `Ui::close_window(id)` | Hides it at once, destroys it after the current message (a window may close itself) |
| `Ui::is_window_open`, `window_ids` | Which windows are open (in the order they opened) |
| `Ui::window_id()` | The window a `Ui` draws in (`None` for the editor's own) |
| `Ui::window_rect(id)`, `move_window(id, x, y)` | Visible bounds and moves, physical screen pixels; `WindowId::EDITOR` is the editor window |
| `Ui::window_group(id)` | The windows docked to `id`, directly or through others |
| `Ui::take_window_events()` | `WindowEvent::Closed(id)` (the user or the system closed it), `ScaleChanged { id, scale }`; the editor is redrawn when one arrives |
| `GpuEditor::hit_test` / `FngEditor::hit_test` | Frameless windows: `HitTest::Client`, `Caption` (moves the window), `Resize(Edge)` |
| `Input::ScaleChanged(scale)` | Sent to a window's editor when its scale changes |

`WindowOptions`: `title`, `size` (logical), `placement` (`CenterOnEditor`, `Editor { x, y }`
logical from the editor's top left, `Screen { x, y }` physical), `min_size`, `max_size`,
`resizable`, `decorations` (`Framed` or `Frameless { rounded, shadow, resize_border }`),
`always_on_top`, `owned` (owned by the host's top-level window: above it, minimized and hidden
with it), `taskbar`, `docking` (`DockOptions { enabled, threshold, targets: DockTargets { windows,
editor, screen } }`). `WindowOptions::validate` checks them (finite sizes 1–16384,
min ≤ size ≤ max, a threshold and border of 0 or more).

## Lifecycle

- Everything runs on the UI thread, as the editor does.
- Closing the editor closes every external window (and the view's `Ui` holding them goes).
- The user closing a framed window (its close button, Alt+F4) closes it and tells the editor
  (`WindowEvent::Closed`). A window the system destroys (its owner, the host's window, went)
  counts as closed too.
- Keys a window's editor does not want (`wants_key`) go to the host's window, as from the editor
  view; windows are shown without taking the activation from the host.
- Plugin unload: no window outlives the editor; the window class is the view's own (named after
  this library's window procedure).

## Docking

Pure geometry in `crates/ferritron-gpu-view/src/dock.rs` (unit-tested):

- A window being moved snaps to the edges of the other windows and of the editor window (outside
  to outside, and edges in line) and to the inner edges of the screen's work area, when one comes
  within the threshold. The threshold is logical pixels times the scale of the window's monitor.
- Windows whose edges touch (within a pixel, along a common stretch) form a group.
- The group's leader is the editor window if it is in the group, else the window opened first.
  Dragging the leader moves the whole group; dragging another member moves it alone: it stays
  where it is docked while the pull is within the threshold and leaves the group beyond it.
- When the host's window moves (the editor window with it), the windows of the editor's group
  follow (the editor's timer looks every 16 ms). A change of the editor's size moves nothing.
- Only moves snap; resizing does not.

## Platforms

| Platform | Status |
|---|---|
| Windows (Win32, Direct3D 12 or the CPU drawing) | Everything above. Tested: `crates/ferritron-gpu-view/tests/external_window.rs` (two windows read back from the screen, hit test, docking and undocking through the messages of a user's drag, following the host's window, closing by the user, by the editor and with the editor). Per-monitor DPI v2 windows (Windows 10 1607 or later). Rounded corners from Windows 11 |
| macOS | `NSWindow` (a subclass, its own delegate) holding the editor's `NSView`. Framed and frameless, title, size, placement, min / max, resizable, always on top (floating level), owned (a child window of the host's window: it also moves with it), the close notice, caption regions (`performWindowDragWithEvent:`), resizing a frameless window by its edges (see below), scale changes. **No docking, no taskbar option.** **Type-checked only, never run on a Mac.** |
| macOS AUv3 (app extension) | `WindowError::Unsupported` |
| Linux, iOS, the web (WAM) | `WindowError::Unsupported` (Linux has no editor yet; web editors are HTML) |

Not checked: an editor in a process of its own (`[view] process = true`), and any real DAW.

## Resizing a frameless window

Both platforms decide the same way (`frameless_hit` in `crates/ferritron-gpu-view/src/external.rs`,
unit-tested): on a resizable frameless window, the outer `resize_border` logical pixels resize it
(corners within the border on two sides resize both ways); elsewhere the editor's `hit_test`
answers, and its `HitTest::Resize(edge)` resizes from that edge too (a grip of its own). On a
window that is not resizable, `Resize` counts as `Client`.

- **Windows**: `WM_NCHITTEST` gives the system the part; the system resizes, `WM_GETMINMAXINFO`
  keeps `min_size` / `max_size`.
- **macOS**: the window is borderless without `NSWindowStyleMaskResizable` (AppKit's own edges of
  a borderless window lie a few points outside it, have a fixed width and do not know the editor's
  `hit_test`). The view resizes it: a left press on a resize part starts a resize, each drag sets
  the frame from the pointer on the screen (`NSEvent.mouseLocation`, points across every screen,
  so the backing scale and the screen do not matter) through `resized` (the dragged edges follow,
  the others stay, `min_size` / `max_size` and 1–16384 hold), and the release ends it (the editor
  gets neither the press nor the release). `windowDidResize:` gives the view and the editor the new
  size, as for a framed window; the scale does not change (a move to another screen still sends
  `Input::ScaleChanged`). Over a resize part the editor gets `Input::Leave` and no moves, and the
  pointer shows the resize shape: the system's frame resize pointers
  (`+[NSCursor frameResizeCursorFromPosition:inDirections:]`) from macOS 15; before it, left-right
  and up-down for the sides and the crosshair for the corners (no public diagonal pointer; the
  private ones are not used). Resizing does not snap to other windows (no docking on macOS).

### Checklist on a Mac (not run yet)

Build and open the example: `cargo ferritron bundle gpu-windows` on the Mac (or
`--target aarch64-apple-darwin` / `x86_64-apple-darwin`), then open
`target/bundled/Ferritron GPU Windows.app` (the standalone app; any host with the VST3 / CLAP / AU
works too). Press 「フレームなしを開く」 in the editor: the frameless panel 「パネル」 opens
(resizable, `resize_border` 6, 200×140 to 600×400).

1. Hover each edge and corner of the panel (the outer 6 points): the pointer becomes the resize
   pointer of that edge (macOS 15 and later: the system's diagonal ones at the corners; earlier:
   left-right / up-down, crosshair at the corners). Moving back inside gives the arrow again.
2. Drag the right edge, the bottom edge and the bottom right corner: the panel grows and shrinks
   with the pointer, its left and top edges stay, and its content (the bar, the ×, the text) is
   drawn at the new size without stretching.
3. Drag the left edge, the top edge and the top left corner: the opposite edges stay put while the
   window moves with the dragged edge.
4. Drag past the limits: the panel stops at 200×140 and at 600×400, and the dragged edge stops
   there (the opposite edge does not move).
5. Drag the top bar (not the ×, not the top 6 points): the panel moves. The × still closes it.
6. With two screens of different scales (a Retina and a non-Retina one), resize the panel on each
   and drag it across: the size follows the pointer on both, and the content stays sharp.
7. On a Retina screen, check the content is sharp after a resize (the surface is reconfigured at
   the backing scale).
8. The framed window (「フレームありを開く」, titled 「ゲイン」) still resizes by the system's
   edges, within 240×100 to 900×300.

Report anything that differs, and the macOS version.
