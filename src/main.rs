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
            let content = fs::read_to_string(&file).unwrap_or_else(|_| panic!("Could not read file: -{}-", file));
            let mut store_data = Vec::new();
            use std::io::Write;
            write!(&mut store_data, "blob {}\0{}", content.len(), content).expect("failed to format git object"); // formats the git header 

            // hashing - well calculate the SHA-1 hash so that if even a single comma changes well be able to see that theyre different 
            //after feeding it data_store SHA-1 will return a 20 byte sequence of binary data and then well encode them in a 40-character hex string 
            // the first two letters of the hash will become the name of the subfolder and the rest become the name of the actual sub folder 
            use sha1::{Sha1, Digest};
            let mut hasher = Sha1::new();
            hasher.update(&store_data);
            let result = hasher.finalize();
            let hash_string = hex::encode(result);

            let sub_folder_path = format!(".hgit/objects/{}", &hash_string[0..2]);
            let file_path = format!("{}/{}", sub_folder_path, &hash_string[2..]);

            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
            encoder.write_all(&store_data).expect("Compression Failed");
            let compressed_data = encoder.finish().expect("Finalizing Compression Failed");

            fs::create_dir_all(&sub_folder_path).expect("Failed to Create Object Subfolders");
            fs::write(&file_path, compressed_data).expect("Failed to Write Object Data File");

            println!("SHA-1 Hash:\n{}", hash_string);
            //println!("File Content:\n{}", content);
        }

        Commands::CatFile { pretty, object } => { // locate the file, read compressed bytes, decompress the data, strip the header 
            let sub_folder_path = format!(".hgit/objects/{}", &object[0..2]);
            let file_path = format!("{}/{}", sub_folder_path, &object[2..]);

            use flate2::read::ZlibDecoder;
            use std::io::Read;

            let compressed_data = fs::read(&file_path).unwrap_or_else(|_| panic!("Could not find object: {}", object));
            let mut decoder = ZlibDecoder::new(&compressed_data[..]);
            let mut uncompressed_data = Vec::new();
            decoder.read_to_end(&mut uncompressed_data).expect("Failed to decompress object data");

            if let Some(null_pos) = uncompressed_data.iter().position(|&b| b == 0){
                let content_bytes = &uncompressed_data[null_pos + 1..];

                let content_string = String::from_utf8_lossy(content_bytes);

                if pretty {
                    print!("{}", content_string);
                }
            }
        
        }

        Commands::WriteTree => {
            let mut entries = Vec::new();

            let paths = fs::read_dir(".").expect("failed to read current directory");

            for path_result in paths {
                let entry = path_result.expect("failed to read directory entry");
                let file_name = entry.file_name().into_string().expect("invalid file name");

                if file_name == "target" || file_name.starts_with(".") || file_name == "main" {
                    continue;
                }

                let file_type = entry.file_type().expect("failed to get file type");

                if file_type.is_file() {
                    entries.push(file_name);
                }
            }

            entries.sort();

            let mut tree_body = Vec::new();
            use sha1::{Sha1, Digest};

            for file_name in entries 
            {
                // read file content
                let content = fs::read_to_string(&file_name).unwrap_or_else(|_| panic!("Could not read file: {}", file_name));


                // prepare blob
                let mut store_data = Vec::new();
                use std::io::Write;
                write!(&mut store_data, "blob {}\0{}", content.len(), content).expect("failed to format blob");

                let mut hasher = Sha1::new();
                hasher.update(&store_data);
                let result = hasher.finalize(); // this is a generic 20 byte hash
                let hash_string = hex::encode(result);

                // save blob to disk
                let sub_folder_path = format!(".hgit/objects/{}", &hash_string[0..2]);
                let file_path = format!("{}/{}", sub_folder_path, &hash_string[2..]);

                let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
                encoder.write_all(&store_data).expect("Compression Failure");
                let compressed_data = encoder.finish().expect("Finalizing Compression");

                fs::create_dir_all(&sub_folder_path).expect("Failed to create object subfolder");
                fs::write(&file_path, compressed_data).expect("Failed to write object data file");

                // append entry to tree
                write!(&mut tree_body, "100644 {}\0", file_name).expect("Failed to write tree entry header");
                tree_body.extend_from_slice(&result);
            }

            // wrap tree in a tree size header

            let mut final_tree_object = Vec::new();
            use std::io::Write;
            write!(&mut final_tree_object, "tree {}\0", tree_body.len()).expect("failed to format tree header");
            final_tree_object.extend_from_slice(&tree_body);

            // hash and store the tree object itself
            let mut tree_hasher = Sha1::new();
            tree_hasher.update(&final_tree_object);
            let tree_hash_result = tree_hasher.finalize();
            let tree_hash_string = hex::encode(tree_hash_result);

            let tree_sub_folder = format!(".hgit/objects/{}", &tree_hash_string[0..2]);
            let tree_file_path = format!("{}/{}", tree_sub_folder, &tree_hash_string[2..]);

            let mut tree_encoder = ZlibEncoder::new(Vec::new(), Compression::default());
            tree_encoder.write_all(&final_tree_object).expect("Compression Failed");
            let compressed_tree = tree_encoder.finish().expect("Finalizing Compression");
            

            fs::create_dir_all(&tree_sub_folder).expect("failed to create tree sunfolder");
            fs::write(&tree_file_path, compressed_tree).expect("Failed to write tree object file");

            println!("{}", tree_hash_string);
        }

        Commands::CommitTree { tree_sha, parents, message } => {
            commit_tree(&tree_sha, &parents, &message);
        }
    }
}

struct Signature {
    name: String,
    email: String,
    seconds: u64,
    tz: String,
}

fn commit_tree(tree_sha: &str, parents: &[String], message: &str) {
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
    println!("{hash}");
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
