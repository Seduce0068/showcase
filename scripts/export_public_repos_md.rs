//! Zero-dependency single-file Rust CLI to archive all public GitHub repositories
//! of a user into a single combined Markdown file (or word-bounded chunks) and
//! optionally upload them directly to Gemini Notebook via the official REST API.
//!
//! Build:
//!   rustc --edition 2021 -O export_public_repos_md.rs -o export-public-repos-md
//!
//! Test:
//!   rustc --edition 2021 --test -D warnings export_public_repos_md.rs -o /tmp/export-test && /tmp/export-test
//!
//! Run (single file + ZIP):
//!   ./export-public-repos-md --user Seduce0068 --out seduce0068_all_public_repos.md --zip
//!
//! Run (split <= 400k words & upload to a new Gemini Notebook):
//!   ./export-public-repos-md --user Seduce0068 --out /tmp/repos.md \
//!     --exclude-locks --no-forks --max-words 400000 --upload-notebook
//!
//! Optional environment variables:
//!   GITHUB_TOKEN          - Increases GitHub API rate limit (60/h -> 5000/h)
//!   USER_AGENT            - Overrides HTTP User-Agent header
//!   NOTEBOOK_ACCESS_TOKEN - OAuth 2.0 Bearer token with notebook scope (fallback: gcloud ADC)
//!   NOTEBOOK_PROJECT_ID   - GCP quota project ID for x-goog-user-project (fallback: GOOGLE_CLOUD_PROJECT / gcloud)

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DEFAULT_USER: &str = "Seduce0068";
const DEFAULT_USER_AGENT: &str = "export-public-repos-md/1.1";
const NOTEBOOK_API_ROOT: &str = "https://notebook.googleapis.com/v1";
const NOTEBOOK_UPLOAD_ROOT: &str = "https://notebook.googleapis.com/upload/v1";
const DEFAULT_NOTEBOOK_MAX_WORDS: usize = 400_000;
const MAX_HEADER_REPOS: usize = 20;

const BINARY_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "ico", "bmp", "tiff", "tif",
    "pdf", "zip", "tar", "gz", "tgz", "bz2", "xz", "7z", "rar", "zst",
    "woff", "woff2", "ttf", "otf", "eot",
    "mp3", "mp4", "wav", "ogg", "flac", "m4a", "webm", "mov", "avi", "mkv",
    "exe", "dll", "so", "dylib", "a", "o", "obj", "lib", "wasm",
    "pyc", "pyo", "class", "jar", "war",
    "sqlite", "sqlite3", "db", "db-shm", "db-wal",
    "icns", "psd", "ai", "eps", "bin", "dat", "pack", "idx",
    "doc", "docx", "xls", "xlsx", "ppt", "pptx",
];

const LOCK_FILENAMES: &[&str] = &[
    "cargo.lock",
    "package-lock.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lock",
    "bun.lockb",
    "poetry.lock",
    "uv.lock",
    "flake.lock",
    "gemfile.lock",
    "composer.lock",
    "go.sum",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum CompressMode {
    None,
    Zip,
    Xz,
    Gz,
}

struct Config {
    user: String,
    out_path: PathBuf,
    cache_dir: PathBuf,
    jobs: usize,
    include_private: bool,
    no_forks: bool,
    exclude_locks: bool,
    exclude_repos: BTreeSet<String>,
    allow_private_repos: Option<BTreeSet<String>>,
    max_file_bytes: Option<u64>,
    compress: CompressMode,
    max_words: Option<usize>,
    upload_notebook: bool,
    notebook_id: Option<String>,
    notebook_title: Option<String>,
    wait_active: bool,
    user_agent: String,
    github_token: Option<String>,
}

#[derive(Clone)]
struct RepoInfo {
    name: String,
    clone_url: String,
    html_url: String,
    default_branch: String,
    description: String,
    fork: bool,
    private: bool,
}

struct TextFileEntry {
    rel_path: String,
    lang: String,
    content: String,
}

struct RepoArchive {
    info: RepoInfo,
    status: Result<(), String>,
    files: Vec<TextFileEntry>,
    skipped: usize,
    total_bytes: usize,
}

struct ChunkOutput {
    path: PathBuf,
    display_name: String,
    word_count: usize,
    byte_len: u64,
    repos: Vec<String>,
}

fn print_usage() {
    eprintln!(
        "Usage: export-public-repos-md [OPTIONS]\n\
         \n\
         Options:\n\
           --user <NAME>            GitHub username (default: {DEFAULT_USER})\n\
           --out <PATH>             Output Markdown path (default: ./<user>_all_public_repos.md or _all_repos.md)\n\
           --cache-dir <DIR>        Shallow-clone cache dir (default: ~/.cache/public-repos-md/<user> or <user>-all)\n\
           --jobs <N>               Parallel clone/fetch workers (default: 8)\n\
           --include-private        Include private repos owned by --user (requires GITHUB_TOKEN or gh auth token)\n\
           --no-forks               Exclude forked repositories\n\
           --exclude-locks          Exclude lockfiles (Cargo.lock, package-lock.json, etc.)\n\
           --exclude-repo <NAME>    Exclude repository by name (case-insensitive, repeatable)\n\
           --allow-private-repo <NAME>  Allowlist private repo by name (case-insensitive, repeatable; fail-closed)\n\
           --allow-private-repos-file <PATH>  Read private repo allowlist (one name per line, # comments ignored)\n\
           --max-file-bytes <N>     Skip individual files larger than N bytes\n\
           --max-words <N>          Split output into <= N-word Markdown parts (auto 400000 with --upload-notebook)\n\
           --zip                    Shorthand for --compress zip\n\
           --compress <MODE>        Compression: none | zip | xz | gz (default: none)\n\
           --upload-notebook        Upload generated Markdown file(s) to Gemini Notebook API\n\
           --notebook-id <ID>       Existing notebook ID or notebooks/<id> (default: create new notebook)\n\
           --notebook-title <NAME>  Display name when creating a new notebook\n\
           --no-wait                Do not poll GetSource for ACTIVE state after upload\n\
           -h, --help               Show this help"
    );
}

fn default_cache_dir(user: &str, include_private: bool) -> PathBuf {
    let leaf = if include_private {
        format!("{user}-all")
    } else {
        user.to_string()
    };
    if let Ok(xdg) = env::var("XDG_CACHE_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("public-repos-md").join(&leaf);
        }
    }
    if let Ok(home) = env::var("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home)
                .join(".cache")
                .join("public-repos-md")
                .join(&leaf);
        }
    }
    env::temp_dir().join("public-repos-md").join(&leaf)
}

fn parse_args() -> Result<Config, String> {
    let mut args = env::args().skip(1);
    let mut user = DEFAULT_USER.to_string();
    let mut out_path: Option<PathBuf> = None;
    let mut cache_dir: Option<PathBuf> = None;
    let mut jobs: usize = 8;
    let mut include_private = false;
    let mut no_forks = false;
    let mut exclude_locks = false;
    let mut exclude_repos: BTreeSet<String> = BTreeSet::new();
    let mut allow_private_repos: Option<BTreeSet<String>> = None;
    let mut max_file_bytes: Option<u64> = None;
    let mut compress = CompressMode::None;
    let mut max_words: Option<usize> = None;
    let mut upload_notebook = false;
    let mut notebook_id: Option<String> = None;
    let mut notebook_title: Option<String> = None;
    let mut wait_active = true;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_usage();
                std::process::exit(0);
            }
            "--user" => {
                user = args.next().ok_or("--user requires a value")?;
            }
            "--out" => {
                out_path = Some(PathBuf::from(args.next().ok_or("--out requires a value")?));
            }
            "--cache-dir" => {
                cache_dir = Some(PathBuf::from(
                    args.next().ok_or("--cache-dir requires a value")?,
                ));
            }
            "--jobs" => {
                let v = args.next().ok_or("--jobs requires a value")?;
                jobs = v
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --jobs value: {v}"))?;
                if jobs == 0 {
                    return Err("--jobs must be >= 1".to_string());
                }
            }
            "--max-words" => {
                let v = args.next().ok_or("--max-words requires a value")?;
                let n = v
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --max-words value: {v}"))?;
                if n < 1_000 {
                    return Err("--max-words must be >= 1000".to_string());
                }
                max_words = Some(n);
            }
            "--include-private" => include_private = true,
            "--no-forks" => no_forks = true,
            "--exclude-locks" => exclude_locks = true,
            "--exclude-repo" => {
                let name = args.next().ok_or("--exclude-repo requires a value")?;
                let trimmed = name.trim();
                if !trimmed.is_empty() {
                    exclude_repos.insert(trimmed.to_ascii_lowercase());
                }
            }
            "--allow-private-repo" => {
                let name = args.next().ok_or("--allow-private-repo requires a value")?;
                let set = allow_private_repos.get_or_insert_with(BTreeSet::new);
                let trimmed = name.trim();
                if !trimmed.is_empty() {
                    set.insert(trimmed.to_ascii_lowercase());
                }
            }
            "--allow-private-repos-file" => {
                let path = args
                    .next()
                    .ok_or("--allow-private-repos-file requires a value")?;
                let entries = load_repo_allowlist(Path::new(&path))?;
                let set = allow_private_repos.get_or_insert_with(BTreeSet::new);
                set.extend(entries);
            }
            "--max-file-bytes" => {
                let v = args.next().ok_or("--max-file-bytes requires a value")?;
                let n = v
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --max-file-bytes value: {v}"))?;
                if n == 0 {
                    return Err("--max-file-bytes must be >= 1".to_string());
                }
                max_file_bytes = Some(n);
            }
            "--zip" => compress = CompressMode::Zip,
            "--compress" => {
                let mode = args.next().ok_or("--compress requires a value")?;
                compress = match mode.as_str() {
                    "none" => CompressMode::None,
                    "zip" => CompressMode::Zip,
                    "xz" => CompressMode::Xz,
                    "gz" => CompressMode::Gz,
                    _ => return Err(format!("unsupported --compress mode: {mode}")),
                };
            }
            "--upload-notebook" => upload_notebook = true,
            "--notebook-id" => {
                notebook_id = Some(args.next().ok_or("--notebook-id requires a value")?);
            }
            "--notebook-title" => {
                notebook_title = Some(args.next().ok_or("--notebook-title requires a value")?);
            }
            "--no-wait" => wait_active = false,
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    if upload_notebook && max_words.is_none() {
        max_words = Some(DEFAULT_NOTEBOOK_MAX_WORDS);
    }

    let out_path = out_path.unwrap_or_else(|| {
        let suffix = if include_private {
            "all_repos.md"
        } else {
            "all_public_repos.md"
        };
        PathBuf::from(format!("{}_{suffix}", user.to_lowercase()))
    });
    let cache_dir = cache_dir.unwrap_or_else(|| default_cache_dir(&user, include_private));
    let user_agent = env::var("USER_AGENT")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_USER_AGENT.to_string());
    let github_token = resolve_github_token(include_private)?;

    Ok(Config {
        user,
        out_path,
        cache_dir,
        jobs,
        include_private,
        no_forks,
        exclude_locks,
        exclude_repos,
        allow_private_repos,
        max_file_bytes,
        compress,
        max_words,
        upload_notebook,
        notebook_id,
        notebook_title,
        wait_active,
        user_agent,
        github_token,
    })
}

// ---------------------------------------------------------------------------
// Minimal RFC 8259 JSON parser & serializer helpers (std-only)
// ---------------------------------------------------------------------------

