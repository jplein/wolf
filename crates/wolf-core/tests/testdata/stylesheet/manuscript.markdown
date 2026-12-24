# alfa opens the page with a heading

bravo follows a heading.

charlie follows a paragraph, and runs on with plain words so that it wraps across several
lines at any width the preview takes, lima lima lima lima lima lima lima lima lima lima lima
lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima.

delta carries *emphasis*, **strong** and `code`.

## echo heading two

- foxtrot in a list item
- golf in a list item
  - hotel in a nested item

india follows a list.

> juliett quoted.
>
> kilo quoted, following a paragraph.

lima ends a scene<br><br>

mike follows a scene end.

\#

november follows a marker.

~~~
oscar code block
~~~

papa follows a code block.

| quebec | romeo |
| ------ | ----- |
| sierra | tango |

uniform follows a table.

---

victor closes the page.

<!-- expect
theme manuscript
blocks h1 p p p h2 ul p blockquote p p p p pre p table p hr p
bravo tight
charlie indent tight
delta indent
juliett tight
kilo indent
lima tight
# centred
-->
