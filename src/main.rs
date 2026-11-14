use clap::{Parser, Subcommand};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::write::ZlibEncoder;
use flate2::Compression;


#[derive(Parser)]
#[command(name = "hgit", version, about)]
struct Cli
{
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands 
{
    Init,
    HashObject{
        file: String,
    },
    CatFile{
        #[arg(short = 'p')]
        pretty: bool, // map -p
        object: String, // store SHA-1 String
    },
    WriteTree,
    CommitTree {
        tree_sha: String,
        /// Parent commit. Repeat for each parent. Omit on the first commit.
        #[arg(short = 'p', num_args = 1, action = clap::ArgAction::Append)]
        parents: Vec<String>,
        #[arg(short = 'm')]
        message: String,
    },
    Commit {
        #[arg(short = 'm')]
        message: String,
    },
    Log,
    Checkout {
        commit: String,
    },
}
fn main() {

    let cli = Cli::parse();

    match cli.command 
    {
        Commands::Init => 
        {
            if Path::new(".hgit").exists()
            {
                println!("Repository Already Exists!");
                return;
            }

            fs::create_dir_all(".hgit/objects").expect("did not create main hgit folder");
            fs::create_dir_all(".hgit/refs/heads").expect("did not create sub hgit folders");
            fs::write(".hgit/HEAD", "ref: refs/heads/main\n").expect("did not write HEAD");
        }

        Commands::HashObject { file } => {
            let content = fs::read(&file).unwrap_or_else(|_| panic!("Could not read file: -{}-", file));
            let (hash_string, _) = store_object("blob", &content);
            println!("SHA-1 Hash:\n{}", hash_string);
        }

        Commands::CatFile { pretty, object } => {
            cat_file(pretty, &object);
        }

        Commands::WriteTree => {
            let (tree_hash, _) = write_tree(Path::new("."), true).expect("failed to write root tree");
            println!("{tree_hash}");
        }

        Commands::CommitTree { tree_sha, parents, message } => {
            let hash = commit_tree(&tree_sha, &parents, &message);
            println!("{hash}");
        }

        Commands::Commit { message } => {
            commit_head(&message);
        }

        Commands::Log => {
            log_history();
        }

        Commands::Checkout { commit } => {
            checkout_commit(&commit);
        }
    }
}

fn checkout_commit(commit: &str) {
    let commit = require_object(commit, "commit");
    let data = read_object(&commit);
    let (kind, content) = object_body(&data);
    if kind != "commit" {
        panic!("{commit} is a {kind}, expected a commit");
    }
    let text = String::from_utf8_lossy(content);
    let header = text.split_once("\n\n").map(|(header, _)| header).unwrap_or(text.as_ref());
    let tree = header
        .lines()
        .find_map(|line| line.strip_prefix("tree "))
        .unwrap_or_else(|| panic!("commit {commit} has no tree"));
    restore_tree(tree, Path::new("."));
}

fn restore_tree(tree_hash: &str, dir: &Path) {
    let data = read_object(tree_hash);
    let (kind, content) = object_body(&data);
    if kind != "tree" {
        panic!("{tree_hash} is a {kind}, expected a tree");
    }
    let entries = parse_tree_entries(content);
    fs::create_dir_all(dir).unwrap_or_else(|_| panic!("failed to create directory {}", dir.display()));

    let names: std::collections::HashSet<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    let existing = fs::read_dir(dir).unwrap_or_else(|_| panic!("failed to read directory {}", dir.display()));
    for item in existing {
        let item = item.expect("failed to read directory entry");
        let name = item.file_name().into_string().expect("invalid file name");
        if name.starts_with('.') || name == "target" || names.contains(name.as_str()) {
            continue;
        }
        remove_worktree_path(&item.path());
    }

    for entry in &entries {
        let path = dir.join(&entry.name);
        if entry.mode == "40000" {
            if path.is_file() {
                fs::remove_file(&path).unwrap_or_else(|_| panic!("failed to replace file {}", path.display()));
            }
            restore_tree(&entry.hash, &path);
        } else {
            if path.is_dir() {
                fs::remove_dir_all(&path).unwrap_or_else(|_| panic!("failed to replace directory {}", path.display()));
            }
            let blob = read_object(&entry.hash);
            let (blob_kind, bytes) = object_body(&blob);
            if blob_kind != "blob" {
                panic!("{} is a {blob_kind}, expected a blob", entry.hash);
            }
            fs::write(&path, bytes).unwrap_or_else(|_| panic!("failed to write {}", path.display()));
        }
    }
}

fn remove_worktree_path(path: &Path) {
    let file_type = fs::symlink_metadata(path)
        .unwrap_or_else(|_| panic!("failed to inspect {}", path.display()))
        .file_type();
    if file_type.is_dir() {
        fs::remove_dir_all(path).unwrap_or_else(|_| panic!("failed to remove {}", path.display()));
    } else {
        fs::remove_file(path).unwrap_or_else(|_| panic!("failed to remove {}", path.display()));
    }
}

fn log_history() {
    let branch = head_branch();
    let tip = read_ref(&branch).unwrap_or_else(|| panic!("branch has no commits: {branch}"));
    let mut pending = vec![tip];
    let mut seen = std::collections::HashSet::new();

    while let Some(hash) = pending.pop() {
        if !seen.insert(hash.clone()) {
            continue;
        }
        let parents = print_commit(&hash);
        for parent in parents.into_iter().rev() {
            pending.push(parent);
        }
    }
}

fn print_commit(hash: &str) -> Vec<String> {
    let data = read_object(hash);
    let (kind, content) = object_body(&data);
    if kind != "commit" {
        panic!("{hash} is a {kind}, expected a commit");
    }
    let text = String::from_utf8_lossy(content);
    let header = text.split_once("\n\n").map(|(header, _)| header).unwrap_or(text.as_ref());
    let parents: Vec<String> = header
        .lines()
        .filter_map(|line| line.strip_prefix("parent "))
        .map(str::to_string)
        .collect();

    println!("commit {hash}");
    print!("{text}");
    if !text.ends_with('\n') {
        println!();
    }
    println!();
    parents
}

fn commit_head(message: &str) {
    let branch = head_branch();
    let mut parents = Vec::new();
    if let Some(tip) = read_ref(&branch) {
        parents.push(tip);
    }

    let (tree_sha, _) = write_tree(Path::new("."), true).expect("failed to write root tree");
    let hash = commit_tree(&tree_sha, &parents, message);
    update_ref(&branch, &hash);
    println!("{hash}");
}

fn head_branch() -> String {
    let head = fs::read_to_string(".hgit/HEAD").expect("missing .hgit/HEAD; run init first");
    let head = head.trim();
    head.strip_prefix("ref: ")
        .unwrap_or_else(|| panic!("HEAD must point at a branch, got: {head}"))
        .to_string()
}

fn read_ref(branch: &str) -> Option<String> {
    let path = Path::new(".hgit").join(branch);
    let tip = fs::read_to_string(&path).ok()?;
    let tip = tip.trim();
    if tip.is_empty() {
        None
    } else {
        Some(tip.to_string())
    }
}

fn update_ref(branch: &str, hash: &str) {
    let path = Path::new(".hgit").join(branch);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("failed to create ref directory");
    }
    fs::write(&path, format!("{hash}\n")).expect("failed to update branch");
}

