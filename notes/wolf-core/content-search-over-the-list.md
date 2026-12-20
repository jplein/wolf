# wolf-core/src decisions: content search over the list

Last verified at commit `14b2581c898a58ddc364628bb88535ebfcb8394a`.

A part of [the decisions of wolf-core's `src/`](../crates-wolf-core-src-decisions.md), beside [Search](search.md#what-a-project-contains).

When the root lies in a git working tree whose repository opens, a content search lists the project through `files::list_files`, the listing a file search makes, on a thread of its own, and runs the pinned `rg` over the listed files it reads. The paths go to `rg` relative to the root, with the root as its working directory, in batches of at most `RG_BATCH_BYTES` of arguments, one `rg` at a time. Elsewhere one `rg` walks the root, as [the walk and content search](search.md#the-walk-and-content-search) says.

The mechanism was chosen on the repository `file_list_probe` generates, 251,204 listable files, where each of 250,000 `.ts` files holds `return` on two of its eight lines and every thousandth also holds `zebrafish`. A search for `return` stops at the cap, so its "complete" is the match past `SEARCH_MAX_MATCHES`, and `zebrafish` makes every mechanism read every file. "Batches" ran the pinned `rg` 15.2.0 through `xargs` over `git ls-files`, the index first, as `git_listing::list` emits it. Each figure is the range of three runs on a warm cache.

macOS, 12 CPUs, under Seatbelt:

| Mechanism                                                           | `return`: first / complete | `zebrafish`: complete                              |
| ------------------------------------------------------------------- | -------------------------- | -------------------------------------------------- |
| One `rg` walk                                                       | 4–31 ms / 29–89 ms         | 5.3–7.0 s; 8.2–8.7 s in a later session            |
| Batches of 64 KiB, one at a time                                    | 25–32 ms / 49–61 ms        | —                                                  |
| Batches of 256 KiB, one at a time                                   | 29–73 ms / 53–100 ms       | 7.7–8.0 s (the later session)                      |
| Batches of 256 KiB in `git ls-files -co` order, 1 / 2 / 4 at a time | —                          | 9.5–10.0 / 8.2–9.1 / 8.5–8.8 s (the first session) |
| `git grep --untracked --exclude-standard -I -n --column`            | 799–933 ms / 825–962 ms    | 7.7–7.9 s                                          |

Linux, 32 CPUs:

| Mechanism                                       | `return`: first / complete | `zebrafish`: complete               |
| ----------------------------------------------- | -------------------------- | ----------------------------------- |
| One `rg` walk                                   | 1–2 ms / 3–4 ms            | 160–161 ms                          |
| Batches of 64 KiB, one at a time                | 19–22 ms / 21–24 ms        | 1.33–1.35 s                         |
| Batches of 128 KiB, 1 / 2 / 4 at a time         | —                          | 1.06–1.09 / 0.65–0.67 / 0.45 s      |
| Batches of 256 KiB, 1 / 2 / 4 at a time         | 33–34 ms / 35–36 ms        | 0.93–0.98 / 0.57–0.60 / 0.40–0.42 s |
| Batches of 1 MB, 1 / 2 / 4 at a time            | —                          | 0.78–0.79 / 0.52–0.54 / 0.39–0.41 s |
| Batches of 256 KiB, 2 at a time, absolute paths | —                          | 0.62–0.63 s                         |
| `git grep`, as on macOS                         | 248–283 ms / 252–290 ms    | 0.66–0.92 s                         |

Through core, `content_search_probe` gave these medians of three warm runs, each a literal, case-insensitive search over all files:

| Platform | Word        | One `rg` walk: first / complete                        | Batches over the list: first / complete |
| -------- | ----------- | ------------------------------------------------------ | --------------------------------------- |
| Linux    | `return`    | 1 / 5 ms                                               | 23 / 30 ms                              |
| Linux    | `zebrafish` | 5 / 157 ms                                             | 23 / 930 ms                             |
| macOS    | `return`    | 2 / 36 ms, and 2 / 28 ms later in the session          | 17 / 48 ms                              |
| macOS    | `zebrafish` | 68 / 5,742 ms, and 155 / 7,055 ms later in the session | 33 / 7,366 ms                           |

Why this mechanism:

- **Not `git grep`.** It needs a `git`, which a Mac may lack ([reading a repository with gix](search.md#reading-a-repository-with-gix)). Git 2.55.0 refuses `--untracked` with `--recurse-submodules`, so it cannot search a submodule's untracked files. Its output carries no `--json` submatch ranges, and it was the slowest to a first result on both platforms, because it reads the untracked files before it prints.
- **The common word stays fast.** A listing emits the index first, so batches reach a first result and the cap within tens of milliseconds of the walk.
- **One `rg` at a time.** On Linux a full read waits on core's listing, which `file_list_probe` [measured](search.md#no-cap-on-a-git-listing) at 1,553 ms with its tree index, so two or four `rg` at a time cut only `rg`'s share; on macOS two at a time stayed within the noise. One at a time keeps the single child slot a cancel kills.
- **Batches of 256 KiB of relative paths.** A path costs its length plus 9 bytes, for its terminating zero byte and its argument pointer. 256 KiB leaves room under macOS's `ARG_MAX` of 1 MiB for the environment and the fixed arguments, and on Linux 1 MB batches saved only 0.15 s of a full read. Absolute paths were slower, 0.62–0.63 s against 0.57–0.60 s, and fit fewer to a batch.
- **No timer.** The worker blocks for the first path, then takes what is queued, up to the budget. So the first batch holds the few paths the lister has sent, which gives the fast first result, and later batches fill while the previous `rg` runs.

What the pinned `rg` does with a path it is given, measured on macOS and, for binary files, links and errors, on Linux too:

- It applies no `--max-filesize`, `--glob`, `--iglob` or ignore file, and it does not quit on a binary file: ripgrep's `crates/core/flags/hiargs.rs` (15.1.0) builds `BinaryDetection::convert` for a haystack it is given and `quit` for one a walk finds. So core applies the size limit, by the length the listing read, and the Markdown-only filter, `is_markdown_name`, which matches a name as `--iglob '*.md'` does: in any case, `.md` itself included, and not `y.markdown.txt`.
- A walk skips a symbolic link to a file, while a given one is searched under its own path, so a search of the list searches the links the list holds.
- It prints a relative path as given, and `match_from_event` joins it to the root.

**The binary rule.** A search of the list drops every match of a file whose `end` event carries a `binary_offset`. A walk shows nothing of `\0head\nneedle after nul\n` or of `needle\n\0\n`, while given, `rg` prints their matches with the offsets 0 and 7, so the rule keeps the walk's result for a file whose zero byte lies in the first buffer `rg` reads. Keeping the matches before the offset instead would show `needle\n\0\n`'s line 1, which the walk never shows.

For a file whose first zero byte lies past 64 KiB, the parallel walk printed the match before it and `rg -j1` printed nothing, so the walk's result there depends on which thread's buffer `rg` grew; the list shows nothing. A given binary file is read up to its first match after the zero byte, or to its end: 500 files of 1 MiB, each with a zero byte first, took 20 ms given against 14–17 ms walked, warm, on macOS.

**The error rule.** A run that exits with code 2 or more records its message, and the first such message is the search's error. A run that printed its `summary` searched its batch, so the error is a file's, such as an unreadable one, and the next batch runs, as a walk searches on past an unreadable file. A run that printed none, as for an invalid regex or a failed spawn, failed before searching, so the search stops. The pinned `rg` printed its `summary` after an unreadable given file on both platforms.

**The cost.** Through core, the first result comes about 20 ms later than the walk's on both platforms. On macOS reading the files dominates a full read, and the list lies within one session's noise of the walk. On Linux a full read takes 930 ms against the walk's 157 ms ([a present limitation](../crates-wolf-core-src-decisions.md#present-limitations)).
