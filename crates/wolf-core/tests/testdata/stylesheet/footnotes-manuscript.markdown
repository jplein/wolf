alfa cites a note of one line,[^1] a note that wraps,[^2] a note of two paragraphs[^3] and the
note after it.[^4] Others open with a list,[^5] a quote,[^6] a code block,[^7] a heading,[^10] a
rule,[^11] a table[^12] or raw HTML,[^13] one holds no block,[^8] one ends the page[^9] and one
has a label long enough that a position marker stands between it and its paragraph.[^novembernovembernovembernovembernovembernovembernovembernovembernovembernovembernovembernovembernovember]
A quote holds a note[^14] and so does a list item.[^15]

[^1]: bravo the note of one line.

[^2]: charlie the note that wraps runs on with plain words so that it wraps across several lines
    at any width the preview takes,
    lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima
    lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima
    lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima
    lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima lima
    and so on to its end.

[^3]: delta the note's first paragraph.

    echo the note's second paragraph.

[^4]: foxtrot the note after it.

[^5]: - golf the note's list item

[^6]: > hotel the note's quote

[^7]:
    ```
    india the note's code
    ```

[^10]: # oscar the note's heading

[^11]: ---

[^12]: | papa the note's table | quebec |
    | --------------------- | ------ |
    | romeo | sierra |

    whiskey the note goes on below its table.

[^13]: <div>tango the note's raw HTML</div>

[^8]:

[^novembernovembernovembernovembernovembernovembernovembernovembernovembernovembernovembernovembernovember]: juliett the note with the long label.

> [^14]: uniform the note in a quote.

- [^15]: victor the note in a list item.

kilo stands between the notes.

[^9]: mike the note that ends the page.

<!-- expect
theme manuscript
blocks p div div div div div div div div div div div div div blockquote ul p div
delta tight
echo indent
-->
