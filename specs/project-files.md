# Project files

A project's file list is what the file picker and the sidebar's file tree show: the files under the session's root, the working directory of the tab's Neovim. Core makes it ([Output: file-search session](architecture.md#output-file-search-session-core--front-end)), so both front-ends, and a session client through its server, show one list.

The list comes from [the git rule](#1-the-git-rule) when the root lies in a git working tree, and from [the walk rule](#2-the-walk-rule) everywhere else, and also when the repository cannot be read.

## 1. The git rule

Wolf looks for a repository in the root and in each directory above it, as git does. When the root lies in a repository's working tree, the list holds each file the repository tracks and each untracked file that no ignore rule matches, as `git ls-files --cached --others --exclude-standard` gives them. When the root is a directory below the top of the working tree, the list holds only the files under the root.

The ignore rules are git's: each `.gitignore` from the top of the working tree down, the repository's `info/exclude` and the global excludes file. A tracked file is listed whether or not a rule matches it.

Each submodule, and each untracked repository in the working tree that no ignore rule matches, lists its files by this rule applied to its own repository. A submodule that is not checked out lists nothing.

The rule has no cap on the count of files, on the time the list takes or on the depth of a directory, so the list is complete and never `truncated`. Wolf reads the repository itself and runs no `git`, so a machine without git lists the same files.

## 2. The walk rule

Outside a git working tree the list is a walk of the root that skips what the ignore files match: the `.gitignore` of each directory it enters and of each directory above the root up to `/`, each such directory's `.git/info/exclude`, and the global excludes file. It reads no `.ignore` file and follows no symbolic link.

The walk is bounded by `SearchBounds`, so that a root such as a home directory cannot run away. It stops at a count of files or after a time, and the list then says it is `truncated`. It also skips the directories past a depth and the home directory's `Library`, `.Trash` and `.cache`, which `truncated` does not report.

## 3. What the list never holds

- A directory, a symbolic link to a directory, or a broken symbolic link. A symbolic link to a file is listed.
- A tracked file that is missing from the disk.
- Anything under a directory named `.git` or `.wolf`, at any depth, even when the repository tracks it.

## 4. Names that begin with a period

Wolf never hides a file or a directory because its name begins with a period, on any platform. Only the rules above leave a file out, so a `.circleci/` or a `.config/` directory is listed like any other.

## 5. One list for the picker and the sidebar

The file picker and the sidebar's file tree list the same set, the one these rules give. Each runs a file search of its own at Neovim's working directory, and the tree is built from its search's entries.

A search keeps its list in path order, compared byte by byte on each file's path relative to the root, in every version it publishes, its first listing's included. With an empty query the file picker shows the recently-opened files first, from the most recent, and then the rest in the list's order.

## 6. Content search

When the root lies in a git working tree whose repository opens, content search searches the files the list holds and no other, among them a tracked file that an ignore rule matches and a symbolic link to a file.

Otherwise `rg` walks the root by the ignore files the walk rule reads and never enters a directory named `.git` or `.wolf`. Unlike the list, it is not bounded by `SearchBounds`, so it can search a file the list stops short of, and it searches no symbolic link, not even one to a file the list holds.

Either way a search leaves out what its own options and limits exclude, such as a binary file or one larger than `SEARCH_MAX_FILESIZE`.
