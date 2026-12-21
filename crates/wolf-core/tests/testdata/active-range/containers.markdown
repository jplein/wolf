Alpha paragraph.

- bravo item
  - charlie nested
- delta item

> echo quoted
>
> foxtrot quoted

| golf | hotel |
| ---- | ----- |
| india | juliet |

> - kilo listed
> - lima listed

- mike item

  > november quoted

Oscar paragraph.

<!-- expect
watch Alpha bravo charlie delta echo foxtrot golf india kilo lima mike november Oscar
activate Alpha..bravo 72
deactivate
activate charlie..echo 120
deactivate
activate delta..foxtrot 120
deactivate
activate foxtrot..india 144
deactivate
activate india..kilo 96
deactivate
activate lima..mike 72
deactivate
activate mike..november 96
deactivate
activate november..Oscar 72
deactivate
activate Alpha..Oscar 528
deactivate
-->