#[derive(Debug)]
enum Json {
    Null,
    Bool(bool),
    Number,
    Str(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<Json, String> {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => self.parse_string().map(Json::Str),
            Some(b't') => self.expect_lit(b"true").map(|_| Json::Bool(true)),
            Some(b'f') => self.expect_lit(b"false").map(|_| Json::Bool(false)),
            Some(b'n') => self.expect_lit(b"null").map(|_| Json::Null),
            Some(b'-') | Some(b'0'..=b'9') => self.parse_number(),
            other => Err(format!("unexpected byte {:?} at {}", other, self.pos)),
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> Result<(), String> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(format!("expected literal at {}", self.pos))
        }
    }

    fn parse_number(&mut self) -> Result<Json, String> {
        while let Some(b) = self.peek() {
            if matches!(b, b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') {
                self.pos += 1;
            } else {
                break;
            }
        }
        Ok(Json::Number)
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err("truncated \\u escape".to_string());
        }
        let s = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
            .map_err(|e| e.to_string())?;
        self.pos += 4;
        u16::from_str_radix(s, 16).map_err(|_| format!("invalid hex escape: {s}"))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(format!("expected '\"' at {}", self.pos));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                if self.pos >= self.bytes.len() {
                    return Err("unterminated escape".to_string());
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                return Err("missing low surrogate".to_string());
                            }
                            self.pos += 2;
                            let low = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return Err(format!("invalid low surrogate: {low:#06x}"));
                            }
                            let cp = 0x10000
                                + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                            let ch = char::from_u32(cp).ok_or("invalid surrogate pair")?;
                            out.push(ch);
                        } else if (0xDC00..=0xDFFF).contains(&code) {
                            return Err(format!("unexpected lone low surrogate: {code:#06x}"));
                        } else {
                            let ch = char::from_u32(code as u32).ok_or("invalid unicode escape")?;
                            out.push(ch);
                        }
                    }
                    _ => return Err(format!("invalid escape byte {esc}")),
                }
            } else {
                let start = self.pos;
                while self.pos < self.bytes.len()
                    && self.bytes[self.pos] != b'"'
                    && self.bytes[self.pos] != b'\\'
                {
                    self.pos += 1;
                }
                let slice = std::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|e| e.to_string())?;
                out.push_str(slice);
            }
        }
        Err("unterminated string".to_string())
    }

    fn parse_array(&mut self) -> Result<Json, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Json::Array(items));
                }
                _ => return Err(format!("expected ',' or ']' at {}", self.pos)),
            }
        }
    }

    fn parse_object(&mut self) -> Result<Json, String> {
        self.pos += 1; // '{'
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Json::Object(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(format!("expected ':' at {}", self.pos));
            }
            self.pos += 1;
            let val = self.parse_value()?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Json::Object(map));
                }
                _ => return Err(format!("expected ',' or '}}' at {}", self.pos)),
            }
        }
    }
}

fn json_str(obj: &BTreeMap<String, Json>, key: &str) -> String {
    match obj.get(key) {
        Some(Json::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

fn json_bool(obj: &BTreeMap<String, Json>, key: &str) -> bool {
    matches!(obj.get(key), Some(Json::Bool(true)))
}

fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 2);
    out.push('"');
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(&mut out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn curl_config_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' | '\r' => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

// ---------------------------------------------------------------------------
// GitHub API & git sync
// ---------------------------------------------------------------------------

fn resolve_github_token(include_private: bool) -> Result<Option<String>, String> {
    if let Ok(tok) = env::var("GITHUB_TOKEN") {
        let trimmed = tok.trim();
        if !trimmed.is_empty() {
            return Ok(Some(trimmed.to_string()));
        }
    }
    if !include_private {
        return Ok(None);
    }
    if let Ok(out) = Command::new("gh")
        .args(["auth", "token", "--hostname", "github.com"])
        .stdin(Stdio::null())
        .output()
    {
        if out.status.success() {
            let tok = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !tok.is_empty() {
                return Ok(Some(tok));
            }
        }
    }
    Err(
        "--include-private requires GITHUB_TOKEN or an authenticated `gh auth token` session"
            .to_string(),
    )
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i];
        let b1 = if i + 1 < input.len() { input[i + 1] } else { 0 };
        let b2 = if i + 2 < input.len() { input[i + 2] } else { 0 };
        let n = ((b0 as u32) << 16) | ((b1 as u32) << 8) | (b2 as u32);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if i + 1 < input.len() {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < input.len() {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

fn git_extraheader_value(token: &str) -> String {
    let creds = format!("x-access-token:{token}");
    format!("AUTHORIZATION: basic {}", base64_encode(creds.as_bytes()))
}

fn is_repo_excluded(name: &str, excluded: &BTreeSet<String>) -> bool {
    excluded.contains(&name.to_ascii_lowercase())
}

fn parse_repo_allowlist(content: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in content.lines() {
        let trimmed = line.split('#').next().unwrap_or("").trim();
        if !trimmed.is_empty() {
            out.insert(trimmed.to_ascii_lowercase());
        }
    }
    out
}

fn load_repo_allowlist(path: &Path) -> Result<BTreeSet<String>, String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("failed to read allowlist {}: {e}", path.display()))?;
    Ok(parse_repo_allowlist(&content))
}

fn is_private_repo_allowed(
    name: &str,
    private: bool,
    allow_private: Option<&BTreeSet<String>>,
) -> bool {
    if !private {
        return true;
    }
    match allow_private {
        None => true,
        Some(allowed) => allowed.contains(&name.to_ascii_lowercase()),
    }
}

fn repo_owned_by(obj: &BTreeMap<String, Json>, expected_user: &str) -> bool {
    match obj.get("owner") {
        Some(Json::Object(owner)) => json_str(owner, "login").eq_ignore_ascii_case(expected_user),
        _ => false,
    }
}

fn fetch_repos(cfg: &Config) -> Result<Vec<RepoInfo>, String> {
    let mut repos = Vec::new();
    let mut page = 1usize;

    loop {
        let url = if cfg.include_private {
            format!(
                "https://api.github.com/user/repos?affiliation=owner&visibility=all&per_page=100&page={page}"
            )
        } else {
            format!(
                "https://api.github.com/users/{}/repos?type=public&per_page=100&page={}",
                cfg.user, page
            )
        };
        let mut config_lines = format!(
            "user-agent = {}\nheader = {}\n",
            curl_config_escape(&cfg.user_agent),
            curl_config_escape("Accept: application/vnd.github+json"),
        );
        if let Some(ref tok) = cfg.github_token {
            config_lines.push_str(&format!(
                "header = {}\n",
                curl_config_escape(&format!("Authorization: Bearer {tok}"))
            ));
        }

        let mut child = Command::new("curl")
            .args([
                "-sS",
                "--fail",
                "--http1.1",
                "--retry",
                "3",
                "--retry-all-errors",
                "--retry-delay",
                "2",
                "-K",
                "-",
                &url,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("failed to execute curl: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(config_lines.as_bytes())
                .map_err(|e| format!("failed to write curl config: {e}"))?;
        }
        let output = child
            .wait_with_output()
            .map_err(|e| format!("failed to wait for curl: {e}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("curl failed on page {page}: {stderr}"));
        }

        let body = String::from_utf8(output.stdout).map_err(|e| e.to_string())?;
        let mut parser = JsonParser::new(&body);
        let parsed = parser.parse_value()?;
        let arr = match parsed {
            Json::Array(a) => a,
            _ => return Err("unexpected GitHub API response (expected JSON array)".to_string()),
        };

        let count = arr.len();
        for item in arr {
            if let Json::Object(obj) = item {
                if cfg.include_private && !repo_owned_by(&obj, &cfg.user) {
                    continue;
                }
                let fork = json_bool(&obj, "fork");
                if cfg.no_forks && fork {
                    continue;
                }
                let private = json_bool(&obj, "private");
                let name = json_str(&obj, "name");
                if is_repo_excluded(&name, &cfg.exclude_repos) {
                    continue;
                }
                if !is_private_repo_allowed(&name, private, cfg.allow_private_repos.as_ref()) {
                    continue;
                }
                let clone_url = json_str(&obj, "clone_url");
                let html_url = json_str(&obj, "html_url");
                let default_branch = json_str(&obj, "default_branch");
                let description = json_str(&obj, "description");
                if !name.is_empty() && !clone_url.is_empty() {
                    repos.push(RepoInfo {
                        name,
                        clone_url,
                        html_url,
                        default_branch,
                        description,
                        fork,
                        private,
                    });
                }
            }
        }

        if count < 100 {
            break;
        }
        page += 1;
    }

    repos.sort_by_key(|a| a.name.to_lowercase());
    Ok(repos)
}

fn run_git(args: &[&str], user_agent: &str, github_auth_header: Option<&str>) -> Result<(), String> {
    let ua_cfg = format!("http.userAgent={user_agent}");
    let mut cmd = Command::new("git");
    cmd.arg("-c")
        .arg(&ua_cfg)
        .arg("-c")
        .arg("http.version=HTTP/1.1")
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null());
    if let Some(hdr) = github_auth_header {
        cmd.env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "http.https://github.com/.extraheader")
            .env("GIT_CONFIG_VALUE_0", hdr);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("failed to spawn git: {e}"))?;

    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(stderr)
    }
}

fn sync_repo(
    repo: &RepoInfo,
    cache_dir: &Path,
    user_agent: &str,
    github_token: Option<&str>,
) -> Result<PathBuf, String> {
    let dest = cache_dir.join(&repo.name);
    let dest_str = dest.to_string_lossy().to_string();
    let auth_header = if repo.private && repo.clone_url.starts_with("https://github.com/") {
        github_token.map(git_extraheader_value)
    } else {
        None
    };

    if dest.join(".git").is_dir() {
        let branch = if repo.default_branch.is_empty() {
            "HEAD"
        } else {
            repo.default_branch.as_str()
        };
        let fetch_res = run_git(
            &["-C", &dest_str, "fetch", "--depth", "1", "origin", branch],
            user_agent,
            auth_header.as_deref(),
        );
        if fetch_res.is_ok()
            && run_git(
                &["-C", &dest_str, "reset", "--hard", "FETCH_HEAD"],
                user_agent,
                None,
            )
            .is_ok()
        {
            let _ = run_git(&["-C", &dest_str, "clean", "-fdx"], user_agent, None);
            return Ok(dest);
        }
        let _ = fs::remove_dir_all(&dest);
    } else if dest.exists() {
        let _ = fs::remove_dir_all(&dest);
    }

    run_git(
        &[
            "clone",
            "--depth",
            "1",
            "--single-branch",
            &repo.clone_url,
            &dest_str,
        ],
        user_agent,
        auth_header.as_deref(),
    )?;
    Ok(dest)
}

// ---------------------------------------------------------------------------
// File scanning, text detection & Markdown formatting
// ---------------------------------------------------------------------------

fn is_binary_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            let lower = e.to_ascii_lowercase();
            BINARY_EXTENSIONS.iter().any(|&b| b == lower)
        })
        .unwrap_or(false)
}

fn is_lockfile(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|n| {
            let lower = n.to_ascii_lowercase();
            LOCK_FILENAMES.iter().any(|&l| l == lower)
        })
        .unwrap_or(false)
}

