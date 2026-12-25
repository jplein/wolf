# Retrospective: a clicked macOS preview sends every key to Neovim

Last verified at commit `0b06d551443012f2245cb2bc37eb4f851acb83b0`.

The task made a click in a macOS preview leave every key with `PaneContainerView`. `PreviewWebView.acceptsFirstResponder` is `false`, and `PreviewWebView.mouseDown(with:)` makes the container first responder at the press. A new cage smoke, CP8, measured GNOME and passed on the base code, so GNOME's code is unchanged. Four plans, two reviews and fourteen invocations cost $47.31, and three round trips added $19.63 of it (measured: the `result` records); no gate failed, and no discrepancy or resume happened.

## What went well

- **Plan diffs applied mechanically, so the agents after the architect were cheap.** Every block went through `tools/plan-diff.sh extract … | git apply` with exit 0, and both reviews compared the commits with the extracted diffs line for line (review 1 §1, review 2 §1). `test-writer-2`, `test-writer-3`, `technical-writer-1` and `technical-writer-2` cost $0.56, $0.60, $1.15 and $0.68.
- **The `WolfMacOSTests` `srcs` glob needed no wiring.** `ClickedPreviewTests.swift` and its later CP9 ran in the suite with no `BUILD.bazel` edit, as `notes/test-discovery.md` says (review 1 §3, review 2 §3).
- **The GNOME measurement reused the cage smoke's helpers.** CP8 took `kc_click_point`, `run_pointer_scenario` and `PREVIEW_READBACK_PREFIX` from `preview_click.rs`, and its base run took 12.31 s through `regina on linux` (`test-writer-1`'s report). One test settled the task's GNOME question.
- **Checksums let carried reds stand without a re-run.** Plans 3 and 4 recorded `shasum -a 256` of every file a falsifier edits (M18, M22). `coder-2` carried ten macOS reds and took only CP8's, for $0.76, and review 2 checked the carried reds against the same sums.
- **The decisions note named the mechanism.** `#key-equivalents-over-a-preview` stated the first-responder cause, and `architect-1`'s scratch probe M3 confirmed it before plan 1 relied on it.

## What did not go well

### Round trip 1: a wheel probe in a scratch program did not hold in the suite

Plan 1's CP4 rested on M7: a wheel handed to `WKWebView.scrollWheel(with:)` scrolls the page, measured in a scratch Swift program, as the architect's definition directs for an AppKit premise. In the suite only the first web view a test process makes scrolls, and every later one drops the wheel (`test-writer-1`'s seven probes, measured). `architect-2`'s M13 found that every web view of a scratch program scrolls, so the cause is something the suite's process has, and it is unmeasured.

The plan's base run caught it before the coder, as designed. The round trip cost `architect-2` and `test-writer-2`, $5.53 over 16 minutes, beside the part of `test-writer-1`'s $5.47 it spent on probes. The fact is now in `notes/crates-wolf-macos-Tests-decisions.md#testing-posture`, but not in the `WolfMacOSTests` README's offscreen list, because the bullet would have taken that README past 15,000 bytes (plan 2 §3).

### Round trip 2: CP8's falsifier missed the pane host's focus guard

Plan 1's E8 flipped the WebKitGTK view's own `set_focusable(false)` and `set_can_focus(false)`, and CP8 stayed green under it, with and without plan 1's `grab_focus()` fallback (`coder-1`, two runs). `PaneWidgets::new` in `crates/wolf-gnome/src/pane_view.rs` sets `host.set_can_focus(false)`, which bars every descendant. The round trip cost `architect-3` and `coder-2`, $3.14 over 14 minutes.

The code states the rule: the view's comment in `pane_view/preview.rs` says "matching its host", and the host's says "(a later WebView too)". `architect-1` printed the first and the host's `set_can_focus(false)` line (measured: its transcript), and plan 1 §1 still credited the view's lines alone. Its Linux probes may not compile, so E8 was a prediction that plan 1 marked unmeasured.

This is the unmeasured-falsifier loop of [fixes-2](fixes-2.md) recommendation 1, come up again where the architect has no means to measure.

### Round trip 3: the fix assumed the container held the keys before every click

Plan 1 premised that a click on a refusing web view leaves `PaneContainerView` first responder. With the sidebar's `SearchView` field or `FileTreeView` outline holding the keys, the click left them there, and `:e ` never reached Neovim (review 1, Finding 1; plan 4's M19 reproduced it). `architect-1`'s grep for `makeFirstResponder` printed `SearchView.swift`'s `makeFirstResponder(self.searchField)`, and plan 1 §5's sweep set the sidebar's hits aside as "about another view" (measured: its transcript and plan 1). No document says which views in the window take first responder.

