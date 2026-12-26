alfa opens the page with a reference on its first line.[^1]

bravo opens the page with no reference on its first line.

charlie runs on with plain words so that the paragraph wraps across several lines at any width
the preview takes,
lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima
lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima
lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima
lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima
lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima
with a reference[^2] partway along and more plain words after it,
lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima
lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima
lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima
lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima
lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima
and so on to its end.

delta holds two references[^1] on one line[^2].

- echo item with a reference.[^1]

> foxtrot quoted with a reference.[^1]

| golf[^1] | hotel |
| -------- | ----- |
| india[^2] | juliett H<sub>2</sub>O |

kilo follows a table.

# lima heading one[^1]

## mike heading two[^1]

### november heading three[^1]

#### oscar heading four[^1]

##### papa heading five[^1]

###### quebec heading six[^1]

romeo writes x<sup>2</sup> and H<sub>2</sub>O as inline markup.

[^1]: sierra the first note.

[^2]: tango the second note.

uniform closes the page.

<!-- expect
theme manuscript
blocks p p p p ul blockquote table p h1 h2 h3 h4 h5 h6 p div div p
alfa tight
bravo indent tight
charlie indent tight
delta indent
-->
