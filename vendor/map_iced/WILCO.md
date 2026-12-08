# map_iced 0.3.0, patched for wilco

Upstream: https://github.com/Carbonfreezer/map_iced (MIT, see `LICENSE`).
Wired in through `[patch.crates-io]` in wilco's `Cargo.toml`. Every change is
marked with a `wilco:` comment in the source.

## Changes

1. **Whole zoom levels** (`gui_system/map_widget/focus.rs`,
   `gui_system/map_widget/map_widget_components.rs`).
   Upstream zooms continuously and stretches the nearest tile level by up to
   1.41×, which blurs map text and roads. Fitted views (areas, the complete
   map) now round down to a whole level, and the wheel steps one whole level
   per notch, so tiles draw 1:1. The four focus tests that asserted an exact
   fill now assert "fits, and fills more than half".
2. **Cursor-anchored zoom**: the point under the cursor stays put while
   zooming, as on OSM/Leaflet. Upstream zoomed about the view centre.
3. **Touchpad zoom**: `ScrollDelta::Pixels` was ignored upstream; it now
   accumulates into whole-level steps (`TOUCHPAD_STEP_PIXELS`).
4. **Cased paths** (`map_widget_core.rs`): paths get a translucent dark
   casing under a 2.5 px line, which reads on any map style and hides the
   stair-stepping of 4× MSAA.
5. **Way point labels** (`annotation_system/waypoint_system.rs`,
   `annotation_support.rs`, `map_widget_core.rs`): `WaypointLabel` and
   `WaypointSystem::set_label` add an always-visible name next to a symbol,
   with its own text and outline colours. Labels that would overlap one
   already placed, or leave the view, are skipped.

Left-button panning is done outside the crate, in wilco's `src/drag_pan.rs`.

## Checking

```sh
cd vendor/map_iced && CARGO_TARGET_DIR=/tmp/mapiced_target cargo test --lib
```