fn detect_lang(path: &Path) -> &'static str {
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        let lower = name.to_ascii_lowercase();
        if lower == "dockerfile" || lower.starts_with("dockerfile.") {
            return "dockerfile";
        }
        if lower == "makefile" || lower == "gnumakefile" {
            return "makefile";
        }
        if lower == "cargo.lock" {
            return "toml";
        }
        if matches!(lower.as_str(), ".gitignore" | ".gitattributes" | ".editorconfig") {
            return "text";
        }
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("rs") => "rust",
        Some("py") => "python",
        Some("js" | "mjs" | "cjs") => "javascript",
        Some("ts") => "typescript",
        Some("tsx") => "tsx",
        Some("jsx") => "jsx",
        Some("md" | "markdown") => "markdown",
        Some("json" | "jsonl") => "json",
        Some("jsonc") => "jsonc",
        Some("toml" | "lock") => "toml",
        Some("yaml" | "yml") => "yaml",
        Some("sh" | "bash") => "bash",
        Some("zsh") => "zsh",
        Some("fish") => "fish",
        Some("ps1") => "powershell",
        Some("bat" | "cmd") => "bat",
        Some("html" | "htm") => "html",
        Some("css") => "css",
        Some("scss") => "scss",
        Some("sass") => "sass",
        Some("xml" | "svg") => "xml",
        Some("sql") => "sql",
        Some("c" | "h") => "c",
        Some("cpp" | "cc" | "cxx" | "hpp") => "cpp",
        Some("go") => "go",
        Some("java") => "java",
        Some("kt") => "kotlin",
        Some("swift") => "swift",
        Some("rb") => "ruby",
        Some("php") => "php",
        Some("lua") => "lua",
        Some("nix") => "nix",
        Some("ini" | "cfg" | "service" | "timer" | "desktop") => "ini",
        Some("conf") => "conf",
        Some("env") => "dotenv",
        Some("mk") => "makefile",
        Some("vim") => "vim",
        Some("diff" | "patch") => "diff",
        Some("csv") => "csv",
        Some("tsv") => "tsv",
        Some("txt" | "log") => "text",
        _ => "",
    }
}

fn choose_fence(text: &str) -> String {
    let mut max_run = 0usize;
    let mut current = 0usize;
    for b in text.bytes() {
        if b == b'`' {
            current += 1;
            if current > max_run {
                max_run = current;
            }
        } else {
            current = 0;
        }
    }
    "`".repeat((max_run + 1).max(3))
}

fn collect_repo_files(
    root: &Path,
    dir: &Path,
    exclude_locks: bool,
    max_file_bytes: Option<u64>,
    out_files: &mut Vec<TextFileEntry>,
    skipped: &mut usize,
    total_bytes: &mut usize,
) -> io::Result<()> {
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());

    let mut subdirs = Vec::new();
    let mut files = Vec::new();

    for entry in entries {
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let meta = match fs::symlink_metadata(entry.path()) {
            Ok(m) => m,
            Err(_) => {
                *skipped += 1;
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            *skipped += 1;
            continue;
        }
        if meta.is_dir() {
            subdirs.push(entry.path());
        } else if meta.is_file() {
            files.push(entry.path());
        }
    }

    for fp in files {
        if is_binary_ext(&fp) || (exclude_locks && is_lockfile(&fp)) {
            *skipped += 1;
            continue;
        }
        if let Some(limit) = max_file_bytes {
            match fs::metadata(&fp) {
                Ok(m) if m.len() <= limit => {}
                _ => {
                    *skipped += 1;
                    continue;
                }
            }
        }
        let raw = match fs::read(&fp) {
            Ok(b) => b,
            Err(_) => {
                *skipped += 1;
                continue;
            }
        };
        if raw.contains(&0u8) {
            *skipped += 1;
            continue;
        }
        let slice = if raw.starts_with(&[0xEF, 0xBB, 0xBF]) {
            &raw[3..]
        } else {
            &raw[..]
        };
        match std::str::from_utf8(slice) {
            Ok(s) => {
                let rel = fp
                    .strip_prefix(root)
                    .unwrap_or(&fp)
                    .to_string_lossy()
                    .replace('\\', "/");
                *total_bytes += s.len();
                out_files.push(TextFileEntry {
                    rel_path: rel,
                    lang: detect_lang(&fp).to_string(),
                    content: s.to_string(),
                });
            }
            Err(_) => {
                *skipped += 1;
            }
        }
    }

    for sub in subdirs {
        collect_repo_files(
            root,
            &sub,
            exclude_locks,
            max_file_bytes,
            out_files,
            skipped,
            total_bytes,
        )?;
    }
    Ok(())
}

fn collect_repo_archive(
    repo: &RepoInfo,
    repo_dir: &Path,
    exclude_locks: bool,
    max_file_bytes: Option<u64>,
) -> RepoArchive {
    let mut files = Vec::new();
    let mut skipped = 0usize;
    let mut total_bytes = 0usize;
    match collect_repo_files(
        repo_dir,
        repo_dir,
        exclude_locks,
        max_file_bytes,
        &mut files,
        &mut skipped,
        &mut total_bytes,
    ) {
        Ok(()) => RepoArchive {
            info: repo.clone(),
            status: Ok(()),
            files,
            skipped,
            total_bytes,
        },
        Err(e) => {
            let err = e.to_string();
            eprintln!("  [FAILED] {} (scan): {}", repo.name, err);
            RepoArchive {
                info: repo.clone(),
                status: Err(err),
                files: Vec::new(),
                skipped: 0,
                total_bytes: 0,
            }
        }
    }
}

fn check_archive_complete(archives: &[RepoArchive]) -> Result<(), String> {
    let failed: Vec<&str> = archives
        .iter()
        .filter(|a| a.status.is_err())
        .map(|a| a.info.name.as_str())
        .collect();
    if !failed.is_empty() {
        return Err(format!(
            "{} of {} repositories failed to sync/export ({}); aborting to prevent publishing an incomplete archive",
            failed.len(),
            archives.len(),
            failed.join(", ")
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Chunked Markdown rendering (--max-words)
// ---------------------------------------------------------------------------

fn count_words(s: &str) -> usize {
    s.split_whitespace().count()
}

fn split_line_by_words(line: &str, max_words: usize) -> Vec<String> {
    let limit = max_words.max(1);
    if count_words(line) <= limit {
        return vec![line.to_string()];
    }
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut count = 0usize;
    for tok in line.split_whitespace() {
        if count == limit {
            buf.push('\n');
            out.push(std::mem::take(&mut buf));
            count = 0;
        }
        if count > 0 {
            buf.push(' ');
        }
        buf.push_str(tok);
        count += 1;
    }
    if !buf.is_empty() {
        buf.push('\n');
        out.push(buf);
    }
    out
}

fn format_repo_list_bounded(repos: &[String]) -> String {
    if repos.len() <= MAX_HEADER_REPOS {
        repos.join(", ")
    } else {
        let shown = repos[..MAX_HEADER_REPOS].join(", ");
        let remaining = repos.len() - MAX_HEADER_REPOS;
        format!("{shown} (+{remaining} more)")
    }
}

fn render_file_block(repo_name: &str, rel_path: &str, lang: &str, content: &str) -> String {
    let fence = choose_fence(content);
    let mut s = String::with_capacity(content.len() + rel_path.len() + 64);
    s.push_str("### `");
    s.push_str(repo_name);
    s.push('/');
    s.push_str(rel_path);
    s.push_str("`\n\n");
    s.push_str(&fence);
    s.push_str(lang);
    s.push('\n');
    s.push_str(content);
    if !content.is_empty() && !content.ends_with('\n') {
        s.push('\n');
    }
    s.push_str(&fence);
    s.push_str("\n\n");
    s
}

struct BuiltChunk {
    repos: Vec<String>,
    body: String,
}

struct RenderedChunkDoc {
    repos: Vec<String>,
    full_text: String,
    word_count: usize,
}

fn build_chunks_by_words(archives: &[RepoArchive], max_words: usize) -> Vec<BuiltChunk> {
    // Bounded header (<= 20 repo names + fixed metadata) is always well under 120 words.
    let header_reserve = 250usize.min(max_words / 5);
    let budget = max_words.saturating_sub(header_reserve).max(1);

    let mut chunks: Vec<BuiltChunk> = Vec::new();
    let mut cur_body = String::new();
    let mut cur_words = 0usize;
    let mut cur_repos: BTreeSet<String> = BTreeSet::new();

    let flush = |chunks: &mut Vec<BuiltChunk>,
                 cur_body: &mut String,
                 cur_words: &mut usize,
                 cur_repos: &mut BTreeSet<String>| {
        if !cur_body.is_empty() {
            chunks.push(BuiltChunk {
                repos: cur_repos.iter().cloned().collect(),
                body: std::mem::take(cur_body),
            });
            *cur_words = 0;
            cur_repos.clear();
        }
    };

    for a in archives {
        let mut repo_header = format!(
            "## Repository: {}\n\n- **URL**: {}\n- **Visibility**: {}\n- **Default Branch**: `{}`\n- **Fork**: {}\n",
            a.info.name,
            a.info.html_url,
            if a.info.private { "Private" } else { "Public" },
            a.info.default_branch,
            if a.info.fork { "Yes" } else { "No" }
        );
        if !a.info.description.is_empty() {
            repo_header.push_str(&format!("- **Description**: {}\n", a.info.description));
        }
        repo_header.push_str(&format!(
            "- **Text Files Included**: {} (Skipped: {})\n\n",
            a.files.len(),
            a.skipped
        ));
        let repo_header_words = count_words(&repo_header);

        let repo_total_words: usize = repo_header_words
            + a.files
                .iter()
                .map(|f| count_words(&f.content) + 8)
                .sum::<usize>();

        // Prefer keeping an entire repo together if it fits in a fresh chunk
        if !cur_body.is_empty()
            && repo_total_words <= budget
            && cur_words + repo_total_words > budget
        {
            flush(&mut chunks, &mut cur_body, &mut cur_words, &mut cur_repos);
        }

        if cur_words + repo_header_words > budget && !cur_body.is_empty() {
            flush(&mut chunks, &mut cur_body, &mut cur_words, &mut cur_repos);
        }
        cur_body.push_str(&repo_header);
        cur_words += repo_header_words;
        cur_repos.insert(a.info.name.clone());

        for f in &a.files {
            let block = render_file_block(&a.info.name, &f.rel_path, &f.lang, &f.content);
            let block_words = count_words(&block);

            if block_words <= budget {
                let cont = format!("## Repository: {} (continued)\n\n", a.info.name);
                let cont_words = count_words(&cont);
                if cur_words + block_words > budget && !cur_body.is_empty() {
                    flush(&mut chunks, &mut cur_body, &mut cur_words, &mut cur_repos);
                    if cont_words + block_words <= budget {
                        cur_words += cont_words;
                        cur_body.push_str(&cont);
                    }
                }
                cur_body.push_str(&block);
                cur_words += block_words;
                cur_repos.insert(a.info.name.clone());
            } else {
                // Single file exceeds budget: split on line boundaries, and split overlong single lines by words
                let mut part_idx = 1usize;
                let mut seg = String::new();
                let mut seg_words = 0usize;
                let file_budget = budget.saturating_sub(64).max(1);

                for raw_line in f.content.split_inclusive('\n') {
                    for line_piece in split_line_by_words(raw_line, file_budget) {
                        let lw = count_words(&line_piece);
                        if seg_words + lw > file_budget && !seg.is_empty() {
                            let sub_rel = format!("{} (part {})", f.rel_path, part_idx);
                            let sub_block =
                                render_file_block(&a.info.name, &sub_rel, &f.lang, &seg);
                            let sub_words = count_words(&sub_block);
                            if cur_words + sub_words > budget && !cur_body.is_empty() {
                                flush(&mut chunks, &mut cur_body, &mut cur_words, &mut cur_repos);
                            }
                            cur_body.push_str(&sub_block);
                            cur_words += sub_words;
                            cur_repos.insert(a.info.name.clone());
                            seg.clear();
                            seg_words = 0;
                            part_idx += 1;
                        }
                        seg.push_str(&line_piece);
                        seg_words += lw;
                    }
                }
                if !seg.is_empty() {
                    let sub_rel = format!("{} (part {})", f.rel_path, part_idx);
                    let sub_block = render_file_block(&a.info.name, &sub_rel, &f.lang, &seg);
                    let sub_words = count_words(&sub_block);
                    if cur_words + sub_words > budget && !cur_body.is_empty() {
                        flush(&mut chunks, &mut cur_body, &mut cur_words, &mut cur_repos);
                    }
                    cur_body.push_str(&sub_block);
                    cur_words += sub_words;
                    cur_repos.insert(a.info.name.clone());
                }
            }
        }
    }

    flush(&mut chunks, &mut cur_body, &mut cur_words, &mut cur_repos);
    chunks
}

fn build_chunk_documents(
    user: &str,
    include_private: bool,
    archives: &[RepoArchive],
    generated_at: &str,
    max_words: usize,
) -> Result<Vec<RenderedChunkDoc>, String> {
    let built = build_chunks_by_words(archives, max_words);
    let total = built.len();
    let mut docs = Vec::with_capacity(total);
    let archive_scope = if include_private {
        "All Repositories Archive"
    } else {
        "Public Repositories Archive"
    };

    for (i, chunk) in built.into_iter().enumerate() {
        let part_num = i + 1;
        let repo_summary = format_repo_list_bounded(&chunk.repos);
        let header = format!(
            "# {user} {archive_scope} (Part {part_num}/{total})\n\n\
             - **GitHub Account**: `https://github.com/{user}`\n\
             - **Generated At**: {generated_at}\n\
             - **Repositories in Part ({})**: {repo_summary}\n\n",
            chunk.repos.len()
        );
        let mut full_text = String::with_capacity(header.len() + chunk.body.len());
        full_text.push_str(&header);
        full_text.push_str(&chunk.body);
        let total_words = count_words(&full_text);
        if total_words > max_words {
            return Err(format!(
                "internal word cap violation on part {part_num}/{total}: {total_words} > {max_words}"
            ));
        }
        docs.push(RenderedChunkDoc {
            repos: chunk.repos,
            full_text,
            word_count: total_words,
        });
    }
    Ok(docs)
}

fn part_output_path(base: &Path, idx: usize, total: usize) -> PathBuf {
    let width = if total >= 100 { 3 } else { 2 };
    let stem = base
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("archive");
    let ext = base.extension().and_then(|e| e.to_str()).unwrap_or("md");
    let fname = format!("{stem}_part{idx:0width$}.{ext}");
    match base.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.join(fname),
        _ => PathBuf::from(fname),
    }
}

fn write_chunked_markdown(
    cfg: &Config,
    archives: &[RepoArchive],
    generated_at: &str,
    max_words: usize,
) -> Result<Vec<ChunkOutput>, String> {
    let docs = build_chunk_documents(&cfg.user, cfg.include_private, archives, generated_at, max_words)?;
    let total = docs.len();
    let mut outputs = Vec::with_capacity(total);

    for (i, doc) in docs.into_iter().enumerate() {
        let part_num = i + 1;
        let path = part_output_path(&cfg.out_path, part_num, total);
        let display_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("archive.md")
            .to_string();

        let file = create_output_file(&path, cfg.include_private)?;
        let mut out = BufWriter::with_capacity(1024 * 1024, file);
        out.write_all(doc.full_text.as_bytes())
            .and_then(|_| out.flush())
            .map_err(|e| format!("failed to write {}: {e}", path.display()))?;

        let byte_len = fs::metadata(&path).map_err(|e| e.to_string())?.len();
        outputs.push(ChunkOutput {
            path,
            display_name,
            word_count: doc.word_count,
            byte_len,
            repos: doc.repos,
        });
    }
    Ok(outputs)
}

// ---------------------------------------------------------------------------
// UTC ISO-8601 timestamp (std-only)
// ---------------------------------------------------------------------------

fn utc_now_parts() -> (i64, u64, u64, i64, i64, i64) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m, d, hour, min, sec)
}

fn utc_now_rfc3339() -> String {
    let (year, m, d, hour, min, sec) = utc_now_parts();
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

fn utc_today_ymd() -> String {
    let (year, m, d, _, _, _) = utc_now_parts();
    format!("{year:04}-{m:02}-{d:02}")
}

// ---------------------------------------------------------------------------
// Self-contained SHA-256 (FIPS 180-4, std-only)
// ---------------------------------------------------------------------------

struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

impl Sha256 {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c,
                0x1f83d9ab, 0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[4 * i],
                block[4 * i + 1],
                block[4 * i + 2],
                block[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(Self::K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) * 8);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finalize_hex(mut self) -> String {
        let bits = self.total_bits;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..56] {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&bits.to_be_bytes());
        let block = self.buf;
        self.compress(&block);

        let mut hex = String::with_capacity(64);
        for word in self.state {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{word:08x}");
        }
        hex
    }
}

fn sha256_file(path: &Path) -> io::Result<String> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65_536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize_hex())
}