fn cat_file(pretty: bool, object: &str) {
    if !pretty {
        return;
    }
    let data = read_object(object);
    let (kind, content) = object_body(&data);
    match kind {
        "blob" => {
            use std::io::Write;
            std::io::stdout().write_all(content).expect("failed to write blob");
        }
        "commit" => print!("{}", String::from_utf8_lossy(content)),
        "tree" => print_tree(content),
        other => panic!("unknown object type: {other}"),
    }
}

fn read_object(object: &str) -> Vec<u8> {
    let object = object.to_ascii_lowercase();
    if object.len() < 3 {
        panic!("object id is too short: {object}");
    }
    let path = format!(".hgit/objects/{}/{}", &object[..2], &object[2..]);
    let compressed = fs::read(&path).unwrap_or_else(|_| panic!("Could not find object: {object}"));

    use flate2::read::ZlibDecoder;
    use std::io::Read;
    let mut decoder = ZlibDecoder::new(&compressed[..]);
    let mut data = Vec::new();
    decoder.read_to_end(&mut data).expect("Failed to decompress object data");
    data
}

fn object_body(data: &[u8]) -> (&str, &[u8]) {
    let null_pos = data.iter().position(|&byte| byte == 0).expect("object missing header");
    let header = std::str::from_utf8(&data[..null_pos]).expect("object header is not utf-8");
    let kind = header.split(' ').next().expect("object header missing type");
    (kind, &data[null_pos + 1..])
}

struct ParsedTreeEntry {
    mode: String,
    name: String,
    hash: String,
}

