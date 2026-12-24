# wolf-core/src decisions: FSEvents under disk churn

Last verified at commit `a540245acd80ec176f72b27ba5fe8922cf36cdfb`.

A part of [the decisions of wolf-core's `src/`](../crates-wolf-core-src-decisions.md).

What FSEvents delivers, and when, while other processes churn the volume, and what wolf's watcher waits on. The tests' rule that follows from it is under [FSEvents timing](../crates-wolf-core-tests-decisions.md#fsevents-timing).

## What it costs the file tree

On macOS the file tree can miss an external change made during heavy disk churn on the volume until the next re-list, which an nvim trigger such as `FocusGained` also starts ([a present limitation](../crates-wolf-core-src-decisions.md#present-limitations)). No wider wait covers a dropped event, and notify's kqueue backend would hold an open descriptor for each watched file and directory.

## Measured with no wolf code

On the macOS worker on 2026-12-16, by Swift programs with no wolf code, which create the stream notify 8.2.0 creates, with latency `0.0` and `kFSEventStreamCreateFlagNoDefer`:

- FSEvents delivers in batches across the host. While another process wrote 2,000-file trees elsewhere, it held single events for up to 18.8 s, out of order; with no added load, a create took up to 8.8 s to arrive.
- While another process created and deleted files in a loop elsewhere on the volume, a stream started before the loop got no event for any file written during it, not even a minute after the loop ended, and no `MustScanSubDirs` or dropped flag. A latency of `1.0` s without `kFSEventStreamCreateFlagNoDefer` fared the same, but for the loop's last write.
- A stream started after such a loop got its file's event in 0.6 s, while streams started before it never got theirs, written at the same moment. Two streams started together had the same fate for each of 20 writes.

On the macOS worker on 2026-12-24, by a Swift program with no wolf code that also stops each stream as notify does (`FSEventStreamStop`, `FSEventsGetCurrentEventId`, `FSEventsPurgeEventsForDeviceUpToEventId`, `FSEventStreamInvalidate`, `FSEventStreamRelease`), churn alone brought on no stall:

- 20 streams one after another with no load: delivery within 16 ms, start within 1 ms, stop and join within 1 ms.
- 40 streams one after another beside a `perl` process creating and deleting 2,000-file trees in `TMPDIR`: delivery within 1 ms, start within 15 ms.
- 16 streams started before 2, then 8, `perl` churners of 2,000-file trees, and before 4 churners of 50,000-file trees, delivered within 10, 33 and 34 ms. A stream started during the churn started in under 1 ms, and each teardown took at most 16 ms.

So what brings on the stall of 2026-12-16 is unmeasured.

## In wolf's watcher

On 2026-12-16, in a run of `file_search_rescan`'s `external_create_appears` under such a loop, no event at all reached wolf's watcher before the case's poll timed out, and a second watch started beside the session's saw none either. Run alone, the create's events reached it within about 2 s and the case passed.

From 2026-12-13 to 2026-12-23, `file_search_rescan`'s watcher cases failed under macOS gates of tasks that touched neither the tests nor the file search, the longest stall lasting about 40 minutes on 2026-12-16. Where a failure's verdict was recorded, the second watch beside the session's had seen no event either.

On 2026-12-24 those cases, on the real watcher, failed 0 of 20 runs under `bazel test --runs_per_test=20 --local_test_jobs=8 --flaky_test_attempts=1` of `file_search_rescan`, `file_search_git` and `many_cores` together.

## What notify delivers for a change

notify 8.2.0's FSEvents backend (`translate_flags` in its `src/fsevent.rs`) gives a created file as `Create(File)`, a removed one as `Remove(File)` and a data change as `Modify(Data(Content))`. A created or removed directory is `Create(Folder)` or `Remove(Folder)`, and each side of a rename is a `Modify(Name(RenameMode::Any))`, the two sides unpaired. Flags FSEvents coalesces into one event yield one notify event per flag, the create before the modify.

## What the watcher thread waits on

notify 8.2.0's FSEvents `watch` and `unwatch` call `stop()` then `run()` on the caller's thread. `run()` waits until the new stream's thread has scheduled and started it, and `stop()` stops that thread's run loop and joins the thread, which then makes the teardown calls above; `Drop` calls `stop()`. So on macOS `wolf-fs-watch` waits on FSEvents' calls at each watch, at each unwatch and at its exit.

That is why the repository-state poll runs on `wolf-repo-poll`, which makes no notify call: a watcher thread held in its watch step would hold every re-list a repository's state change owes. `file_search_watch_gap.rs`'s WG7 holds the watch back with `WOLF_FS_WATCH_DELAY_MS` and asserts that a `git add` still re-lists.

## Not the cause

- The temp root: a directory under `TMPDIR` and one under Bazel's output base lagged alike, on 2026-12-16.
- notify's `FSEventsPurgeEventsForDeviceUpToEventId` on a stream's stop, which returns false for a user other than root.
