# resources/icons/

Application-icon exports, in light and dark variants for both desktop targets, and in `toolbar/` the window toolbar's icons, on macOS and GNOME. `Wolf application icon macOS light/` and `Wolf application icon macos dark/`, the latter with a lowercase "macos", hold the macOS icon as PNGs at the classic `.iconset` sizes. `Wolf application icon GNOME light/` and `Wolf application icon GNOME dark/` hold the GNOME icon as 48, 64, 128 and 256 px PNGs plus a scalable SVG. The rationale for the decisions below is in [this directory's decisions file](../../notes/resources-icons-decisions.md).

## What the build consumes

macOS takes the 1024×1024 `icon-silhouette_512x512@2x.png` from each macOS directory, which this directory's `BUILD.bazel` exports. The `copy_file` targets `//crates/wolf-macos:wolf_icon_light` and `:wolf_icon_dark` copy them unmodified into the `Wolf.icon/` Icon Composer bundle at build time, beside the committed `crates/wolf-macos/Wolf.icon.json`, so no copies are committed. actool compiles that bundle into `Wolf.app`'s `Assets.car`, which switches with the appearance on macOS Tahoe, and derives every icon size from these masters, so the other macOS sizes are unconsumed.

Linux takes the four PNGs and the SVG from `Wolf application icon GNOME light/`, named file by file in `flake.nix` rather than as a directory, so the macOS masters beside them never enter the Nix store.

The `wolf-gnome` package installs them as `org.wolf.Wolf.png` under `share/icons/hicolor/<n>x<n>/apps/` and `org.wolf.Wolf.svg` under `scalable/apps/`, which the desktop entry's `Icon=org.wolf.Wolf` resolves against. `crates/wolf-gnome/tests/packaged_layout.rs` decodes each installed PNG and requires the pixel size its directory names ([why](../../notes/resources-icons-decisions.md#icon-sizes)).

The dark GNOME export is deliberately not installed, so the Linux icon does not follow the desktop's light/dark preference, where macOS gets that from `Assets.car` ([why](../../notes/resources-icons-decisions.md#the-dark-gnome-export)).

## Source of truth and constraints

The Figma project these were exported from is the source of truth — any artwork change starts there, not by editing the PNGs. The macOS layer images must be **full-bleed 1024×1024 with no baked drop shadow** ([why](../../notes/resources-icons-decisions.md#full-bleed-masters)).

## Updating the macOS icon

1. Re-export the light and/or dark 1024×1024 PNG from the Figma project over the matching `icon-silhouette_512x512@2x.png` here — there is no manual copy step; the build reads these files directly.
2. Verify the size: `sips -g pixelWidth -g pixelHeight "resources/icons/Wolf application icon macOS light/icon-silhouette_512x512@2x.png"` must report 1024×1024 (same for the dark file).
3. Rebuild: `bazel build //crates/wolf-macos:Wolf`, then check the Dock/Finder icon manually in both icon appearances.

## Updating the GNOME icon

1. Re-export the four PNGs and the scalable SVG from the Figma project over the matching `icon-silhouette_*` files in `Wolf application icon GNOME light/` — the derivation reads these files directly, so there is no copy step. Re-export the dark set alongside them if the artwork changed, so the two stay in step even though only the light set is installed.
2. Verify each PNG against its own filename, since the install maps one export per hicolor directory and nothing re-measures: `file "resources/icons/Wolf application icon GNOME light/icon-silhouette_128x128.png"` must report `128 x 128`, and likewise for 48, 64 and 256.
3. Rebuild and check: `./tools/wolf-package-smoke.sh`, whose layout test decodes every installed icon and asserts its size against the directory it landed in.
4. The `.desktop` entry names the icon by basename (`Icon=org.wolf.Wolf`), so a rename here means editing `flake.nix`'s install destinations and that entry together.

## The toolbar's icons

`toolbar/` holds the icons of the window toolbar's Edit, Edit in Place and Preview buttons, which [Window toolbar](../../specs/window-toolbar.md#icons) specifies: on macOS `pane-mode-<kind>-dark.svg` for a dark toolbar and `pane-mode-<kind>-light.svg` for a light one. The dark files are the artwork as it was exported, unchanged. Each light file is its dark file with every colour swapped for one dark grey, so the two sets differ only in colour ([why](../../notes/resources-icons-decisions.md#the-light-toolbar-icons)).

`pane-mode-<kind>-symbolic.svg` is GNOME's, which GTK draws in the header bar's text colour, so its own fill is never shown. Each draws its dark file's shapes and opacities: the edit and edit-in-place files are their dark files unchanged, and the preview's draws the dark eye's stroke as a filled outline ([why](../../notes/resources-icons-decisions.md#the-symbolic-toolbar-icons)). `crates/wolf-gnome/tests/pane_mode_icons.rs` fails a symbolic file whose shapes drift from its dark file's.

`//resources/icons:toolbar_icons_tree` copies the dark and light files, named one by one, into a `toolbar/` tree, which `//crates/wolf-macos:Wolf` bundles at `Contents/Resources/toolbar/` and `WolfMacOSTests` stages, and `crates/wolf-macos/bundle_layout_test.sh` fails a bundle that lacks any of them. The `wolf-gnome` package installs the symbolic files in `share/wolf/icons/`, named one by one in `flake.nix`, and the app takes them from there, or from this directory when it runs from the checkout.

To change an icon, export its dark file over the one here, write its light file as the dark one with the grey the other light files hold and its symbolic file as the dark one with every stroke written as a filled outline, and look at the macOS toolbar in a light and a dark appearance and at the GNOME header bar.