fn parse_tree_entries(mut content: &[u8]) -> Vec<ParsedTreeEntry> {
    let mut entries = Vec::new();
    while !content.is_empty() {
        let space = content.iter().position(|&byte| byte == b' ').expect("tree entry missing mode");
        let mode = std::str::from_utf8(&content[..space]).expect("tree mode is not utf-8").to_string();
        content = &content[space + 1..];

        let null_pos = content.iter().position(|&byte| byte == 0).expect("tree entry missing name");
        let name = std::str::from_utf8(&content[..null_pos]).expect("tree name is not utf-8").to_string();
        content = &content[null_pos + 1..];
        if content.len() < 20 {
            panic!("tree entry hash is truncated");
        }
        let hash = hex::encode(&content[..20]);
        content = &content[20..];
        entries.push(ParsedTreeEntry { mode, name, hash });
    }
    entries
}

fn print_tree(content: &[u8]) {
    for entry in parse_tree_entries(content) {
        let kind = match entry.mode.as_str() {
            "40000" => "tree",
            "160000" => "commit",
            _ => "blob",
        };
        println!("{} {kind} {} {}", entry.mode, entry.hash, entry.name);
    }
}

struct TreeEntry {
    mode: &'static str,
    name: String,
    hash: [u8; 20],
    is_dir: bool,
}

fn write_tree(dir: &Path, is_root: bool) -> Option<(String, [u8; 20])> {
    let mut entries = Vec::new();
    let paths = fs::read_dir(dir).unwrap_or_else(|_| panic!("failed to read directory {}", dir.display()));

    for path_result in paths {
        let entry = path_result.expect("failed to read directory entry");
        let file_name = entry.file_name().into_string().expect("invalid file name");
        if file_name.starts_with('.') || file_name == "target" {
            continue;
        }

        let file_type = entry.file_type().expect("failed to get file type");
        let path = entry.path();
        if file_type.is_dir() {
            if let Some((_, hash)) = write_tree(&path, false) {
                entries.push(TreeEntry {
                    mode: "40000",
                    name: file_name,
                    hash,
                    is_dir: true,
                });
            }
        } else if file_type.is_file() {
            let content = fs::read(&path).unwrap_or_else(|_| panic!("Could not read file: {}", path.display()));
            let (_, hash) = store_object("blob", &content);
            entries.push(TreeEntry {
                mode: "100644",
                name: file_name,
                hash,
                is_dir: false,
            });
        }
    }

    // Git does not record empty directories.
    if entries.is_empty() && !is_root {
        return None;
    }

    // A directory sorts as its name plus a trailing slash.
    entries.sort_by(|left, right| tree_sort_key(left).cmp(&tree_sort_key(right)));

    let mut body = Vec::new();
    use std::io::Write;
    for entry in &entries {
        write!(&mut body, "{} {}\0", entry.mode, entry.name).expect("failed to write tree entry");
        body.extend_from_slice(&entry.hash);
    }
    Some(store_object("tree", &body))
}

fn tree_sort_key(entry: &TreeEntry) -> Vec<u8> {
    let mut key = entry.name.clone().into_bytes();
    if entry.is_dir {
        key.push(b'/');
    }
    key
}

struct Signature {
    name: String,
    email: String,
    seconds: u64,
    tz: String,
}

fn commit_tree(tree_sha: &str, parents: &[String], message: &str) -> String {
    let tree_sha = require_object(tree_sha, "tree");
    let parents: Vec<String> = parents
        .iter()
        .map(|parent| require_object(parent, "parent"))
        .collect();

    let now = git_time();
    let author = signature(
        "GIT_AUTHOR_NAME",
        "GIT_AUTHOR_EMAIL",
        "GIT_AUTHOR_DATE",
        "Hadi",
        "hadi@example.com",
        now.clone(),
    );
    let committer = signature(
        "GIT_COMMITTER_NAME",
        "GIT_COMMITTER_EMAIL",
        "GIT_COMMITTER_DATE",
        &author.name,
        &author.email,
        now,
    );

    let mut body = format!("tree {tree_sha}\n");
    for parent in &parents {
        body.push_str(&format!("parent {parent}\n"));
    }
    body.push_str(&format!(
        "author {} <{}> {} {}\n",
        author.name, author.email, author.seconds, author.tz
    ));
    body.push_str(&format!(
        "committer {} <{}> {} {}\n",
        committer.name, committer.email, committer.seconds, committer.tz
    ));
    // Git separates the headers from the message with a blank line.
    body.push('\n');
    body.push_str(message);
    if !message.ends_with('\n') {
        body.push('\n');
    }

    let (hash, _) = store_object("commit", body.as_bytes());
    hash
}