`test-writer-1` then added `PreviewViewFixture.focusContainer()`, because "the fixture never made the container first responder", and every new test called it before its click (its report). Plan 2 §1 accepted the departure, so the plan's premise became every test's premise, and only the reviewer saw the gap (review 1's second note). The round trip cost `architect-4`, `test-writer-3`, `coder-3`, `technical-writer-2` and `reviewer-2`, $10.96 over 34 minutes, and a second run of both gates.

### The pattern across the three

Each round trip came from a premise one agent measured or read in isolation: a scratch process for the wheel, the view's own guard for GNOME, the container's own focus for macOS. In the last two the missing fact was in code the architect printed, and in no README it read: the architect read no GNOME README, since GNOME's code was not to change (measured: its transcript). Both are a front-end's focus rule, which [the 2026-11-27 code review](../recommendations-2026-11-27.md) already calls three notions of focus kept in step by hand.

### Other findings

- **The architect was 60% of the cost.** The four architect invocations cost $28.58 of $47.31, and `architect-1` alone $15.08 over 39 minutes and 151 turns, for a plan of 68,515 bytes whose coder diff adds one override (measured: the `result` records). This is the share [split-frames-16](split-frames-16.md) records, come up again.
- **The worker cannot use a pasteboard, and no document says so.** The task asked CP6 to read the pasteboard, but under the worker's Seatbelt `NSPasteboard` answered `setString` with `false` (plan 1, M11, measured), so CP6 stops at `PreviewCopySeam.copySource`. Only a doc comment in `PreviewKeyEquivalentTests.swift` states the limit, so the task's writer could not know it and `architect-1` measured it again.
- **The near-cap READMEs shaped the documents.** Plan 2 moved the wheel's finding out of the `WolfMacOSTests` README for want of room, and plan 4 cut "Real focus is not reachable." partly to fit two person's checks (plan 4 §1). That README ends at 14,987 bytes and `crates/wolf-macos/Sources/WolfMacOS/README.md` at 14,946 (review 2's third note).
- **No notes pass ran.** Review 1 rejected, and review 2 approved with no notes to fix, so `check-implementation-notes`, `check-implementation-notes-last` and `check-documentation-notes` never ran. Review 1's second note was met by CP9 in plan 4. Its first note, repeated as review 2's first, stands: `press(at:)` asks `web.acceptsFirstResponder` and sends `mouseDown` to `web`, while `hitsWeb` admits a descendant, and plan 4 §1 left it unchanged.
- **CP9's field is a stand-in.** It adds an `NSTextField` to the container rather than driving `SearchView`'s real field through `MainWindowFixture` (review 2's second note), and the real sidebar case is a person's check.

## Recommendations

1. **Say in `crates/wolf-macos/Sources/WolfMacOS/README.md` which views in a window take first responder, and that a press in a pane gives the keys to the container.** Name the sidebar's search field and outline and a picker's field. Plan 1 premised the container held the keys and passed the sidebar's hits by; the line would have put the case in a document `architect-1` read, sparing the $10.96 round trip (a guess that it would have been weighed). It needs room first, so do it with recommendation 3.
2. **State the pane host's focus rule in `crates/wolf-gnome/src/pane_view/README.md`.** This is [preview-themes-11](preview-themes-11.md) recommendation 2, come up again: the README is 2,485 bytes and still says nothing of `host.set_can_focus(false)`. Here the code's comments already said it, so the saving is a guess, but a plan that reads GNOME's READMEs for a focus question would find it.
3. **Give the two macOS READMEs headroom.** This is [flakes-and-followups-9](flakes-and-followups-9.md) recommendation 3 and [regina-land-toast-float](regina-land-toast-float.md) recommendation 1, come up again, now with `crates/wolf-macos/Tests/WolfMacOSTests/README.md` beside `WolfMacOS/README.md`. Then move the wheel's finding into the `WolfMacOSTests` README's offscreen list, where plan 2 wanted it.
4. **Record the pasteboard limit in `notes/crates-wolf-macos-Tests-decisions.md#testing-posture`.** Say that under the worker's Seatbelt `NSPasteboard` writes fail, so a Copy test stops at `PreviewCopySeam.copySource`. A task writer would then not ask for a pasteboard read, and an architect would not measure M11 again.
5. **Model AppKit's press on the hit view in `PreviewViewFixture.press(at:)`.** Ask the hit view's `acceptsFirstResponder` and send it `mouseDown`, as reviews 1 and 2 both noted. The fixture would stay faithful if WebKit's hit test gave a subview, and CP9 could then drive `MainWindowFixture`'s real search field if a cleanup round judges a second core per test worth it.
