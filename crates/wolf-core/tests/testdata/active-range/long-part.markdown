# Long part

The first paragraph, alpha.

<div class="authored">

The second paragraph, bravo, inside the div.

The third paragraph, charlie.

- an item, delta
- another, echo

The last paragraph, foxtrot.

<!-- expect
watch alpha bravo charlie delta echo foxtrot
present alpha 1
view
hit at charlie
paint alpha bravo echo foxtrot
present authored 1
view
hit at alpha
paint alpha bravo echo foxtrot
present bravo 1
view
hit at foxtrot
paint alpha bravo echo foxtrot
present alpha..authored 2
view
hit at echo
paint alpha bravo echo foxtrot
present alpha..bravo 3
view
hit at charlie
paint alpha bravo echo foxtrot
deactivate
-->