// ---------------------------------------------------------------------------
// Gemini Notebook API client (std-only via curl -K -)
// ---------------------------------------------------------------------------

struct NotebookAuth {
    access_token: String,
    project_id: String,
}

fn resolve_notebook_auth() -> Result<NotebookAuth, String> {
    let access_token = match env::var("NOTEBOOK_ACCESS_TOKEN")
        .ok()
        .filter(|s| !s.trim().is_empty())
    {
        Some(t) => t.trim().to_string(),
        None => {
            let out = Command::new("gcloud")
                .args(["auth", "application-default", "print-access-token"])
                .output()
                .map_err(|e| {
                    format!(
                        "NOTEBOOK_ACCESS_TOKEN is not set and `gcloud` failed: {e}"
                    )
                })?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                return Err(format!(
                    "gcloud auth application-default print-access-token failed: {err}"
                ));
            }
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        }
    };

    let project_id = env::var("NOTEBOOK_PROJECT_ID")
        .ok()
        .or_else(|| env::var("GOOGLE_CLOUD_PROJECT").ok())
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_string())
        .map(Ok)
        .unwrap_or_else(|| {
            let out = Command::new("gcloud")
                .args(["config", "get-value", "project"])
                .output()
                .map_err(|e| {
                    format!("NOTEBOOK_PROJECT_ID is not set and `gcloud` failed: {e}")
                })?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                return Err(format!("gcloud config get-value project failed: {err}"));
            }
            let val = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if val.is_empty() || val == "(unset)" {
                Err("NOTEBOOK_PROJECT_ID is not set and gcloud project is unset".to_string())
            } else {
                Ok(val)
            }
        })?;

    Ok(NotebookAuth {
        access_token,
        project_id,
    })
}

fn normalize_notebook_name(id_or_name: &str) -> String {
    let trimmed = id_or_name.trim().trim_matches('/');
    if trimmed.starts_with("notebooks/") {
        trimmed.to_string()
    } else {
        format!("notebooks/{trimmed}")
    }
}

fn is_retryable_http_status(code: u16) -> bool {
    code == 408 || code == 429 || (500..600).contains(&code)
}