fn signature(
    name_key: &str,
    email_key: &str,
    date_key: &str,
    default_name: &str,
    default_email: &str,
    default_time: (u64, String),
) -> Signature {
    let name = std::env::var(name_key).unwrap_or_else(|_| default_name.to_string());
    let email = std::env::var(email_key).unwrap_or_else(|_| default_email.to_string());
    let (seconds, tz) = match std::env::var(date_key) {
        Ok(raw) => parse_git_date(&raw).unwrap_or_else(|| {
            panic!("{date_key} must look like \"1710000000 +1000\", got: {raw}")
        }),
        Err(_) => default_time,
    };
    Signature {
        name,
        email,
        seconds,
        tz,
    }
}

fn parse_git_date(raw: &str) -> Option<(u64, String)> {
    let raw = raw.trim().strip_prefix('@').unwrap_or(raw.trim());
    let mut parts = raw.split_whitespace();
    let seconds = parts.next()?.parse().ok()?;
    let tz = parts.next().unwrap_or("+0000");
    if parts.next().is_some() || !is_timezone(tz) {
        return None;
    }
    Some((seconds, tz.to_string()))
}

fn is_timezone(tz: &str) -> bool {
    let bytes = tz.as_bytes();
    bytes.len() == 5
        && (bytes[0] == b'+' || bytes[0] == b'-')
        && bytes[1..].iter().all(|byte| byte.is_ascii_digit())
}

fn git_time() -> (u64, String) {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is before the unix epoch")
        .as_secs();
    (seconds, timezone_offset(seconds as i64))
}

fn timezone_offset(seconds: i64) -> String {
    // macOS `struct tm` ends with the seconds east of UTC.
    #[repr(C)]
    struct Tm {
        tm_sec: i32,
        tm_min: i32,
        tm_hour: i32,
        tm_mday: i32,
        tm_mon: i32,
        tm_year: i32,
        tm_wday: i32,
        tm_yday: i32,
        tm_isdst: i32,
        tm_gmtoff: i64,
        tm_zone: *const std::ffi::c_char,
    }

    unsafe extern "C" {
        fn localtime_r(clock: *const i64, result: *mut Tm) -> *mut Tm;
    }

    unsafe {
        let mut tm = std::mem::MaybeUninit::<Tm>::zeroed();
        if localtime_r(&seconds, tm.as_mut_ptr()).is_null() {
            return "+0000".to_string();
        }
        let offset = tm.assume_init().tm_gmtoff;
        let sign = if offset >= 0 { '+' } else { '-' };
        let offset = offset.unsigned_abs();
        format!("{sign}{:02}{:02}", offset / 3600, (offset % 3600) / 60)
    }
}

fn require_object(hash: &str, label: &str) -> String {
    let hash = hash.to_ascii_lowercase();
    if hash.len() != 40 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        panic!("{label} must be a 40-character hex hash, got: {hash}");
    }
    let path = format!(".hgit/objects/{}/{}", &hash[..2], &hash[2..]);
    if !Path::new(&path).is_file() {
        panic!("{label} object not found: {hash}");
    }
    hash
}

fn store_object(kind: &str, content: &[u8]) -> (String, [u8; 20]) {
    let header = format!("{kind} {}\0", content.len());
    let mut store_data = Vec::with_capacity(header.len() + content.len());
    store_data.extend_from_slice(header.as_bytes());
    store_data.extend_from_slice(content);

    use sha1::{Digest, Sha1};
    let mut hasher = Sha1::new();
    hasher.update(&store_data);
    let digest = hasher.finalize();
    let hash_bytes: [u8; 20] = digest
        .as_slice()
        .try_into()
        .expect("sha1 is 20 bytes");
    let hash_string = hex::encode(hash_bytes);

    let sub_folder_path = format!(".hgit/objects/{}", &hash_string[..2]);
    let file_path = format!("{sub_folder_path}/{}", &hash_string[2..]);

    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    use std::io::Write;
    encoder.write_all(&store_data).expect("Compression Failed");
    let compressed_data = encoder.finish().expect("Finalizing Compression Failed");

    fs::create_dir_all(&sub_folder_path).expect("Failed to create object subfolder");
    fs::write(&file_path, compressed_data).expect("Failed to write object file");

    (hash_string, hash_bytes)
}
