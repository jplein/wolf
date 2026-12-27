# wolf-core/src/markdown decisions: the page logic's cost probes

Last verified at commit `a2695595d8f177a13588f62d513355e56ee4d71a`.

A part of [the page logic's costs](crates-wolf-core-src-markdown-decisions-active-range-costs.md), for the decisions of [`crates/wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md): the whole scripts behind the `WKWebView` probe readings it quotes. Each ran on the macOS worker through `tools/webview-probe.sh`, in wolf-ffi's paragraphs page, with the load read from `uptime`.

## The page's scripts

From the repository root, build the dump program with the commands of the [patch cost flake's](known-flakes.md#wolfmacostests-a-patch-cost-check-that-a-slow-page-fails) bullet "Ruled out, JavaScriptCore's just-in-time compiler off", from `p=$(mktemp -d …)` to the `xcrun swiftc` line that writes `$p/dump`. Then:

```sh
"$p/dump" cost "$p/cost.js" && "$p/dump" swap "$p/swap.js" && "$p/dump" paragraphs "$p/paragraphs.md" fixture
printf '%s\n' 'return performance.now();' >"$p/t0.js"
```

The dump writes the scripts of the checkout it is built in. In a checkout of commit `20f65ad6`, `cost.js` times each call's runs in a row and `swap.js` one swap a side; built in this tree, they are the checks' scripts as the tests run them. A probe runs a script between two reads of the page's clock, and a script's time is the difference of the two clock lines over the count of its runs:

```sh
nix develop --command tools/webview-probe.sh --markdown "$p/paragraphs.md" --js-file "$p/t0.js" --js-file "$p/cost.js" --js-file "$p/t0.js"
```

The old page logic, whose functions walk the body at each call, is `install_old.js`, given as a `--js-file` before the first step:

```sh
{ echo 'delete window.__wolfInPlace;'; git show 938f7c10:crates/wolf-core/src/markdown/active_range.rs | perl -0ne 'if (/ACTIVE_RANGE_SCRIPT: &str = concat!\(\s*r##"(.*?)"##,\s*overscan_rows!\(\),\s*r##"(.*?)"##\s*\);/s) { print $1, "4", $2 }'; echo; echo 'return 1;'; } >"$p/install_old.js"
```

`swap3.js` is `perl -pe 's/^const runs = 1;$/const runs = 3;/' "$p/swap.js" >"$p/swap3.js"` over the `swap.js` of `20f65ad6`.

## The runners

Each runs from the repository root as `nix develop --command sh "$p/<runner>" …`. `par.sh`:

```sh
#!/bin/sh
# Runs N web-view probes of the paragraphs page at once, each the script JS between two clock
# reads, writing TAG_<k>.txt; prints uptime before and after and each probe's exit status.
# Run from the repository root in the dev shell: sh par.sh N TAG JS
n=$1 tag=$2 js=$3 d=$(dirname "$0")
uptime
k=1
while [ "$k" -le "$n" ]; do
  (tools/webview-probe.sh --markdown "$d/paragraphs.md" --js-file "$d/t0.js" --js-file "$js" \
    --js-file "$d/t0.js" >"$d/${tag}_$k.txt" 2>"$d/${tag}_$k.err"; echo "$tag $k exit $?") &
  k=$((k + 1))
done
wait
uptime
```

`par3.sh`:

```sh
#!/bin/sh
# As par.sh, with the script JS run three times in each page: sh par3.sh N TAG JS
n=$1 tag=$2 js=$3 d=$(dirname "$0")
uptime
k=1
while [ "$k" -le "$n" ]; do
  (tools/webview-probe.sh --markdown "$d/paragraphs.md" --js-file "$d/t0.js" --js-file "$js" \
    --js-file "$js" --js-file "$js" --js-file "$d/t0.js" >"$d/${tag}_$k.txt" \
    2>"$d/${tag}_$k.err"; echo "$tag $k exit $?") &
  k=$((k + 1))
done
wait
uptime
```

`mix.sh`:

```sh
#!/bin/sh
# Runs, at once, PER pages of each script named after TAG, each script three times in its page
# between clock reads, writing TAG_<script>_<k>.txt; prints uptime before and after and each
# failed probe. Run from the repository root in the dev shell: sh mix.sh TAG PER JS...
tag=$1 per=$2 d=$(dirname "$0")
shift 2
uptime
for js in "$@"; do
  name=$(basename "$js" .js)
  k=1
  while [ "$k" -le "$per" ]; do
    (tools/webview-probe.sh --markdown "$d/paragraphs.md" --js-file "$d/t0.js" --js-file "$js" \
      --js-file "$js" --js-file "$js" --js-file "$d/t0.js" >"$d/${tag}_${name}_$k.txt" \
      2>"$d/${tag}_${name}_$k.err" || echo "${tag}_${name}_$k failed") &
    k=$((k + 1))
  done
done
wait
uptime
```

`once.sh`:

```sh
#!/bin/sh
# Runs, at once, PER pages of each script named after TAG, each script once in its page between
# clock reads, writing TAG_<script>_<k>.txt; prints uptime before and after and each failed
# probe. Run from the repository root in the dev shell: sh once.sh TAG PER JS...
tag=$1 per=$2 d=$(dirname "$0")
shift 2
uptime
for js in "$@"; do
  name=$(basename "$js" .js)
  k=1
  while [ "$k" -le "$per" ]; do
    (tools/webview-probe.sh --markdown "$d/paragraphs.md" --js-file "$d/t0.js" --js-file "$js" \
      --js-file "$d/t0.js" >"$d/${tag}_${name}_$k.txt" 2>"$d/${tag}_${name}_$k.err" \
      || echo "${tag}_${name}_$k failed") &
    k=$((k + 1))
  done
done
wait
uptime
```

## The loop variants

Each is this tree's `cost.js` with one text replaced. `cost_first.js` keeps a call's loop as its first run found it, and counts each counted run under `least` ms in `shorts`. `cost_redo.js` is the script as it stands, counting each run that doubled a loop kept from an earlier round in `redo`. The spell makes the short body's first timed run of `past` take 60 ms, in `cost_spell.js`, and `cost_spell_first.js` adds to it a loop that doubles only at a call's first run.

`first_timed.js`:

```js
const shorts = [];
const loops = [];
let place = 0;
const timed = (call, count, per = 1) => {
  call();
  const loop = (n) =>
    clock(() => {
      for (let i = 0; i < n; i += 1) call();
    });
  let n = loops[place] || 1;
  while (!loops[place] && n < most && loop(n) < least) {
    n *= 2;
  }
  loops[place] = n;
  place += 1;
  return Array.from({ length: count }, () => {
    const t = loop(n);
    if (t < least) shorts.push([place - 1, n, t]);
    return t / (n * per);
  });
};
```

`redo_timed.js`:

```js
const redo = [];
const loops = [];
let place = 0;
const timed = (call, count, per = 1) => {
  call();
  const loop = (n) =>
    clock(() => {
      for (let i = 0; i < n; i += 1) call();
    });
  let n = loops[place] || 1;
  const ms = [];
  while (ms.length < count) {
    const took = loop(n);
    if (took < least && n < most) {
      if (loops[place]) redo.push([place, n, took]);
      n *= 2;
    } else {
      ms.push(took / (n * per));
    }
  }
  loops[place] = n;
  place += 1;
  return ms;
};
```

`spell.js`:

```js
let spelled = 0;
const spell = (f) => () => {
  spelled += 1;
  if (spelled === 2) {
    const start = performance.now();
    while (performance.now() - start < 60) {}
  }
  f();
};
```

The second call of a wrapped closure is the first of round 0's first timed run, since `timed` makes one call untimed. With the three files in `$p`, these build the variants:

```sh
sub() { perl -0pe 'BEGIN { local $/; open F, "<", $ENV{O}; $o = <F>; open G, "<", $ENV{N}; $n = <G>; chomp $o; chomp $n } s/\Q$o\E/$n/ or die "no match"' "$1" >"$2"; }
perl -0ne 'print $1 if m{(// Each timed call\x27s loop length.*?\n\};)\n}s' "$p/cost.js" >"$p/timed.js"
O="$p/timed.js" N="$p/first_timed.js" sub "$p/cost.js" "$p/cost_first.js"
O="$p/timed.js" N="$p/redo_timed.js" sub "$p/cost.js" "$p/cost_redo.js"
for f in cost_first cost_redo; do perl -0pi -e 's/return JSON\.stringify\(\{ short, long \}\);\s*\z/return JSON.stringify({ short, long, shorts: typeof shorts === "undefined" ? null : shorts, redo: typeof redo === "undefined" ? null : redo });\n/ or die "ret"' "$p/$f.js"; done
printf '%s\n' "// The calls that change the page, each body's timed before any read that could leave a live range," >"$p/at.txt"
cat "$p/spell.js" "$p/at.txt" >"$p/spell_at.txt"
printf '%s\n' "  times.past = timed(() => present({ first: 1e6, last: 1e6 }, rows, ''), 1);" >"$p/past.txt"
printf '%s\n' "  times.past = timed(spell(() => present({ first: 1e6, last: 1e6 }, rows, '')), 1);" >"$p/past_spell.txt"
printf '%s\n' '    if (took < least && n < most) {' >"$p/redo.txt"
printf '%s\n' '    if (took < least && n < most && !loops[place]) {' >"$p/first.txt"
O="$p/at.txt" N="$p/spell_at.txt" sub "$p/cost.js" "$p/cost_s.js"
O="$p/past.txt" N="$p/past_spell.txt" sub "$p/cost_s.js" "$p/cost_spell.js"
O="$p/redo.txt" N="$p/first.txt" sub "$p/cost_spell.js" "$p/cost_spell_first.js"
```

## The readers

`sumglob.py`, run as `nix develop --command python3 "$p/sumglob.py" "<glob>"`, splits the readings by the mark of [a slow page](crates-wolf-core-src-markdown-decisions-active-range-costs.md#a-slow-page):

```python
# For the probe answer files a glob names: the count of pages and readings, of readings with a
# call past its bound, of slow readings (the short body's least `view` past 0.1 ms), and each
# call's worst share of its bound over the readings that are not slow, and over those that are.
import glob, json, re, sys
src = open('crates/wolf-core/src/markdown/call_metrics.rs').read()
bounds = dict((m[0], float(m[1])) for m in re.findall(r'\("([a-z-]+)", ([0-9.]+)\)', src.split('pub const BOUNDS')[1].split('];')[0]))
least = lambda v: min(v) if isinstance(v, list) else v
files = sorted(f for g in sys.argv[1:] for f in glob.glob(g))
n = past = slow = 0
worst = {False: {}, True: {}}
for f in files:
    for l in open(f).read().splitlines():
        if not l.startswith('"{'):
            continue
        r = json.loads(json.loads(l))
        s, g = r['short']['times'], r['long']['times']
        sh = {k: least(g[k]) / least(s[k]) / b for k, b in bounds.items()}
        isslow = least(s['view']) > 0.1
        n += 1; past += any(v > 1 for v in sh.values()); slow += isslow
        for k, v in sh.items():
            worst[isslow][k] = max(worst[isslow].get(k, 0), v)
print(f'{len(files)} pages, {n} readings, {past} past, {slow} slow')
for k in (False, True):
    if worst[k]:
        print(('slow' if k else 'not slow') + ': ' + ' '.join(f'{c}={v:.3f}' for c, v in worst[k].items()))
```

`sum.py`, run the same way, also counts `shorts` and `redo` and gives the script's least and most time:

```python
# For the probe answer files a glob names: the count of readings, of readings with a call past
# its bound, of slow readings (the short body's least `view` past 0.1 ms), each call's worst share
# of its bound, the counted runs under `least` ms (`shorts`) and the re-doubled runs (`redo`), and
# the script's least and most time. Run from the repository root: python3 sum.py GLOB...
import glob, json, re, sys
src = open('crates/wolf-core/src/markdown/call_metrics.rs').read()
bounds = dict((m[0], float(m[1])) for m in re.findall(r'\("([a-z-]+)", ([0-9.]+)\)', src.split('pub const BOUNDS')[1].split('];')[0]))
least = lambda v: min(v) if isinstance(v, list) else v
files = sorted(f for g in sys.argv[1:] for f in glob.glob(g))
n = past = slow = shorts = shortreads = redo = redoreads = 0
worst = {}
secs = []
for f in files:
    lines = open(f).read().splitlines()
    nums = [float(l) for l in lines if re.fullmatch(r'[0-9.]+', l)]
    for l in lines:
        if not l.startswith('"{'):
            continue
        r = json.loads(json.loads(l))
        s, g = r['short']['times'], r['long']['times']
        sh = {k: least(g[k]) / least(s[k]) / b for k, b in bounds.items()}
        n += 1; past += any(v > 1 for v in sh.values()); slow += least(s['view']) > 0.1
        if r.get('shorts') is not None:
            shorts += len(r['shorts']); shortreads += bool(r['shorts'])
        if r.get('redo') is not None:
            redo += len(r['redo']); redoreads += bool(r['redo'])
        for k, v in sh.items():
            worst[k] = max(worst.get(k, 0), v)
    if len(nums) >= 2:
        k = sum(1 for l in lines if l.startswith('"{'))
        secs.append((nums[-1] - nums[0]) / 1000 / max(k, 1))
print(f'{len(files)} pages, {n} readings, {past} past, {slow} slow; shorts {shorts} in {shortreads} readings; redo {redo} in {redoreads} readings')
print(' '.join(f'{c}={v:.3f}' for c, v in worst.items()))
if secs:
    print(f'script time {min(secs):.1f} s to {max(secs):.1f} s')
```

A run's own times are in each answer line, as `json.loads(json.loads(line))`, with `r['short']['times']['past']` the short body's runs of `past` and `r['shorts']` and `r['redo']` the variants' counts. A counted run gives its call as its `place`, the script's count of the calls `timed` met before it in the round: the short body's calls that change the page in `BOUNDS` order, then the long body's, and after the last round the reads.