fn notebook_curl_json(
    auth: &NotebookAuth,
    method: &str,
    url: &str,
    body: Option<&str>,
) -> Result<(u16, String), String> {
    let mut cfg_buf = format!(
        "header = {}\nheader = {}\nheader = {}\n",
        curl_config_escape(&format!("Authorization: Bearer {}", auth.access_token)),
        curl_config_escape(&format!("x-goog-user-project: {}", auth.project_id)),
        curl_config_escape("Content-Type: application/json"),
    );
    if let Some(b) = body {
        cfg_buf.push_str(&format!("data-raw = {}\n", curl_config_escape(b)));
    }

    let mut child = Command::new("curl")
        .args([
            "-sS",
            "--http1.1",
            "--connect-timeout",
            "30",
            "--max-time",
            "120",
            "-X",
            method,
            "-w",
            "\n%{http_code}",
            "-K",
            "-",
            url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn curl: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(cfg_buf.as_bytes())
            .map_err(|e| format!("failed to write curl config: {e}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("curl wait failed: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("curl {method} {url} failed: {stderr}"));
    }

    let raw = String::from_utf8_lossy(&output.stdout);
    let (resp_body, code_str) = raw
        .rsplit_once('\n')
        .ok_or_else(|| format!("malformed curl status output for {url}"))?;
    let code = code_str
        .trim()
        .parse::<u16>()
        .map_err(|_| format!("invalid HTTP status code: {code_str}"))?;
    Ok((code, resp_body.to_string()))
}

fn create_notebook(auth: &NotebookAuth, title: &str) -> Result<String, String> {
    let url = format!("{NOTEBOOK_API_ROOT}/notebooks");
    let body = format!("{{\"displayName\":{}}}", json_escape(title));
    let (code, resp) = notebook_curl_json(auth, "POST", &url, Some(&body))?;
    if !(200..300).contains(&code) {
        return Err(format!("CreateNotebook failed (HTTP {code}): {resp}"));
    }
    let mut parser = JsonParser::new(&resp);
    match parser.parse_value()? {
        Json::Object(obj) => {
            let name = json_str(&obj, "name");
            if name.is_empty() {
                Err(format!("CreateNotebook response missing `name`: {resp}"))
            } else {
                Ok(name)
            }
        }
        _ => Err(format!("unexpected CreateNotebook response: {resp}")),
    }
}

fn extract_upload_url(headers: &str) -> Option<String> {
    for line in headers.lines() {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("x-goog-upload-url") {
                let u = v.trim();
                if !u.is_empty() {
                    return Some(u.to_string());
                }
            }
        }
    }
    None
}

fn upload_markdown_source_once(
    auth: &NotebookAuth,
    notebook_name: &str,
    file_path: &Path,
    display_name: &str,
) -> Result<(u16, String), String> {
    let file_len = fs::metadata(file_path)
        .map_err(|e| format!("failed to stat {}: {e}", file_path.display()))?
        .len();
    let start_url = format!("{NOTEBOOK_UPLOAD_ROOT}/{notebook_name}/sources:upload");
    let meta_body = format!(
        "{{\"source\":{{\"displayName\":{}}}}}",
        json_escape(display_name)
    );

    let cfg_buf = format!(
        "header = {}\n\
         header = {}\n\
         header = {}\n\
         header = {}\n\
         header = {}\n\
         header = {}\n\
         header = {}\n\
         data-raw = {}\n",
        curl_config_escape(&format!("Authorization: Bearer {}", auth.access_token)),
        curl_config_escape(&format!("x-goog-user-project: {}", auth.project_id)),
        curl_config_escape("X-Goog-Upload-Protocol: resumable"),
        curl_config_escape("X-Goog-Upload-Command: start"),
        curl_config_escape(&format!("X-Goog-Upload-Header-Content-Length: {file_len}")),
        curl_config_escape("X-Goog-Upload-Header-Content-Type: text/markdown"),
        curl_config_escape("Content-Type: application/json"),
        curl_config_escape(&meta_body),
    );

    let mut child = Command::new("curl")
        .args([
            "-sS",
            "--http1.1",
            "--connect-timeout",
            "30",
            "--max-time",
            "120",
            "-D",
            "-",
            "-X",
            "POST",
            "-w",
            "\n%{http_code}",
            "-K",
            "-",
            &start_url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn curl (resumable start): {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(cfg_buf.as_bytes())
            .map_err(|e| format!("failed to write curl config: {e}"))?;
    }
    let start_out = child
        .wait_with_output()
        .map_err(|e| format!("curl wait failed: {e}"))?;
    if !start_out.status.success() {
        let stderr = String::from_utf8_lossy(&start_out.stderr);
        return Err(format!("UploadSource start failed: {stderr}"));
    }

    let raw_start = String::from_utf8_lossy(&start_out.stdout);
    let (headers_and_body, code_str) = raw_start
        .rsplit_once('\n')
        .ok_or("malformed curl output on resumable start")?;
    let start_code = code_str
        .trim()
        .parse::<u16>()
        .map_err(|_| format!("invalid HTTP status on start: {code_str}"))?;
    if !(200..300).contains(&start_code) {
        return Ok((start_code, headers_and_body.to_string()));
    }

    let upload_url = extract_upload_url(headers_and_body)
        .ok_or_else(|| format!("missing X-Goog-Upload-URL header: {headers_and_body}"))?;

    // Step 2: send file bytes directly to upload_url (no Authorization header per spec)
    let upload_arg = format!("@{}", file_path.display());
    let put_out = Command::new("curl")
        .args([
            "-sS",
            "--http1.1",
            "--connect-timeout",
            "30",
            "--max-time",
            "300",
            "-X",
            "POST",
            "-H",
            "X-Goog-Upload-Command: upload, finalize",
            "-H",
            "X-Goog-Upload-Offset: 0",
            "--data-binary",
            &upload_arg,
            "-w",
            "\n%{http_code}",
            &upload_url,
        ])
        .output()
        .map_err(|e| format!("failed to spawn curl (resumable finalize): {e}"))?;
    if !put_out.status.success() {
        let stderr = String::from_utf8_lossy(&put_out.stderr);
        return Err(format!("UploadSource finalize failed: {stderr}"));
    }

    let raw_put = String::from_utf8_lossy(&put_out.stdout);
    let (resp_body, put_code_str) = raw_put
        .rsplit_once('\n')
        .ok_or("malformed curl output on resumable finalize")?;
    let put_code = put_code_str
        .trim()
        .parse::<u16>()
        .map_err(|_| format!("invalid HTTP status on finalize: {put_code_str}"))?;
    Ok((put_code, resp_body.to_string()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ListedSource {
    name: String,
    display_name: String,
    state: String,
}

fn url_query_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

const MAX_ERROR_BODY_BYTES: usize = 512;

fn truncate_error_body(resp: &str, max_bytes: usize) -> String {
    if resp.len() <= max_bytes {
        return resp.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !resp.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...(truncated, {} bytes total)", &resp[..end], resp.len())
}

fn is_valid_source_name_for_notebook(notebook_name: &str, source_name: &str) -> bool {
    let prefix = format!("{notebook_name}/sources/");
    let Some(suffix) = source_name.strip_prefix(&prefix) else {
        return false;
    };
    if suffix.is_empty() || suffix.contains('/') || suffix.contains("..") {
        return false;
    }
    suffix
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn should_prune_duplicates(is_new_notebook: bool, retried_display_names: &BTreeSet<String>) -> bool {
    is_new_notebook && !retried_display_names.is_empty()
}

fn parse_sources_list_response(resp: &str) -> Result<(Vec<ListedSource>, Option<String>), String> {
    let mut parser = JsonParser::new(resp);
    let obj = match parser.parse_value()? {
        Json::Object(obj) => obj,
        _ => {
            return Err(format!(
                "unexpected ListSources response: {}",
                truncate_error_body(resp, MAX_ERROR_BODY_BYTES)
            ))
        }
    };
    let mut sources = Vec::new();
    if let Some(Json::Array(arr)) = obj.get("sources") {
        for item in arr {
            if let Json::Object(src_obj) = item {
                let name = json_str(src_obj, "name");
                if !name.is_empty() {
                    sources.push(ListedSource {
                        name,
                        display_name: json_str(src_obj, "displayName"),
                        state: json_str(src_obj, "state"),
                    });
                }
            }
        }
    }
    let next_token = json_str(&obj, "nextPageToken");
    let next_page_token = if next_token.is_empty() {
        None
    } else {
        Some(next_token)
    };
    Ok((sources, next_page_token))
}

fn find_duplicate_sources_to_prune(
    listed: &[ListedSource],
    keep_names: &BTreeSet<String>,
    retried_display_names: &BTreeSet<String>,
) -> Vec<ListedSource> {
    listed
        .iter()
        .filter(|src| {
            !src.name.is_empty()
                && !keep_names.contains(&src.name)
                && retried_display_names.contains(&src.display_name)
        })
        .cloned()
        .collect()
}

fn list_notebook_sources(
    auth: &NotebookAuth,
    notebook_name: &str,
) -> Result<Vec<ListedSource>, String> {
    const MAX_PAGES: usize = 50;
    let mut all_sources = Vec::new();
    let mut page_token: Option<String> = None;
    let mut seen_tokens: BTreeSet<String> = BTreeSet::new();

    for _ in 0..MAX_PAGES {
        let mut url = format!("{NOTEBOOK_API_ROOT}/{notebook_name}/sources?pageSize=100");
        if let Some(ref token) = page_token {
            url.push_str("&pageToken=");
            url.push_str(&url_query_encode(token));
        }
        let (code, resp) = notebook_curl_json(auth, "GET", &url, None)?;
        if !(200..300).contains(&code) {
            return Err(format!(
                "ListSources failed for {notebook_name} (HTTP {code}): {}",
                truncate_error_body(&resp, MAX_ERROR_BODY_BYTES)
            ));
        }
        let (page_sources, next_token) = parse_sources_list_response(&resp)?;
        all_sources.extend(page_sources);
        match next_token {
            Some(tok) if seen_tokens.insert(tok.clone()) => page_token = Some(tok),
            Some(_) => {
                eprintln!(
                    "  [prune warn] ListSources returned a repeated nextPageToken for {notebook_name}; stopping pagination."
                );
                return Ok(all_sources);
            }
            None => return Ok(all_sources),
        }
    }
    Err(format!(
        "ListSources exceeded {MAX_PAGES} pages for {notebook_name}"
    ))
}

fn delete_notebook_source(
    auth: &NotebookAuth,
    notebook_name: &str,
    source_name: &str,
) -> Result<(), String> {
    if !is_valid_source_name_for_notebook(notebook_name, source_name) {
        return Err(format!(
            "refusing to delete unexpected source name `{source_name}` for {notebook_name}"
        ));
    }
    let url = format!("{NOTEBOOK_API_ROOT}/{source_name}");
    let (code, resp) = notebook_curl_json(auth, "DELETE", &url, None)?;
    if !(200..300).contains(&code) {
        return Err(format!(
            "DeleteSource failed for {source_name} (HTTP {code}): {}",
            truncate_error_body(&resp, MAX_ERROR_BODY_BYTES)
        ));
    }
    Ok(())
}

fn prune_duplicate_sources(
    auth: &NotebookAuth,
    notebook_name: &str,
    uploaded: &[(String, String)],
    retried_display_names: &BTreeSet<String>,
) {
    let listed = match list_notebook_sources(auth, notebook_name) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("  [prune warn] failed to list sources for {notebook_name}: {err}");
            return;
        }
    };
    let keep_names: BTreeSet<String> = uploaded.iter().map(|(n, _)| n.clone()).collect();
    let duplicates = find_duplicate_sources_to_prune(&listed, &keep_names, retried_display_names);
    if duplicates.is_empty() {
        eprintln!("  [prune] no duplicate/orphan sources found.");
        return;
    }
    let mut deleted = 0usize;
    for dup in &duplicates {
        eprintln!(
            "  [prune] deleting duplicate/orphan source {} ({}, state={})...",
            dup.name, dup.display_name, dup.state
        );
        match delete_notebook_source(auth, notebook_name, &dup.name) {
            Ok(()) => deleted += 1,
            Err(err) => eprintln!("  [prune warn] failed to delete {}: {err}", dup.name),
        }
    }
    eprintln!(
        "  [prune] deleted {deleted}/{} duplicate/orphan source(s).",
        duplicates.len()
    );
}

fn upload_markdown_source(
    auth: &NotebookAuth,
    notebook_name: &str,
    file_path: &Path,
    display_name: &str,
) -> Result<(String, bool), String> {
    let mut delay_secs = 4u64;
    let mut had_retry = false;
    const MAX_ATTEMPTS: usize = 4;
    for attempt in 1..=MAX_ATTEMPTS {
        let (code, resp) =
            match upload_markdown_source_once(auth, notebook_name, file_path, display_name) {
                Ok(res) => res,
                Err(err) if attempt < MAX_ATTEMPTS => {
                    had_retry = true;
                    eprintln!(
                        "  [retry {attempt}/{MAX_ATTEMPTS}] {display_name} transport error ({err}); retrying in {delay_secs}s..."
                    );
                    thread::sleep(Duration::from_secs(delay_secs));
                    delay_secs *= 2;
                    continue;
                }
                Err(err) => return Err(err),
            };
        if (200..300).contains(&code) {
            let mut parser = JsonParser::new(&resp);
            if let Json::Object(obj) = parser.parse_value()? {
                if let Some(Json::Object(src_obj)) = obj.get("source") {
                    let name = json_str(src_obj, "name");
                    if !name.is_empty() {
                        return Ok((name, had_retry));
                    }
                }
                let name = json_str(&obj, "name");
                if !name.is_empty() {
                    return Ok((name, had_retry));
                }
            }
            return Err(format!("UploadSource response missing source name: {resp}"));
        }
        if is_retryable_http_status(code) && attempt < MAX_ATTEMPTS {
            had_retry = true;
            eprintln!(
                "  [retry {attempt}/{MAX_ATTEMPTS}] {display_name} returned HTTP {code}; retrying in {delay_secs}s..."
            );
            thread::sleep(Duration::from_secs(delay_secs));
            delay_secs *= 2;
            continue;
        }
        return Err(format!(
            "UploadSource failed for {display_name} (HTTP {code}): {resp}"
        ));
    }
    Err(format!("UploadSource exhausted retries for {display_name}"))
}

fn wait_for_sources_active(
    auth: &NotebookAuth,
    sources: &[(String, String)],
    timeout_secs: u64,
) -> Result<(), String> {
    let started = Instant::now();
    let deadline = started + Duration::from_secs(timeout_secs);
    let total = sources.len();
    let mut pending: Vec<(String, String)> = sources.to_vec();
    let mut failed: Vec<String> = Vec::new();
    let mut delay = Duration::from_secs(2);

    while !pending.is_empty() {
        if Instant::now() >= deadline {
            let names: Vec<&str> = pending.iter().map(|(_, d)| d.as_str()).collect();
            return Err(format!(
                "timed out waiting for sources to become ACTIVE: {}",
                names.join(", ")
            ));
        }

        let mut next_pending = Vec::new();
        for (src_name, display_name) in pending {
            let url = format!("{NOTEBOOK_API_ROOT}/{src_name}");
            let (code, resp) = match notebook_curl_json(auth, "GET", &url, None) {
                Ok(res) => res,
                Err(err) => {
                    eprintln!("  [poll retry] GetSource transient error for {display_name}: {err}");
                    next_pending.push((src_name, display_name));
                    continue;
                }
            };
            if is_retryable_http_status(code) {
                eprintln!("  [poll retry] GetSource HTTP {code} for {display_name}; will retry");
                next_pending.push((src_name, display_name));
                continue;
            }
            if !(200..300).contains(&code) {
                return Err(format!(
                    "GetSource failed for {display_name} (HTTP {code}): {resp}"
                ));
            }
            let mut parser = JsonParser::new(&resp);
            let state = match parser.parse_value()? {
                Json::Object(obj) => {
                    let st = json_str(&obj, "state");
                    if st == "FAILED" {
                        let err_msg = match obj.get("error") {
                            Some(Json::Object(eobj)) => json_str(eobj, "message"),
                            _ => String::new(),
                        };
                        failed.push(format!("{display_name}: {err_msg}"));
                    }
                    st
                }
                _ => String::new(),
            };
            if state != "ACTIVE" && state != "FAILED" {
                next_pending.push((src_name, display_name));
            }
        }
        pending = next_pending;
        let active_count = total.saturating_sub(pending.len() + failed.len());
        eprintln!(
            "  [active {active_count}/{total}] pending: {}, failed: {} (elapsed {:.0}s/{timeout_secs}s)",
            pending.len(),
            failed.len(),
            started.elapsed().as_secs_f64()
        );
        if !pending.is_empty() {
            thread::sleep(delay);
            delay = (delay * 3 / 2).min(Duration::from_secs(10));
        }
    }

    if !failed.is_empty() {
        return Err(format!(
            "one or more Gemini Notebook sources failed ingestion: {}",
            failed.join("; ")
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Compression helper
// ---------------------------------------------------------------------------

fn compress_paths(
    base_out: &Path,
    files: &[PathBuf],
    mode: CompressMode,
) -> Result<Option<PathBuf>, String> {
    match mode {
        CompressMode::None => Ok(None),
        CompressMode::Zip => {
            let zip_path = PathBuf::from(format!("{}.zip", base_out.display()));
            if zip_path.exists() {
                let _ = fs::remove_file(&zip_path);
            }
            let mut cmd = Command::new("zip");
            cmd.args(["-9", "-q", "-j"]).arg(&zip_path);
            for f in files {
                cmd.arg(f);
            }
            let status = cmd
                .status()
                .map_err(|e| format!("failed to run `zip` (install `zip` package): {e}"))?;
            if !status.success() {
                return Err(format!("`zip` exited with status {status}"));
            }
            Ok(Some(zip_path))
        }
        CompressMode::Xz => {
            if files.len() != 1 {
                return Err("--compress xz supports single-file output; use --zip with --max-words".to_string());
            }
            let xz_path = PathBuf::from(format!("{}.xz", files[0].display()));
            let status = Command::new("xz")
                .args(["-k", "-f", "-6"])
                .arg(&files[0])
                .status()
                .map_err(|e| format!("failed to run `xz`: {e}"))?;
            if !status.success() {
                return Err(format!("`xz` exited with status {status}"));
            }
            Ok(Some(xz_path))
        }
        CompressMode::Gz => {
            if files.len() != 1 {
                return Err("--compress gz supports single-file output; use --zip with --max-words".to_string());
            }
            let gz_path = PathBuf::from(format!("{}.gz", files[0].display()));
            let status = Command::new("gzip")
                .args(["-k", "-f", "-9"])
                .arg(&files[0])
                .status()
                .map_err(|e| format!("failed to run `gzip`: {e}"))?;
            if !status.success() {
                return Err(format!("`gzip` exited with status {status}"));
            }
            Ok(Some(gz_path))
        }
    }
}

// ---------------------------------------------------------------------------
// Main pipeline
// ---------------------------------------------------------------------------

fn ensure_private_dir_0700(dir: &Path) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(dir) {
        if meta.file_type().is_symlink() {
            return Err(format!(
                "refusing to use symlink as private cache dir: {}",
                dir.display()
            ));
        }
        if !meta.is_dir() {
            return Err(format!(
                "private cache path exists and is not a directory: {}",
                dir.display()
            ));
        }
    } else {
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            if let Some(parent) = dir.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent).map_err(|e| {
                        format!("failed to create parent dir {}: {e}", parent.display())
                    })?;
                }
            }
            fs::DirBuilder::new()
                .mode(0o700)
                .create(dir)
                .map_err(|e| format!("failed to create private cache dir {}: {e}", dir.display()))?;
        }
        #[cfg(not(unix))]
        {
            fs::create_dir_all(dir)
                .map_err(|e| format!("failed to create cache dir {}: {e}", dir.display()))?;
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|e| {
            format!(
                "failed to enforce 0700 permissions on private cache dir {}: {e}",
                dir.display()
            )
        })?;
    }
    Ok(())
}

fn create_output_file(path: &Path, private: bool) -> Result<File, String> {
    if !private {
        return File::create(path).map_err(|e| format!("failed to create {}: {e}", path.display()));
    }
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts
        .open(path)
        .map_err(|e| format!("failed to create {}: {e}", path.display()))?;
    // Also tighten permissions if an existing file was truncated in place.
    set_private_file_0600(path)?;
    Ok(file)
}

fn set_private_file_0600(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(|e| {
            format!(
                "failed to enforce 0600 permissions on private output {}: {e}",
                path.display()
            )
        })?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let cfg = parse_args()?;
    if cfg.include_private {
        ensure_private_dir_0700(&cfg.cache_dir)?;
    } else {
        fs::create_dir_all(&cfg.cache_dir)
            .map_err(|e| format!("failed to create cache dir {}: {e}", cfg.cache_dir.display()))?;
    }
    if let Some(parent) = cfg.out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create output dir {}: {e}", parent.display()))?;
        }
    }

    let scope_label = if cfg.include_private {
        "all (public + private)"
    } else {
        "public"
    };
    eprintln!("Fetching {scope_label} repositories for {}...", cfg.user);
    let repos = fetch_repos(&cfg)?;
    eprintln!(
        "Found {} repositories. Syncing with {} workers into {}...",
        repos.len(),
        cfg.jobs,
        cfg.cache_dir.display()
    );

    let next_idx = AtomicUsize::new(0);
    let synced_count = AtomicUsize::new(0);
    let sync_started = Instant::now();
    let total_repos = repos.len();
    let results: Mutex<Vec<(usize, RepoArchive)>> = Mutex::new(Vec::with_capacity(total_repos));

    thread::scope(|s| {
        let worker_count = cfg.jobs.min(total_repos.max(1));
        for _ in 0..worker_count {
            s.spawn(|| loop {
                let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                if idx >= total_repos {
                    break;
                }
                let repo = &repos[idx];
                let repo_started = Instant::now();
                let archive = match sync_repo(
                    repo,
                    &cfg.cache_dir,
                    &cfg.user_agent,
                    cfg.github_token.as_deref(),
                ) {
                    Ok(repo_dir) => collect_repo_archive(repo, &repo_dir, cfg.exclude_locks, cfg.max_file_bytes),
                    Err(err) => {
                        let done = synced_count.fetch_add(1, Ordering::Relaxed) + 1;
                        eprintln!(
                            "  [sync {done}/{total_repos}] [FAILED] {} ({:.1}s): {}",
                            repo.name,
                            repo_started.elapsed().as_secs_f64(),
                            err
                        );
                        RepoArchive {
                            info: repo.clone(),
                            status: Err(err),
                            files: Vec::new(),
                            skipped: 0,
                            total_bytes: 0,
                        }
                    }
                };
                if archive.status.is_ok() {
                    let done = synced_count.fetch_add(1, Ordering::Relaxed) + 1;
                    eprintln!(
                        "  [sync {done}/{total_repos}] {} ({} files, {:.1}s)",
                        repo.name,
                        archive.files.len(),
                        repo_started.elapsed().as_secs_f64()
                    );
                }
                results.lock().unwrap().push((idx, archive));
            });
        }
    });
    eprintln!(
        "Synced {total_repos} repositories in {:.1}s.",
        sync_started.elapsed().as_secs_f64()
    );

    let mut archives = results.into_inner().unwrap();
    archives.sort_by_key(|(idx, _)| *idx);
    let archives: Vec<RepoArchive> = archives.into_iter().map(|(_, a)| a).collect();

    check_archive_complete(&archives)?;
    let failed_count = archives.iter().filter(|a| a.status.is_err()).count();
    let total_files: usize = archives.iter().map(|a| a.files.len()).sum();
    let total_skipped: usize = archives.iter().map(|a| a.skipped).sum();
    let total_raw_bytes: usize = archives.iter().map(|a| a.total_bytes).sum();
    let generated_at = utc_now_rfc3339();

    let produced_files: Vec<(PathBuf, String)>;

    if let Some(max_words) = cfg.max_words {
        let chunks = write_chunked_markdown(&cfg, &archives, &generated_at, max_words)?;
        println!(
            "Summary:    {} repos ({} failed), {} text files, {} skipped, {} chunk(s) (<= {} words/part)",
            archives.len(),
            failed_count,
            total_files,
            total_skipped,
            chunks.len(),
            max_words
        );
        for c in &chunks {
            println!(
                "Chunk:      {} ({} words, {:.2} MiB, {} repos)",
                c.path.display(),
                c.word_count,
                c.byte_len as f64 / (1024.0 * 1024.0),
                c.repos.len()
            );
        }
        produced_files = chunks
            .into_iter()
            .map(|c| (c.path, c.display_name))
            .collect();
    } else {
        let file = create_output_file(&cfg.out_path, cfg.include_private)?;
        let mut out = BufWriter::with_capacity(1024 * 1024, file);

        let title_scope = if cfg.include_private {
            "All Repositories"
        } else {
            "All Public Repositories"
        };
        let count_label = if cfg.include_private {
            "Repositories"
        } else {
            "Public Repositories"
        };
        writeln!(
            out,
            "# {} {title_scope} — Combined Text Archive\n",
            cfg.user
        )
        .and_then(|_| {
            writeln!(out, "- **GitHub Account**: `https://github.com/{}`", cfg.user)?;
            writeln!(out, "- **Generated At**: {generated_at}")?;
            writeln!(
                out,
                "- **{count_label}**: {} (Failed: {failed_count})",
                archives.len()
            )?;
            writeln!(out, "- **Total Text Files**: {total_files}")?;
            writeln!(out, "- **Skipped Non-Text / Excluded Files**: {total_skipped}")?;
            writeln!(
                out,
                "- **Total Raw Text Size**: {:.2} MiB ({total_raw_bytes} bytes)\n",
                total_raw_bytes as f64 / (1024.0 * 1024.0)
            )?;
            writeln!(out, "## Repository Index\n")?;
            writeln!(
                out,
                "| Repository | Branch | Fork | Text Files | Skipped | Text Size (KiB) | Description |"
            )?;
            writeln!(out, "| :--- | :--- | :--- | ---: | ---: | ---: | :--- |")?;
            for a in &archives {
                let desc = a
                    .info
                    .description
                    .replace('|', "\\|")
                    .replace(['\r', '\n'], " ");
                let fork_str = if a.info.fork { "Yes" } else { "No" };
                writeln!(
                    out,
                    "| `{}` | `{}` | {} | {} | {} | {:.1} | {} |",
                    a.info.name,
                    a.info.default_branch,
                    fork_str,
                    a.files.len(),
                    a.skipped,
                    a.total_bytes as f64 / 1024.0,
                    desc.trim()
                )?;
            }
            writeln!(out)?;

            for a in &archives {
                writeln!(out, "## Repository: {}\n", a.info.name)?;
                writeln!(out, "- **URL**: {}", a.info.html_url)?;
                writeln!(out, "- **Default Branch**: `{}`", a.info.default_branch)?;
                writeln!(
                    out,
                    "- **Fork**: {}",
                    if a.info.fork { "Yes" } else { "No" }
                )?;
                if !a.info.description.is_empty() {
                    writeln!(out, "- **Description**: {}", a.info.description)?;
                }
                writeln!(
                    out,
                    "- **Text Files Included**: {} (Skipped: {})\n",
                    a.files.len(),
                    a.skipped
                )?;

                for f in &a.files {
                    let block =
                        render_file_block(&a.info.name, &f.rel_path, &f.lang, &f.content);
                    out.write_all(block.as_bytes())?;
                }
            }
            out.flush()
        })
        .map_err(|e| format!("failed to write Markdown: {e}"))?;

        let md_size = fs::metadata(&cfg.out_path)
            .map_err(|e| e.to_string())?
            .len();
        let md_sha = sha256_file(&cfg.out_path).map_err(|e| e.to_string())?;

        println!("Output MD:  {}", cfg.out_path.display());
        println!(
            "MD Size:    {:.2} MiB ({md_size} bytes)",
            md_size as f64 / (1024.0 * 1024.0)
        );
        println!("MD SHA-256: {md_sha}");
        println!(
            "Summary:    {} repos ({} failed), {} text files, {} skipped",
            archives.len(),
            failed_count,
            total_files,
            total_skipped
        );

        let display_name = cfg
            .out_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("archive.md")
            .to_string();
        produced_files = vec![(cfg.out_path.clone(), display_name)];
    }

    let paths_only: Vec<PathBuf> = produced_files.iter().map(|(p, _)| p.clone()).collect();
    if let Some(comp_path) = compress_paths(&cfg.out_path, &paths_only, cfg.compress)? {
        if cfg.include_private {
            set_private_file_0600(&comp_path)?;
        }
        let comp_size = fs::metadata(&comp_path).map_err(|e| e.to_string())?.len();
        println!("Compressed: {}", comp_path.display());
        println!(
            "Comp Size:  {:.2} MiB ({comp_size} bytes)",
            comp_size as f64 / (1024.0 * 1024.0)
        );
    }

    if cfg.upload_notebook {
        let auth = resolve_notebook_auth()?;
        let is_new_notebook = cfg.notebook_id.is_none();
        let notebook_name = match cfg.notebook_id {
            Some(ref id) => normalize_notebook_name(id),
            None => {
                let title = cfg.notebook_title.clone().unwrap_or_else(|| {
                    let kind = if cfg.include_private {
                        "All Repos"
                    } else {
                        "Public Repos"
                    };
                    format!("{} {kind} {}", cfg.user, utc_today_ymd())
                });
                eprintln!("Creating Gemini Notebook \"{title}\"...");
                create_notebook(&auth, &title)?
            }
        };
        println!("Notebook:   {notebook_name}");

        let total_chunks = produced_files.len();
        let throttle = total_chunks >= 18;
        let upload_started = Instant::now();
        let mut uploaded: Vec<(String, String)> = Vec::with_capacity(total_chunks);
        let mut retried_display_names: BTreeSet<String> = BTreeSet::new();
        for (idx, (path, display_name)) in produced_files.iter().enumerate() {
            if idx > 0 && throttle {
                thread::sleep(Duration::from_millis(3_200));
            }
            let size_mib = fs::metadata(path).map(|m| m.len()).unwrap_or(0) as f64 / (1024.0 * 1024.0);
            let chunk_started = Instant::now();
            eprintln!(
                "Uploading [{}/{total_chunks}] {} ({size_mib:.2} MiB)...",
                idx + 1,
                display_name
            );
            let (src_name, chunk_retried) =
                upload_markdown_source(&auth, &notebook_name, path, display_name)?;
            if chunk_retried {
                retried_display_names.insert(display_name.clone());
            }
            let pct = ((idx + 1) as f64 / total_chunks.max(1) as f64) * 100.0;
            eprintln!(
                "  [uploaded {}/{total_chunks} ({pct:.0}%)] {} ({:.1}s, total {:.1}s)",
                idx + 1,
                display_name,
                chunk_started.elapsed().as_secs_f64(),
                upload_started.elapsed().as_secs_f64()
            );
            uploaded.push((src_name, display_name.clone()));
        }

        if should_prune_duplicates(is_new_notebook, &retried_display_names) {
            eprintln!(
                "Retry occurred for {} chunk(s) in new notebook; checking for duplicate/orphan sources...",
                retried_display_names.len()
            );
            prune_duplicate_sources(&auth, &notebook_name, &uploaded, &retried_display_names);
        } else if !retried_display_names.is_empty() {
            eprintln!(
                "  [prune skip] retry occurred on existing notebook {notebook_name}; skipping automatic deletion to preserve existing sources."
            );
        }

        if cfg.wait_active {
            eprintln!("Waiting for {} source(s) to become ACTIVE...", uploaded.len());
            wait_for_sources_active(&auth, &uploaded, 300)?;
        }

        let short_id = notebook_name
            .strip_prefix("notebooks/")
            .unwrap_or(&notebook_name);
        println!("Notebook URL: https://notebook.google.com/notebook/{short_id}");
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_repo(name: &str) -> RepoInfo {
        RepoInfo {
            name: name.to_string(),
            clone_url: format!("https://github.com/example/{name}.git"),
            html_url: format!("https://github.com/example/{name}"),
            default_branch: "main".to_string(),
            description: String::new(),
            fork: false,
            private: false,
        }
    }

    #[test]
    fn json_valid_surrogate_pair() {
        let mut p = JsonParser::new(r#""\uD83D\uDE00""#);
        match p.parse_value() {
            Ok(Json::Str(s)) => assert_eq!(s, "😀"),
            other => panic!("expected Ok(Json::Str), got {other:?}"),
        }
    }

    #[test]
    fn json_rejects_invalid_low_surrogate() {
        let mut p = JsonParser::new(r#""\uD83D\u0041""#);
        assert!(p.parse_value().is_err());
    }

    #[test]
    fn json_rejects_lone_surrogates() {
        let mut high_only = JsonParser::new(r#""\uD83D""#);
        assert!(high_only.parse_value().is_err());

        let mut low_only = JsonParser::new(r#""\uDC00""#);
        assert!(low_only.parse_value().is_err());
    }

    #[test]
    fn fail_closed_on_partial_repo_failure() {
        let ok_archive = RepoArchive {
            info: sample_repo("ok-repo"),
            status: Ok(()),
            files: Vec::new(),
            skipped: 0,
            total_bytes: 0,
        };
        assert!(check_archive_complete(std::slice::from_ref(&ok_archive)).is_ok());

        let failed_archive = RepoArchive {
            info: sample_repo("broken-repo"),
            status: Err("clone failed".to_string()),
            files: Vec::new(),
            skipped: 0,
            total_bytes: 0,
        };
        let err = check_archive_complete(&[ok_archive, failed_archive]).unwrap_err();
        assert!(err.contains("1 of 2"));
        assert!(err.contains("broken-repo"));
    }

    #[test]
    fn collect_repo_archive_resets_stats_on_error() {
        let missing = env::temp_dir().join("export-public-repos-md-nonexistent-dir-test");
        let _ = fs::remove_dir_all(&missing);
        let archive = collect_repo_archive(&sample_repo("missing"), &missing, false, None);
        assert!(archive.status.is_err());
        assert!(archive.files.is_empty());
        assert_eq!(archive.skipped, 0);
        assert_eq!(archive.total_bytes, 0);
    }

    #[test]
    fn sha256_known_vectors() {
        let empty = Sha256::new().finalize_hex();
        assert_eq!(
            empty,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        let mut h = Sha256::new();
        h.update(b"abc");
        assert_eq!(
            h.finalize_hex(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn chunk_split_respects_word_budget_and_splits_oversized_file() {
        let mut big_lines = String::new();
        for i in 0..300 {
            big_lines.push_str(&format!("line{i} alpha beta gamma delta epsilon\n"));
        }
        let archives = vec![
            RepoArchive {
                info: sample_repo("repo-a"),
                status: Ok(()),
                files: vec![TextFileEntry {
                    rel_path: "big.txt".to_string(),
                    lang: "text".to_string(),
                    content: big_lines,
                }],
                skipped: 0,
                total_bytes: 0,
            },
            RepoArchive {
                info: sample_repo("repo-b"),
                status: Ok(()),
                files: vec![TextFileEntry {
                    rel_path: "small.rs".to_string(),
                    lang: "rust".to_string(),
                    content: "fn main() { println!(\"hi\"); }\n".to_string(),
                }],
                skipped: 0,
                total_bytes: 0,
            },
        ];
        let docs = build_chunk_documents("example", false, &archives, "2026-12-23T00:00:00Z", 1_000)
            .expect("chunk documents should fit within cap");
        assert!(docs.len() >= 2);
        for d in &docs {
            assert!(
                d.word_count <= 1_000,
                "chunk exceeded cap including header: {} words",
                d.word_count
            );
        }
        let combined: String = docs.iter().map(|d| d.full_text.as_str()).collect();
        assert!(combined.contains("repo-a/big.txt (part 1)"));
        assert!(combined.contains("repo-b/small.rs"));
    }

    #[test]
    fn chunk_split_enforces_cap_on_long_single_line() {
        let long_line = (0..1_500)
            .map(|i| format!("tok{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        let archives = vec![RepoArchive {
            info: sample_repo("repo-longline"),
            status: Ok(()),
            files: vec![TextFileEntry {
                rel_path: "minified.js".to_string(),
                lang: "javascript".to_string(),
                content: long_line,
            }],
            skipped: 0,
            total_bytes: 0,
        }];
        let docs = build_chunk_documents("example", false, &archives, "2026-12-23T00:00:00Z", 1_000)
            .expect("long single line should split within cap");
        assert!(docs.len() >= 2);
        for d in &docs {
            assert!(
                d.word_count <= 1_000,
                "long-line chunk exceeded cap: {} words",
                d.word_count
            );
        }
    }

    #[test]
    fn chunk_split_bounds_header_for_many_small_repos() {
        let archives: Vec<RepoArchive> = (0..500)
            .map(|i| RepoArchive {
                info: sample_repo(&format!("mini-repo-{i:04}")),
                status: Ok(()),
                files: vec![TextFileEntry {
                    rel_path: "README.md".to_string(),
                    lang: "markdown".to_string(),
                    content: "hello world test\n".to_string(),
                }],
                skipped: 0,
                total_bytes: 0,
            })
            .collect();
        let docs = build_chunk_documents("example", false, &archives, "2026-12-23T00:00:00Z", 1_000)
            .expect("many small repos should stay within cap");
        assert!(!docs.is_empty());
        let mut saw_bounded = false;
        for d in &docs {
            assert!(
                d.word_count <= 1_000,
                "many-repos chunk exceeded cap: {} words",
                d.word_count
            );
            if d.full_text.contains(" more)") {
                saw_bounded = true;
            }
        }
        assert!(saw_bounded, "expected bounded repo list marker in header");
    }

    #[test]
    fn extract_upload_url_is_case_insensitive() {
        let headers = "HTTP/2 200\r\nX-Goog-Upload-Status: active\r\nx-goog-upload-url: https://notebook.googleapis.com/upload/v1/abc?id=1\r\n\r\n";
        assert_eq!(
            extract_upload_url(headers).as_deref(),
            Some("https://notebook.googleapis.com/upload/v1/abc?id=1")
        );
    }

    #[test]
    fn normalize_notebook_name_handles_both_forms() {
        assert_eq!(normalize_notebook_name("abc-123"), "notebooks/abc-123");
        assert_eq!(
            normalize_notebook_name("notebooks/abc-123/"),
            "notebooks/abc-123"
        );
    }

    #[test]
    fn json_escape_handles_special_chars() {
        assert_eq!(json_escape("a\"b\\c\nd"), "\"a\\\"b\\\\c\\nd\"");
    }

    #[test]
    fn base64_encode_rfc4648_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn git_extraheader_value_uses_basic_x_access_token() {
        assert_eq!(
            git_extraheader_value("abc"),
            "AUTHORIZATION: basic eC1hY2Nlc3MtdG9rZW46YWJj"
        );
    }

    #[test]
    fn default_cache_dir_isolates_private_from_public() {
        let pub_dir = default_cache_dir("example", false);
        let all_dir = default_cache_dir("example", true);
        assert_ne!(pub_dir, all_dir);
        assert_eq!(all_dir.file_name().and_then(|n| n.to_str()), Some("example-all"));
    }

    #[test]
    fn repo_owned_by_matches_case_insensitively() {
        let mut owner = BTreeMap::new();
        owner.insert("login".to_string(), Json::Str("ExampleUser".to_string()));
        let mut repo = BTreeMap::new();
        repo.insert("owner".to_string(), Json::Object(owner));
        assert!(repo_owned_by(&repo, "exampleuser"));
        assert!(!repo_owned_by(&repo, "otheruser"));
        assert!(!repo_owned_by(&BTreeMap::new(), "exampleuser"));
    }

    #[test]
    fn chunk_header_reflects_private_mode() {
        let mut info = sample_repo("secret-repo");
        info.private = true;
        let archives = vec![RepoArchive {
            info,
            status: Ok(()),
            files: vec![TextFileEntry {
                rel_path: "README.md".to_string(),
                lang: "markdown".to_string(),
                content: "private content\n".to_string(),
            }],
            skipped: 0,
            total_bytes: 0,
        }];
        let docs = build_chunk_documents("example", true, &archives, "2026-12-23T00:00:00Z", 1_000)
            .expect("private chunk should render");
        assert_eq!(docs.len(), 1);
        assert!(docs[0].full_text.contains("# example All Repositories Archive"));
        assert!(!docs[0].full_text.contains("Public Repositories Archive"));
        assert!(docs[0].full_text.contains("- **Visibility**: Private"));
    }

    #[test]
    fn is_repo_excluded_matches_case_insensitively() {
        let mut excluded = BTreeSet::new();
        excluded.insert("big-logs".to_string());
        assert!(is_repo_excluded("Big-Logs", &excluded));
        assert!(!is_repo_excluded("small-app", &excluded));
    }

    #[test]
    fn collect_repo_archive_skips_files_over_max_file_bytes() {
        let dir = env::temp_dir().join(format!("export-max-bytes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        fs::write(dir.join("small.txt"), "hello").expect("write small");
        fs::write(dir.join("large.txt"), "a".repeat(200)).expect("write large");
        let archive = collect_repo_archive(&sample_repo("size-test"), &dir, false, Some(50));
        let _ = fs::remove_dir_all(&dir);
        assert!(archive.status.is_ok());
        assert_eq!(archive.files.len(), 1);
        assert_eq!(archive.files[0].rel_path, "small.txt");
        assert_eq!(archive.skipped, 1);
    }

    #[cfg(unix)]
    #[test]
    fn create_output_file_sets_0600_for_private_mode() {
        use std::os::unix::fs::PermissionsExt;
        let path = env::temp_dir().join(format!("export-priv-mode-{}.md", std::process::id()));
        let _ = fs::remove_file(&path);
        let _f = create_output_file(&path, true).expect("create private output");
        let mode = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
        let _ = fs::remove_file(&path);
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn parse_repo_allowlist_ignores_comments_and_normalizes_case() {
        let raw = "# comment line\n\nMy-Docs # inline comment\n  design-spec  \n";
        let set = parse_repo_allowlist(raw);
        assert_eq!(set.len(), 2);
        assert!(set.contains("my-docs"));
        assert!(set.contains("design-spec"));
    }

    #[test]
    fn private_repo_allowlist_is_fail_closed() {
        let empty = BTreeSet::new();
        // Public repos remain allowed even with an empty private allowlist.
        assert!(is_private_repo_allowed("pub-repo", false, Some(&empty)));
        // Private repos are denied when allowlist is active and empty.
        assert!(!is_private_repo_allowed("priv-repo", true, Some(&empty)));

        let mut allowed = BTreeSet::new();
        allowed.insert("approved-docs".to_string());
        assert!(is_private_repo_allowed("Approved-Docs", true, Some(&allowed)));
        assert!(!is_private_repo_allowed("other-private", true, Some(&allowed)));
        // Unspecified allowlist keeps backward-compatible behavior.
        assert!(is_private_repo_allowed("any-private", true, None));
    }

    #[test]
    fn retryable_http_status_covers_408_429_and_5xx() {
        assert!(is_retryable_http_status(408));
        assert!(is_retryable_http_status(429));
        assert!(is_retryable_http_status(500));
        assert!(is_retryable_http_status(502));
        assert!(is_retryable_http_status(503));
        assert!(is_retryable_http_status(504));
        assert!(!is_retryable_http_status(200));
        assert!(!is_retryable_http_status(400));
        assert!(!is_retryable_http_status(401));
        assert!(!is_retryable_http_status(403));
        assert!(!is_retryable_http_status(404));
    }

    #[test]
    fn url_query_encode_escapes_reserved_chars() {
        assert_eq!(url_query_encode("abc-123_4.5~6"), "abc-123_4.5~6");
        assert_eq!(url_query_encode("a+b/c=d&e f"), "a%2Bb%2Fc%3Dd%26e%20f");
    }

    #[test]
    fn parse_sources_list_response_parses_sources_and_next_page_token() {
        let raw = r#"{
            "sources": [
                {"name": "notebooks/n1/sources/s1", "displayName": "part01.md", "state": "ACTIVE"},
                {"name": "notebooks/n1/sources/s2", "displayName": "part06.md", "state": "PROCESSING"},
                {"displayName": "missing-name.md", "state": "ACTIVE"}
            ],
            "nextPageToken": "tok+1/2=="
        }"#;
        let (sources, next) = parse_sources_list_response(raw).expect("parse list");
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[0].name, "notebooks/n1/sources/s1");
        assert_eq!(sources[0].display_name, "part01.md");
        assert_eq!(sources[0].state, "ACTIVE");
        assert_eq!(sources[1].name, "notebooks/n1/sources/s2");
        assert_eq!(sources[1].display_name, "part06.md");
        assert_eq!(sources[1].state, "PROCESSING");
        assert_eq!(next.as_deref(), Some("tok+1/2=="));
    }

    #[test]
    fn parse_sources_list_response_handles_empty_sources_and_no_token() {
        let (sources, next) = parse_sources_list_response("{}").expect("parse empty");
        assert!(sources.is_empty());
        assert_eq!(next, None);
    }

    #[test]
    fn find_duplicate_sources_to_prune_removes_only_unkept_retried_names() {
        let listed = vec![
            ListedSource {
                name: "notebooks/n1/sources/old1".to_string(),
                display_name: "part01.md".to_string(),
                state: "ACTIVE".to_string(),
            },
            ListedSource {
                name: "notebooks/n1/sources/good1".to_string(),
                display_name: "part01.md".to_string(),
                state: "ACTIVE".to_string(),
            },
            ListedSource {
                name: "notebooks/n1/sources/zombie6".to_string(),
                display_name: "part06.md".to_string(),
                state: "PROCESSING".to_string(),
            },
            ListedSource {
                name: "notebooks/n1/sources/good6".to_string(),
                display_name: "part06.md".to_string(),
                state: "ACTIVE".to_string(),
            },
            ListedSource {
                name: "notebooks/n1/sources/unrelated".to_string(),
                display_name: "notes.md".to_string(),
                state: "ACTIVE".to_string(),
            },
        ];
        let keep: BTreeSet<String> = [
            "notebooks/n1/sources/good1".to_string(),
            "notebooks/n1/sources/good6".to_string(),
        ]
        .into_iter()
        .collect();
        // Only part06.md retried; old1 (part01.md) must NOT be pruned.
        let retried_names: BTreeSet<String> = ["part06.md".to_string()].into_iter().collect();

        let dupes = find_duplicate_sources_to_prune(&listed, &keep, &retried_names);
        assert_eq!(dupes.len(), 1);
        assert_eq!(dupes[0].name, "notebooks/n1/sources/zombie6");
        assert_eq!(dupes[0].display_name, "part06.md");
    }

    #[test]
    fn should_prune_duplicates_requires_new_notebook_and_retried_chunk() {
        let empty: BTreeSet<String> = BTreeSet::new();
        let retried: BTreeSet<String> = ["part06.md".to_string()].into_iter().collect();
        assert!(!should_prune_duplicates(true, &empty));
        assert!(should_prune_duplicates(true, &retried));
        assert!(!should_prune_duplicates(false, &retried));
        assert!(!should_prune_duplicates(false, &empty));
    }

    #[test]
    fn is_valid_source_name_for_notebook_rejects_traversal_and_cross_notebook() {
        assert!(is_valid_source_name_for_notebook(
            "notebooks/abc-123",
            "notebooks/abc-123/sources/src_456.md"
        ));
        assert!(!is_valid_source_name_for_notebook(
            "notebooks/abc-123",
            "notebooks/other/sources/src_456"
        ));
        assert!(!is_valid_source_name_for_notebook(
            "notebooks/abc-123",
            "notebooks/abc-123/sources/../other"
        ));
        assert!(!is_valid_source_name_for_notebook(
            "notebooks/abc-123",
            "notebooks/abc-123/sources/a/b"
        ));
        assert!(!is_valid_source_name_for_notebook(
            "notebooks/abc-123",
            "notebooks/abc-123/sources/"
        ));
        assert!(!is_valid_source_name_for_notebook(
            "notebooks/abc-123",
            "notebooks/abc-123/sources/src?x=1"
        ));
    }

    #[test]
    fn truncate_error_body_respects_utf8_boundaries() {
        assert_eq!(truncate_error_body("short error", 32), "short error");
        let multi = "あいうえおかきくけこ"; // 30 bytes
        let out = truncate_error_body(multi, 10);
        assert!(out.starts_with("あいう..."));
        assert!(out.contains("30 bytes total"));
    }
}
