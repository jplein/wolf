# Authored marker

The first paragraph, alpha, holds <span class="wolf-src" id="wl-9-0" data-line="9" data-col="0"></span> a marker of its own.

The second paragraph, bravo.

The third paragraph, charlie.

The fourth paragraph, delta, whose line the marker names.

The last paragraph, echo.

<!-- expect
watch alpha bravo charlie delta echo
present delta 1
view
hit at bravo
paint alpha delta echo
present alpha 1
view
hit at echo
paint alpha delta echo
deactivate
-->
