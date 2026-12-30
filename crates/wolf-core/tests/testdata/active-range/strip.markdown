# Strip heading

Alpha paragraph opens the page.

```text
Bravo code one
code line two
code line three
```

- Charlie item

  ```text
  Delta code in the item
  ```

> Echo quoted
>
> ```text
> Foxtrot code in the quote
> ```

    Golf indented code

Hotel paragraph closes the page.

<!-- expect
present Bravo 3 cursor 0 0 block
hit indent 2
present Bravo 3 cursor 0 0 block change 2
present Bravo 3 cursor 0 0 block whole
present Bravo 3 cursor 0 0 block
present Alpha 3 cursor 0 0 block
present Delta 3 cursor 0 0 block
present Echo 3 cursor 0 0 block
present Foxtrot 3 cursor 0 0 block
present Golf 3 cursor 0 0 block
deactivate
-->
