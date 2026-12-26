# Authored part

The first paragraph, alpha.

</wolf-part>

The second paragraph, bravo, among the body children.

<wolf-part class="authored">

The third paragraph, charlie, in a part with no key.

The last paragraph, delta.

<!-- expect
watch alpha bravo charlie delta
present alpha 1
view
hit at charlie
paint alpha bravo charlie delta
present @5 1
view
hit at bravo
paint alpha bravo charlie delta
present bravo 1
view
hit at delta
paint alpha bravo charlie delta
present authored 1
view
hit at alpha
paint alpha bravo charlie delta
present charlie 1
view
hit at bravo
paint alpha bravo charlie delta
deactivate
-->
