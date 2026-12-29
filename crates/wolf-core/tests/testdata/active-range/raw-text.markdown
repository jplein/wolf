# Raw text

First paragraph.

<div>foxtrot</div>

<div><p>alpha</p><p>bravo</p></div>

<div>charlie<br>delta</div>

<pre>echo   golf
  hotel</pre>

<div>india
juliet</div>

<div>kilo &amp; lima</div>

<div><script>var mike = 1;</script><style>.november{}</style><span style="display:none">oscar</span>papa</div>

<div><details><summary>quebec</summary>romeo</details>sierra</div>

<!-- tango -->

<div>

Uniform paragraph.

</div>

Victor paragraph.

<div>whiskey</div>

<!-- expect
raw foxtrot l:foxtrot
raw alpha l:alpha l:bravo
raw charlie l:charlie l:delta
raw echo lk:echo\s\s\sgolf\n\s\shotel
raw india l:india\njuliet
raw kilo l:kilo\s&\slima
raw papa l:papa
raw quebec l:quebec l:sierra
raw @25
raw @29
raw whiskey l:whiskey
scroll top
present Victor 1
hit at foxtrot
activate whiskey 40
read
deactivate
paint foxtrot
paint bravo
paint golf
paint juliet
paint papa
paint whiskey
present Victor 1
hit at foxtrot
open quebec
paint sierra
-->
