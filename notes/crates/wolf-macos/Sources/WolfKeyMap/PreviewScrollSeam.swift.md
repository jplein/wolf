# `crates/wolf-macos/Sources/WolfKeyMap/PreviewScrollSeam.swift`

Last verified at commit `d4b9ce2f2ab729e1d6f0cddd9fa2b522f6277ebe`.

## No JSON escaper

Every value this seam interpolates into JavaScript is a validated number, a `UInt32` line or column or a `Double` coordinate or fraction, or a string of Wolf's own: the message handler's name, and `patchRuleJS`, core's patch rule, which the script embeds as code. Anchor ids are assembled inside the JavaScript from those numbers rather than in Swift. So no escaper is needed and none should be added; `PreviewLinkSeam` needs one only because it interpolates a user-controlled fragment string.

A coordinate is rendered with `String(format: "%.2f", v)` and no locale argument, so the decimal separator is always `.` and can never become a `,` that silently splits one JavaScript argument into two. A scroll fraction is interpolated as Swift renders a `Double`, which is locale-free too, and integers use `String(v)`.
