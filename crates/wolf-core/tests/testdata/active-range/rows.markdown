# Rows heading

Alpha is one short line.

Bravo is one short line.

Charlie is one short line.

Delta is one short line.

- first item
- second item

```text
code line one
code line two
```

<!-- expect
scroll top
present Alpha 1 cursor 0 0 block in-view
present Bravo 3 cursor 1 4 vertical 25 in-view
present Bravo 3 cursor 1 4 vertical 25 change 2 in-view
present Bravo 3 cursor 2 0 horizontal 20 in-view
present Bravo 3 cursor 2 0 block unfocused in-view
present Charlie 4 anchor 2 cursor 0 3 block in-view
present Alpha 2 cursor 0 0 block in-view
swap-present Delta 2 cursor 0 0 block in-view
swap
resize 51.75
present Delta 2 in-view
cut Bravo
present Bravo 3
swap
deactivate
-->
