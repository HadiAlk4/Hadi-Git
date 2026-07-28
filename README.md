# hgit (Hadi-Git)

A lightweight, custom implementation of the core Git version control engine written in Rust. `hgit` replicates Git's underlying object database architecture—handling object creation, Zlib compression, SHA-1 hashing, directory mapping, and commits.

## Features

- **`init`**: Initializes a new `.hgit` repository directory structure (`objects/` and `refs/heads/`).
- **`hash-object`**: Hashes a file content, wraps it in a Git `blob` header, compresses it using Zlib, and writes it to the object database.
- **`cat-file -p <hash>`**: Reads compressed binary objects from disk, inflates them, strips internal metadata headers, and outputs the raw content.
- **`write-tree`**: Traverses the current working directory, creates `blob` objects for files, and compiles a canonical binary `tree` object representing the directory state.
- **`commit-tree <tree_sha> -m "<message>"`**: Creates a `commit` object tying a specific tree snapshot to author metadata and a commit message.

