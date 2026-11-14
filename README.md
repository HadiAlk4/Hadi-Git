# hgit

hgit is a small Git written in Rust. It saves snapshots of your files in a `.hgit` folder, then lets you commit, read the history, and put an old snapshot back.

A snapshot is stored the same way Git stores one. File bytes go in a blob. A directory becomes a tree of those blobs. A commit points at a tree and, after the first commit, at the commit before it. Each object is named by its SHA-1 hash and compressed with zlib.

## What you can run

```
hgit init
hgit commit -m "message"
hgit log
hgit checkout <commit>
```

- **init** creates `.hgit`. That folder holds the objects, the branch files, and `HEAD`. `HEAD` points at `refs/heads/main`.
- **commit** saves the current directory and moves `main` to the new commit. The first commit has no parent. Each later commit records the previous tip of `main` as its parent.
- **log** reads `main` and prints that commit, then the one before it, and so on until the history ends. A merge is followed through every parent.
- **checkout** writes a commit's files back into the working directory and recreates its folders. Files that are not part of that snapshot are removed. `main` stays where it is.

Names that start with `.` are left out, and so is `target`. That keeps `.hgit` itself out of the snapshot.

## Commands that work on single objects

Use these when you want to build or inspect one object instead of moving the branch.

- **hash-object `<file>`** stores the file's bytes and prints the blob hash.
- **write-tree** stores the current directory, including subdirectories, and prints the tree hash.
- **commit-tree `<tree> -m "message"`** stores a commit for that tree and prints the commit hash. Add `-p <commit>` for each parent. This command does not move `main`.
- **cat-file -p `<hash>`** prints an object. A file is printed as its bytes. A directory is printed as `mode type hash name`. A commit is printed as its text.

The author on a new commit is `Hadi <hadi@example.com>`, using the computer's timezone. `GIT_AUTHOR_NAME`, `GIT_AUTHOR_EMAIL`, and `GIT_AUTHOR_DATE` replace the author. `GIT_COMMITTER_NAME`, `GIT_COMMITTER_EMAIL`, and `GIT_COMMITTER_DATE` replace the committer.
