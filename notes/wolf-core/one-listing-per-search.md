# wolf-core/src decisions: one listing per search

Last verified at commit `6cc951da97782ba062bb6ee2a348a3f9ea4aadde`.

A part of [the decisions of wolf-core's `src/`](../crates-wolf-core-src-decisions.md), beside [What a large list costs](large-lists.md).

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

Each directory queues two `IN_OPEN`, one on its own watch and one on its parent's, and the kernel queues one overflow event until the queue is read, which notify's event loop does only after the add returns. In notify itself at 500,204 files, the overflow reached notify's handler 6.6 ms after `fs watch live`, in a run that held every listing 3 s past it, and it came too when the listing waited for the watch. So the Linux "Catch-up re-lists" rows of [the cost tables](large-lists.md) measured the root forwarded as the watch went live and this overflow together, which fell in one debounce.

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
