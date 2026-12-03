# Doc size pass

Last verified at commit `4d69d58398a642307e6e53fb1395cab76a8ac01b`.

The rules of a size pass, a task that brings documents under the markdown checker's limits. They come from the passes of [cleanup-14](retrospectives/cleanup-14.md) and [cleanup-15](retrospectives/cleanup-15.md), and from the sweep of [cleanup-13](retrospectives/cleanup-13.md). When such a task includes the coder, and what its "Done means" names, is in [The task files](../.claude/skills/regina/SKILL.md#the-task-files).

## What the checker measures

The rules themselves are in [`tools/lint/README.md`](../tools/lint/README.md#what-markdown-checks). A size pass needs these facts besides:

- `big-file` is the whole file's bytes, by `wc -c`, tables and fenced code included. It only warns, and in [cleanup-11](retrospectives/cleanup-11.md) four files already over it grew. The `markdown-size` step of `gates.sh` ([`markdown_size_check.sh`](../tools/lint/README.md#markdown_size_checksh)) fails a file over the limit in `HEAD` that grows, and a new file over it, and lets a file at or under it grow past it. Under regina only the implementation gate runs `gates.sh`, so the step never judges a technical writer's edit ([why](gates.sh.md#gate-order)).
- `entry-budget` counts the words of one `####` entry, and it fails. The two limits are separate: a file can pass one and not the other.
- `markdown_check.sh --entry-words <file>` prints each entry's count. `./tools/lint/markdown_all.sh` on Linux lists every file over the warning, since its scope, every Markdown file git knows of, is the widest; an architect runs it as `regina on linux -- ./tools/lint/markdown_all.sh`.
- Measure at the task's start, never from the request's figures. cleanup-15's request was stale, and its `markdown_all.sh` run found a README over the warning that the request had left out.
- "Done means" is the checker's output, with room left under each limit for the next change.

## What stays

- Every heading stays byte-identical. Comments, test headers and agent definitions that the writer may not edit link to headings, and `md-anchor` or `doc-anchor` fails on a moved one. Kept so, the link sweep has nothing to do, as in cleanup-14 and cleanup-15. Compare the heading lines with `git show <base>:<file>` to check.
- Every claim that another file cites stays true. Find the citations by `git grep` of the document's path, `.claude/skills/regina/` included (cleanup-15).
- Each source file keeps its `####` entry (cleanup-14), which doc-lint's `readme-entry` checks in the documentation gate.
- A comment found false is the coder's, or the test writer's in a test. A plan routes the known ones to their owner before the writer starts, and the writer batches any further ones into a single rejection (cleanup-14).

## What is cut, and what moves

- Cut a **Decisions** or **Gotchas** bullet only when its site states it, or when it fails both of `CLAUDE.md`'s questions.
- Log every cut with the site that states it, by `file:line` or by quoted text: whole bullets, every cut clause of a bullet, and every move into a shared section. A reviewer who samples a log of whole bullets alone misses the partial cuts (cleanup-14).
- Prefer deleting a whole sentence or clause to rewording it. Compression drops a referent or a qualifier, as cleanup-14's lost "when it waits" and four of cleanup-15's review notes show. List each rewritten sentence beside the `file:line` it was checked against (cleanup-15).
- Check every backticked name and signature against the code. cleanup-15's probe of names found wrong ones that no gate saw.
- A count in a README goes unflagged, because `code-count` reads only comments and `notes/`.

What moves, and where:

- Text about a subdirectory that has no README moves into a new README there. The crate README's table gains a row for it, and the entry the text left links the new README, as `crates/wolf-core/src/licenses/README.md` did in `3de37ec`.
- Where every subdirectory already has its README, a split would mean moving source files, which a documentation task does not open. Cut instead (cleanup-15).
- A rule that many entries restate moves once into a shared section, such as the `## Conventions` that `3de37ec` added to `crates/wolf-core/tests/README.md`.
- Rationale moves into a `notes/` mirror only under a heading that a comment already links, unless the comment's owner is in the task, the coder for code or the test writer for a test: doc-lint's `notes-unlinked` fails a mirror heading that no comment links (cleanup-15).

A heading that does move has every link into it retargeted, found by `git grep` for `<file>#<anchor>`. A link in a comment is the coder's to retarget in code, and the test writer's in a test. `md-anchor` checks the Markdown links in both gates, and `doc-anchor` checks the comment links in the documentation gate alone, and with them the anchored paths in strings and plain-text files.

## How the edits are made

- Edit entry by entry, and never rewrite a file whole: in [close-followups-4](retrospectives/close-followups-4.md), a whole-file write lost 67 names. A scripted replacement counts as an edit when each replacement asserts that it matches exactly once (cleanup-14, adopted in cleanup-15).
- A plan dictates facts and cut candidates, not finished prose, and checks each claim of any wording it suggests against the file it names. A plan's unchecked sentence became a review note in cleanup-14 and again in cleanup-15.
- The owner rereads each replaced sentence in its paragraph and fixes what no longer reads (cleanup-13).
- A plan locates each site to edit by the text it holds, never by a line number, which moves with every edit above it.
