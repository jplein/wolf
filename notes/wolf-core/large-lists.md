# wolf-core/src decisions: what a large list costs

Last verified at commit `6cc951da97782ba062bb6ee2a348a3f9ea4aadde`.

A part of [the decisions of wolf-core's `src/`](../crates-wolf-core-src-decisions.md).

## How the probe measures

`file_list_session_probe` runs one file search through a `SessionDaemon` in a process of its own, as `wolf internal-server` runs one, with its `SessionClient` in the probe's process. The first table below ran it on the generated layout at 251,204 and 500,204 listable files, under a root of 18 bytes on Linux and 121 on macOS, each a directory under the worker's `TMPDIR`. Every absolute path repeats the root, so on macOS the root adds about 103 bytes to a per-entry figure for each absolute path that figure holds per entry.

The probe triggers a re-list as a checkout does: it sets the modification time of `.git/index` back, its content untouched, and the watcher thread's next `REPO_STATE_POLL` forwards the changed stamp. It opens its typing file, outside the repository, before the search starts, so the first listing's MRU seed holds it.

It then records a listed file in its MRU store and triggers a re-list of the same files, which keeps the entries and sends the ranks alone: the `rerank` line. It triggers once more with nothing changed, which must send nothing: the `unchanged` line. To force the measured swap it records `forced.md`, a second file outside the repository, which the seed adds to the list, and triggers again, so the server swaps and sends that file alone, as one change. The code of commits `ea82ea95` and `97aa118c` sent the whole list instead, marked `reset`.

The server's times come from core's `debug` events `fs watch live`, `file search listed`, `rescanning file search` and `file search relisted`, which come before the server's send, and its frames from `file search update sent`; `file search relisted` carries `tree_us`, the re-list's tree index. The client's apply and its tree index come from its own `file search update applied`. Keystrokes are timed as `local_hop` times them, through the server, from before the trigger until after the client applied the update.

A counting global allocator counts requested bytes in both processes, and its cost is in every time. The structure bytes and the clone, build, encode and decode times are rebuilt in the client from a copy of its entries after the session ended.

## A whole list in every update

The first table measured the code of commit `ea82ea95`, where each `FileEntry` carried its rank and the probe forced its swap by recording a listed file. Each figure is the median of three warm runs with the defaults, `RESCAN_DEBOUNCE_DEFAULT` and `SearchBounds::flush`: Linux on 32 CPUs, macOS on 12 under Seatbelt. A pair is server / client, or as the row names it:

| Figure                                                                                      | Linux 251,204                      | Linux 500,204        | macOS 251,204                      | macOS 500,204      |
| ------------------------------------------------------------------------------------------- | ---------------------------------- | -------------------- | ---------------------------------- | ------------------ |
| `file_list_probe` in process, this session ([its table](search.md#no-cap-on-a-git-listing)) | 1,558 ms, 356.6 MiB (1,553, 356.6) | —                    | 2,625 ms, 494.6 MiB (2,589, 494.1) | —                  |
| First listing to `complete`                                                                 | 1,862 / 1,988 ms                   | 4,194 / 4,447 ms     | 3,627 / 3,691 ms                   | 7,746 / 7,812 ms   |
| Updates the client applied to `complete`                                                    | 8                                  | 14                   | 18                                 | 34                 |
| Catch-up re-lists, none swapped                                                             | 1.2 s                              | 2.5 s                | 2.3–3.0 s                          | 5.2–6.3 s          |
| Peak `ru_maxrss` at the settle                                                              | 509 / 271 MiB                      | 996 / 523 MiB        | 610 / 352 MiB                      | 1,053 / 658 MiB    |
| Search bytes per entry at the settle                                                        | 464 / 625                          | 457 / 618            | 832 / 950                          | 849 / 968          |
| Trigger to the re-list's start / swap                                                       | 702 / 2,013 ms                     | 702 / 3,400 ms       | 530 / 3,075 ms                     | 422 / 5,551 ms     |
| Trigger to the client's next version                                                        | 3,054 ms                           | 5,470 ms             | 3,594 ms                           | 6,703 ms           |
| Extra bytes per entry: re-list / send / receive                                             | 574 / 931 / 773                    | 576 / 932 / 772      | 949 / 1,137 / 876                  | 951 / 1,138 / 875  |
| Peak `ru_maxrss` after the forced re-list                                                   | 510 / 507 MiB                      | 996 / 993 MiB        | 786 / 650 MiB                      | 1,546 / 1,282 MiB  |
| Key latency: median before / longest after                                                  | 12.6 / 758 ms                      | 12.8 / 1,502 ms      | 12.0 / 407 ms                      | 12.0 / 845 ms      |
| Keys over twice the median: count / sum / span                                              | 1 / 758 / 758 ms                   | 1 / 1,502 / 1,502 ms | 3 / 455 / 2,979 ms                 | 3 / 906 / 1,363 ms |
| Entries: bytes per entry / clone                                                            | 132 / 36 ms                        | 132.5 / 72 ms        | 235 / 11.5 ms                      | 235.5 / 55 ms      |
| `seen` bytes per entry                                                                      | 99.7                               | 100.2                | 202.7                              | 203.2              |
| Tree index: bytes per entry / build / clone                                                 | 221 / 304 / 74 ms                  | 221 / 632 / 165 ms   | 324 / 197 / 18 ms                  | 324 / 406 / 43 ms  |
| Whole-list frame: bytes (per entry)                                                         | 25.9 MB (103.0)                    | 51.8 MB (103.5)      | 51.7 MB (206.0)                    | 103.3 MB (206.5)   |
| Whole-list frame: encode / decode                                                           | 142 / 216 ms                       | 278 / 419 ms         | 71 / 104 ms                        | 137 / 202 ms       |
| Frame bytes per entry of `mru_rank` / `display`                                             | 10.0 / 37.5                        | 10.0 / 37.7          | 10.0 / 37.5                        | 10.0 / 37.7        |

The key latency before the trigger is the editor's own: `local_hop` gave an in-process median of 11.6 ms on the same macOS worker. On Linux one key per re-list stalled, its latency the longest after the trigger; the client's reader thread, which decoded and applied the whole list, also carries the redraws. On macOS the stalls were shorter and spread, with keys of normal latency between them: the span, from the first stalled key's send until the screen showed the last one, ran from 487 to 3,363 ms across the runs at 251,204.

Every run of these tables re-listed after its first listing, as the root's watch went live, one macOS run five times, and that re-list swapped and sent nothing. [One listing per search](#one-listing-per-search) measures the code that lists once.

A person ran the probe with the first table's code on a Firefox checkout at `ac8fd43fe1a8`, 497,618 files. Each figure is the median of runs 2–4 of four. The macOS runs shared the machine with another regina run, at a load of 9–14, so their times are high; their bytes are not affected.

| Figure                                                     | macOS              | Linux              |
| ---------------------------------------------------------- | ------------------ | ------------------ |
| First listing to `complete`, server / client               | 10,256 / 10,338 ms | 4,415 / 4,739 ms   |
| Catch-up re-list, none swapped                             | 8,269 ms           | 2,755 ms           |
| Peak `ru_maxrss` at the settle, server / client            | 1,133 / 738 MiB    | 1,500 / 773 MiB    |
| Trigger to the re-list's swap / client's next version      | 7,024 / 8,648 ms   | 3,690 / 6,317 ms   |
| Peak `ru_maxrss` after the forced re-list, server / client | 1,560 / 1,395 MiB  | 1,500 / 1,242 MiB  |
| Key latency: median before / longest after                 | 11.5 / 1,327 ms    | 12.4 / 1,851 ms    |
| Keys over twice the median: span                           | 5,916 ms           | 2,131 ms           |
| Whole-list frame bytes (per entry)                         | 112.4 MB (225.8)   | 111.9 MB (224.8)   |
| `display` frame bytes per entry                            | 87.9               | 87.9               |
| Encode / decode / tree build                               | 177 / 186 / 599 ms | 352 / 470 / 888 ms |

## Ranks beside the list, and changes sent

The code of commit `97aa118c` holds the ranks beside the entries, and that of `aa48b9e3` keeps the list in path order and sends its changes ([how](search.md#the-file-search-rescan-a-watcher-and-nvim-events-walk-then-swap)). The probe ran each at 500,204 files on both workers, under roots of 27 and 28 bytes on Linux and 116 and 124 on macOS. Each figure is the median of runs 2–4 of four, the first of which generated the repository, but for `aa48b9e3` on macOS, the median of the six of nine runs that passed.

The load was 2.9–4.6 on Linux and 2.9–3.4 on macOS for `97aa118c`. For `aa48b9e3` it was 4.7–5.5 on Linux, after 10.7–24.5 over the five minutes before each run from work outside the probe, and 2.0–3.4 on macOS. The whole-list frame is the list as one update, encoded in the client after the session ended: a `reset` under `97aa118c`, one change under `aa48b9e3`.

| Figure                                                            | Linux `97aa118c`       | Linux `aa48b9e3`       | macOS `97aa118c`       | macOS `aa48b9e3`       |
| ----------------------------------------------------------------- | ---------------------- | ---------------------- | ---------------------- | ---------------------- |
| First listing to `complete`                                       | 3,686 / 3,957 ms       | 3,733 / 3,972 ms       | 6,109 / 6,182 ms       | 6,109 / 6,173 ms       |
| Catch-up re-lists, none swapped                                   | 1,794 ms               | 1,594 ms               | 4,820 ms               | 4,707 ms               |
| Peak `ru_maxrss` at the settle                                    | 943 / 546 MiB          | 949 / 575 MiB          | 1,118 / 662 MiB        | 1,114 / 661 MiB        |
| Rank-only re-list: trigger to start / end / client's next version | 702 / 2,544 / 2,545 ms | 702 / 2,406 / 2,406 ms | 317 / 4,999 / 4,999 ms | 432 / 4,967 / 4,967 ms |
| Rank-only update's frame                                          | 80 bytes               | 80 bytes               | 80 bytes               | 80 bytes               |
| Unchanged re-list: trigger to start / end, frames                 | —                      | 702 / 2,254 ms, none   | —                      | 546 / 5,141 ms, none   |
| Forced re-list: trigger to start / swap                           | 702 / 3,045 ms         | 702 / 3,119 ms         | 469 / 5,437 ms         | 535 / 5,588 ms         |
| Trigger to the client's next version                              | 5,128 ms               | 3,274 ms               | 6,561 ms               | 5,684 ms               |
| Forced re-list's frames: count, bytes                             | 1, 51.3 MB             | 1, 203 bytes           | 1, 95.8 MB             | 1, 403 bytes           |
| Peak `ru_maxrss` after the forced re-list                         | 944 / 1,000 MiB        | 1,118 / 577 MiB        | 1,523 / 1,266 MiB      | 1,114 / 661 MiB        |
| Key latency: median before / longest after                        | 12.9 / 1,541 ms        | 12.3 / 160 ms          | 12.0 / 815 ms          | 12.0 / 96 ms           |
| Whole-list frame: bytes (per entry)                               | 51.3 MB (102.5)        | 51.8 MB (103.5)        | 95.8 MB (191.5)        | 99.8 MB (199.5)        |
| Whole-list frame: encode / decode                                 | 242 / 398 ms           | 238 / 366 ms           | 123 / 136 ms           | 134 / 165 ms           |

Under `97aa118c` a `FileEntry` is 8 bytes smaller than in the first table, and the reset frame carries the ranks' 9 bytes in all, not a 10-byte `mru_rank` pair per entry. On macOS that frame is 15 bytes per entry smaller, 5 of them the shorter root; on Linux it is 1 smaller, since the longer root adds 9 to each path. Under `aa48b9e3` the whole-list frame grows by the longer roots alone, 1 byte per entry on Linux and 8 on macOS.

A re-list of the same files builds no tree index, so under `97aa118c` its start to end, 1,842 ms on Linux and 4,682 ms on macOS, is shorter than the forced re-list's start to swap, 2,344 and 4,968 ms, and the catch-up re-lists are shorter than the first table's. Through the server it sends the 80-byte update, which the client applied within half a millisecond of its end, with no tree rebuilt. The first table records no load, so its other differences from `97aa118c`'s are not attributed to the change.

Against `97aa118c`, `aa48b9e3`'s forced re-list reaches the client's next version 1,854 ms sooner on Linux and 877 ms sooner on macOS. Its start to swap, 2,417 and 5,053 ms, is within 4% of `97aa118c`'s; what went is the gap from the swap to the client, from 2,083 to 155 ms on Linux and from 1,124 to 96 ms on macOS. It sends `forced.md` and the ranks in one frame of 203 bytes on Linux and 403 on macOS, and the unchanged re-list sends no frame.

The longest key after the trigger fell from 1,541 to 160 ms on Linux and from 815 to 96 ms on macOS. Each run had one key over twice the median, that longest one, but a macOS run that had two, over a span of 1,116 ms. Under `aa48b9e3` the client extends its tree index by the addition and clones the whole index, which that code's `structures` line timed at 172 ms on Linux and 38 ms on macOS; the figures do not split the rest of the stall.

The client's peak `ru_maxrss` after the forced re-list stays at its settle's, where the reset raised it to 1,000 MiB on Linux and 1,266 on macOS. The server's on Linux rose from 944 to 1,118 MiB, and its re-list's extra bytes are 652 per entry against the first table's 576; the figures do not attribute that.

Three of the nine macOS runs, all within about five minutes of the repository's generation, failed at the forced re-list's step because its marks did not all arrive, and printed no detail. A guess, not measured: an FSEvents catch-up re-list that began before the trigger read the index's stamp after it and swapped `forced.md` in, leaving the trigger nothing to re-list. The probe prints the marks around the trigger when that step fails.

## A tree index that applies changes

The code of commit `6cc951da` applies each change to the tree index, in the server's re-list and in the client, and shares every directory a change leaves untouched between versions ([why](search.md#publishing-a-file-search)). The probe ran it at 251,204 and 500,204 files on both workers, under roots of 31 bytes on Linux and 125 on macOS. Each figure is the median of runs 2–4 of four, the first of which generated the repository, and every run passed.

The load was 3.6–5.2 on macOS. On Linux it was 4.1–4.7 at 251,204, and 14.3–56.9 at 500,204 from work outside the probe, under which run 2 held one key 813 ms. A pair is server / client, or as the row names it:

| Figure                                           | Linux 251,204      | Linux 500,204      | macOS 251,204      | macOS 500,204      |
| ------------------------------------------------ | ------------------ | ------------------ | ------------------ | ------------------ |
| First listing to `complete`                      | 1,165 / 1,178 ms   | 2,662 / 2,731 ms   | 2,586 / 2,591 ms   | 5,439 / 5,449 ms   |
| Updates the client applied to `complete`         | 8                  | 13                 | 17                 | 34                 |
| Catch-up re-lists, none swapped                  | 725 ms             | 1,587 ms           | 2,219 ms           | 5,126 ms           |
| Peak `ru_maxrss` at the settle                   | 345 / 629 MiB      | 627 / 626 MiB      | 451 / 198 MiB      | 759 / 337 MiB      |
| Search bytes per entry at the settle             | 525.1 / 381.7      | 526.6 / 382.8      | 910.0 / 607.8      | 904.9 / 602.5      |
| Forced re-list: trigger to start / swap          | 702 / 1,474 ms     | 701 / 2,428 ms     | 446 / 2,814 ms     | 497 / 5,599 ms     |
| Trigger to the client's next version             | 1,479 ms           | 2,437 ms           | 2,818 ms           | 5,605 ms           |
| Swap to the client's next version                | 5.2 ms             | 8.7 ms             | 3.3 ms             | 6.7 ms             |
| Tree index: the re-list's / the client's apply's | 23 / 24 µs         | 23 / 25 µs         | 42 / 51 µs         | 97 / 195 µs        |
| The client's whole apply                         | 5.2 ms             | 8.6 ms             | 3.3 ms             | 6.6 ms             |
| Forced re-list's frames: count, bytes            | 1, 203 bytes       | 1, 203 bytes       | 1, 399 bytes       | 1, 399 bytes       |
| Extra bytes per entry: re-list / send / receive  | 418.8 / 0.3 / 48.1 | 420.5 / 0.1 / 48.0 | 708.6 / 0.3 / 48.1 | 709.9 / 0.1 / 48.0 |
| Peak `ru_maxrss` after the forced re-list        | 402 / 629 MiB      | 682 / 626 MiB      | 451 / 198 MiB      | 759 / 337 MiB      |
| Key latency: median before / longest after       | 11.9 / 13.4 ms     | 10.0 / 18.3 ms     | 11.7 / 18.3 ms     | 11.6 / 19.3 ms     |
| Keys over twice the median                       | 0                  | 0                  | 0                  | 0                  |
| Entries: bytes per entry / clone                 | 137 / 35 ms        | 137.5 / 72 ms      | 231 / 31 ms        | 231.5 / 39 ms      |
| `seen` bytes per entry                           | 112.7              | 113.2              | 206.7              | 207.2              |
| Tree index: bytes per entry / build / clone      | 244.6 / 151 / 0 ms | 245.3 / 351 / 0 ms | 338.5 / 109 / 0 ms | 339.2 / 226 / 0 ms |
| Whole-list frame: bytes (per entry)              | 26.6 MB (106.0)    | 53.3 MB (106.5)    | 50.2 MB (200.0)    | 100.3 MB (200.5)   |
| Whole-list frame: encode / decode                | 125 / 188 ms       | 259 / 378 ms       | 78 / 102 ms        | 139 / 209 ms       |
| `display` frame bytes per entry                  | 37.5               | 37.7               | 37.5               | 37.7               |

At 500,204, the swap to the client's next version took 8.7 ms on Linux and 6.7 ms on macOS, against `aa48b9e3`'s 155 and 96 ms, and the longest key after the trigger 18.3 and 19.3 ms, against 160 and 96 ms. The re-list's start to swap took 1,727 ms on Linux and 5,115 ms on macOS, against `aa48b9e3`'s 2,417 and 5,053, whose server built its index whole; the figures do not attribute the difference.

`TreeIndex::build` took 151 and 351 ms on Linux and 109 and 226 ms on macOS, against the first table's 304 and 632, and 197 and 406 ms. A clone copies the root's `Arc` alone. The index holds 244.6 and 338.5 bytes per entry against the first table's 221 and 324, under roots 13 and 4 bytes longer.

On Linux the tree times at 500,204 stay within their spread at 251,204 across the four runs: 21–27 µs against 21–25 in the re-list, and 21–27 against 23–26 in the client. On macOS they grow, to 79–101 µs against 27–52, and 116–416 against 30–55.

A scratch test that timed the index alone in one process, under `bazel test -c opt` on macOS, added one file in 6–8 µs at both 250,000 and 499,000 entries, after a first call of 20–29 µs. A guess, not measured: in the probe each figure is a first call on its thread, in a process whose heap holds 450 to 760 MiB, and macOS's allocator or cold caches cost more in the larger heap.

The client's whole apply of the one-file re-list took 5.2 and 8.6 ms on Linux and 3.3 and 6.6 ms on macOS, at 251,204 and 500,204, and its tree index 24 and 25 µs, and 51 and 195 µs. That tree time replaces the first table's whole-index clone, 74 and 165 ms on Linux and 18 and 43 ms on macOS. The apply still grows with the list through `ListChange::apply`'s merge into the entries `Vec`, which a scratch program timed on macOS at 1.2–1.9 ms at 251,204 and 2.1–2.6 ms at 500,204, after a first run of 2.9 and 5.7 ms. The figures do not split the rest of the apply.

## One listing per search

The code of commit `93685df7` lists a watched file search once, and covers the gap between its listing's start and its root's watch going live as [the rescan](search.md#the-file-search-rescan-a-watcher-and-nvim-events-walk-then-swap) says. These measurements chose how, and the probe then ran that code at 500,204 files on both workers.

**A recursive inotify watch's time to go live.** A C replica of notify 8.2.0's recursive `INotifyWatcher::add_watch` walks the tree with an `lstat` of every entry, and adds a watch with notify's mask to each directory, then a `stat`. It ran on the generated layout, `.git` included, under `/tmp` on the Linux worker, 32 CPUs at a load of 3.1–4.3, warm, four runs each:

| Files   | Directories watched | Entries walked | Time to live       |
| ------- | ------------------- | -------------- | ------------------ |
| 251,204 | 28,048              | 282,291        | 563.1–569.0 ms     |
| 500,204 | 55,936              | 559,179        | 1,105.5–1,109.8 ms |

The walk with its `lstat`s alone took 995–1,014 ms at 500,204. A listing that waited for the watch would show its first entries that much later, far past `FS_WATCH_WAIT_DEFAULT`, so Linux lists at once.

**An FSEvents watch's time to go live.** A Swift replica of notify 8.2.0's `FsEventWatcher::run` creates the stream with `kFSEventStreamEventIdSinceNow`, latency 0 and `FileEvents | NoDefer`, schedules it on a new thread's run loop and starts it. It ran on the same layout under the macOS worker's `TMPDIR`, 12 CPUs under Seatbelt at a load of 3.2–3.3, 20 starts each with nothing written between them:

| Files   | Min     | Median   | Max      | Over 250 ms |
| ------- | ------- | -------- | -------- | ----------- |
| 251,204 | 12.5 ms | 117.9 ms | 428.7 ms | 4 of 20     |
| 500,204 | 13.6 ms | 42.1 ms  | 557.8 ms | 6 of 20     |

The time does not grow with the tree. Right after the repositories were generated, while the volume churned, single starts took 8,726 and 9,613 ms, and 2 of 5 streams at 251,204 got no event within 10 s for a file written right after they started.

**A replay from an event ID.** A Swift probe took `FSEventsGetCurrentEventId()`, created one file and removed another 50–300 ms later, then started a stream from that ID and collected its events until `kFSEventStreamEventFlagHistoryDone`. Started 0.3 s, 2 s, 5 s or 15 s after the change, no run replayed it before that flag; started 40 s after, it did. fseventsd also numbered a change made before another run read its ID above that ID.

A `SinceNow` stream started beside such a replay got both changes in 5 of 5 runs when it started 50 ms after them, but with 3 s between them, 4 of 5 runs got neither change from either stream within 30 s. So a replay cannot cover the gap on macOS, and a listing there waits for its watch.

**An existence check.** An `lstat` of the 500,204 listed paths, given absolute, took 764 ms on Linux, about half the 1,587 ms catch-up re-list of `6cc951da`. It would cover a file removed in a git working tree's gap, which the repository-state stamps do not see.

**notify's add overflows its own queue.** A C replica of notify 8.2.0's `add_watch` and `add_single_watch` adds a watch with notify's mask, `IN_OPEN` included, to each directory `WalkDir` yields, then opens it, with nothing reading the queue. It ran under `/tmp` on the Linux worker, whose `/proc/sys/fs/inotify/max_queued_events` is `16384`, on a root whose `gen/` held N empty directories:

| N      | mkdir  | Add   | Events read          | Overflows |
| ------ | ------ | ----- | -------------------- | --------- |
| 4,000  | 54 ms  | 19 ms | 8,003                | 0         |
| 8,000  | 93 ms  | 39 ms | 16,003               | 0         |
| 8,300  | 95 ms  | 44 ms | 16,384 `IN_OPEN` + 1 | 1         |
| 16,384 | 190 ms | 88 ms | 16,384 `IN_OPEN` + 1 | 1         |

Each directory queues two `IN_OPEN`, one on its own watch and one on its parent's, and the kernel queues one overflow event until the queue is read, which notify's event loop does only after the add returns. In notify itself at 500,204 files, the overflow reached notify's handler 6.6 ms after `fs watch live`, in a run that held every listing 3 s past it, and it came too when the listing waited for the watch. So the Linux "Catch-up re-lists" rows of the tables above measured the root forwarded as the watch went live and this overflow together, which fell in one debounce.

**The probe.** It ran `93685df7` four times at 500,204 files on each worker, under roots of 26 bytes on Linux and 122 on macOS. On Linux an earlier run had generated the repository; on macOS a generating run and two more preceded the four counted. Each figure is the median of runs 2–4 of the four, and the load was 2.4–5.0 on Linux and 3.0–3.4 on macOS. A pair is server / client:

| Figure                                         | Linux 500,204    | macOS 500,204    |
| ---------------------------------------------- | ---------------- | ---------------- |
| `start_file_search` to the server's watch live | 897 ms           | 17.7 ms          |
| First listing to `complete`                    | 2,396 / 2,457 ms | 5,191 / 5,199 ms |
| Updates the client applied to `complete`       | 12               | 32               |
| Catch-up re-lists                              | none             | none             |
| Peak `ru_maxrss` at the settle                 | 491 / 274 MiB    | 760 / 342 MiB    |
| Search bytes per entry at the settle           | 556.8 / 372.8    | 901.2 / 604.8    |

No Linux run re-listed. One of the four counted macOS runs re-listed five times, about 4.5 s each, swapping nothing, with its watch live in 17.7 ms, so its listing had waited for the watch and owed no catch-up; the probe counts every re-list before the settle, whatever started it. A guess, not measured: FSEvents events left from the generation's churn, which had ended about three minutes before; the generating run re-listed the same way. No macOS run's watch outlasted `FS_WATCH_WAIT_DEFAULT`: the slowest went live in 224.3 ms and re-listed nothing.

## The changes these figures weigh

The changes, ranked by the cost the first table measures for each, largest first. All but **Each path held once** are in the code, and the figures do not decide it:

- **One listing per search.** In the first table every run re-listed once its root's watch went live, 1.2 and 2.5 s on Linux and 2.3–3.0 and 5.2–6.3 s on macOS, and swapped nothing. Under `93685df7` a listing is listed again only when it started before its watch and the gap needs it, and no Linux run re-listed ([measured](#one-listing-per-search)).
- **A sorted list that sends only the changes.** In the first table the swap to the client's next version took 1,041 and 2,070 ms on Linux and 519 and 1,152 ms on macOS, 67–74% of it the reset's entries' clone, encode, decode and tree build; the `aa48b9e3` columns measure what is left. The re-list itself stays, 2.4 s on Linux and 5.1 s on macOS from start to swap. A change too large for one frame is split across frames that the client applies as one ([why](../crates-wolf-core-src-session-decisions.md#searches-run-in-the-server)), so no list size passes `wire::MAX_FRAME`.
- **A tree index that removes a file.** Before `6cc951da` a re-list built the whole index in the server before its swap, 304 and 632 ms on Linux and 197 and 406 ms on macOS in the first table, and the client rebuilt it for an update that removed. Under `6cc951da` both apply the change, in 21–27 µs on Linux and 27–416 µs on macOS.
- **A persistent structure with a cheap clone.** In the first table every publish on the server and every update on the client that changes the list clones the tree index over the list so far, up to 165 ms on Linux and 43 ms on macOS at 500,204. Under `6cc951da` a clone copies the root's `Arc`, and a change copies only the path to each directory it touches. A served search still clones each first-listing batch into its log.
- **Each path held once.** The `seen` set holds about 100 bytes per entry on Linux and 203 on macOS, `display` beside `path` costs 37.7 bytes per entry in the frame, and the index holds its own copies. Under `6cc951da` the client's search bytes per entry, 381.7 on Linux and 607.8 on macOS at 251,204, are within 40 of its entries' and one index's, 381.6 and 569.5, since the mirror's index and the published one share their directories.
- **The ranks beside the entries.** In the first table each entry carries its rank: a 10-byte `mru_rank` pair per entry in the frame, and 8 of a `FileEntry`'s 56 bytes. An open recorded between listings then reorders an otherwise equal re-list, which swaps and sends the whole list. `FileSearchState::ranks` holds the ranks by position instead, and a re-list of the same files sends them alone.
