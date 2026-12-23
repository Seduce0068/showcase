//! Zero-dependency single-file Rust CLI to archive all public GitHub repositories
//! of a user into a single combined Markdown file.
//!
//! Build:
//!   rustc -O export_public_repos_md.rs -o export-public-repos-md
//!
//! Run:
//!   ./export-public-repos-md --user Seduce0068 --out seduce0068_all_public_repos.md --compress zip
//!
//! Optional environment variables:
//!   GITHUB_TOKEN  - Increases GitHub API rate limit (60/h -> 5000/h)
//!   USER_AGENT    - Overrides HTTP User-Agent header

use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

const DEFAULT_USER: &str = "Seduce0068";
const DEFAULT_USER_AGENT: &str = "export-public-repos-md/1.0";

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
    no_forks: bool,
    exclude_locks: bool,
    compress: CompressMode,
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

fn print_usage() {
    eprintln!(
        "Usage: export-public-repos-md [OPTIONS]\n\
         \n\
         Options:\n\
           --user <NAME>            GitHub username (default: {DEFAULT_USER})\n\
           --out <PATH>             Output Markdown path (default: ./<user>_all_public_repos.md)\n\
           --cache-dir <DIR>        Shallow-clone cache directory (default: ~/.cache/public-repos-md/<user>)\n\
           --jobs <N>               Parallel clone/fetch workers (default: 8)\n\
           --no-forks               Exclude forked repositories\n\
           --exclude-locks          Exclude lockfiles (Cargo.lock, package-lock.json, etc.)\n\
           --zip                    Shorthand for --compress zip\n\
           --compress <MODE>        Compression: none | zip | xz | gz (default: none)\n\
           -h, --help               Show this help"
    );
}

fn default_cache_dir(user: &str) -> PathBuf {
    if let Ok(xdg) = env::var("XDG_CACHE_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("public-repos-md").join(user);
        }
    }
    if let Ok(home) = env::var("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home)
                .join(".cache")
                .join("public-repos-md")
                .join(user);
        }
    }
    env::temp_dir().join("public-repos-md").join(user)
}

fn parse_args() -> Result<Config, String> {
    let mut args = env::args().skip(1);
    let mut user = DEFAULT_USER.to_string();
    let mut out_path: Option<PathBuf> = None;
    let mut cache_dir: Option<PathBuf> = None;
    let mut jobs: usize = 8;
    let mut no_forks = false;
    let mut exclude_locks = false;
    let mut compress = CompressMode::None;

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
            "--no-forks" => no_forks = true,
            "--exclude-locks" => exclude_locks = true,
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
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    let out_path = out_path.unwrap_or_else(|| {
        PathBuf::from(format!("{}_all_public_repos.md", user.to_lowercase()))
    });
    let cache_dir = cache_dir.unwrap_or_else(|| default_cache_dir(&user));
    let user_agent = env::var("USER_AGENT")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_USER_AGENT.to_string());
    let github_token = env::var("GITHUB_TOKEN").ok().filter(|s| !s.is_empty());

    Ok(Config {
        user,
        out_path,
        cache_dir,
        jobs,
        no_forks,
        exclude_locks,
        compress,
        user_agent,
        github_token,
    })
}

// ---------------------------------------------------------------------------
// Minimal RFC 8259 JSON parser (std-only, supports UTF-16 surrogate pairs)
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

// ---------------------------------------------------------------------------
// GitHub API & git sync
// ---------------------------------------------------------------------------

fn fetch_public_repos(cfg: &Config) -> Result<Vec<RepoInfo>, String> {
    let mut repos = Vec::new();
    let mut page = 1usize;

    loop {
        let url = format!(
            "https://api.github.com/users/{}/repos?type=public&per_page=100&page={}",
            cfg.user, page
        );
        let mut cmd = Command::new("curl");
        cmd.args([
            "-sS",
            "--fail",
            "--retry",
            "3",
            "-A",
            &cfg.user_agent,
            "-H",
            "Accept: application/vnd.github+json",
        ]);
        if let Some(ref tok) = cfg.github_token {
            cmd.args(["-H", &format!("Authorization: Bearer {tok}")]);
        }
        cmd.arg(&url);

        let output = cmd
            .output()
            .map_err(|e| format!("failed to execute curl: {e}"))?;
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
                let fork = json_bool(&obj, "fork");
                if cfg.no_forks && fork {
                    continue;
                }
                let name = json_str(&obj, "name");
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

fn run_git(args: &[&str], user_agent: &str) -> Result<(), String> {
    let ua_cfg = format!("http.userAgent={user_agent}");
    let output = Command::new("git")
        .arg("-c")
        .arg(&ua_cfg)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("failed to spawn git: {e}"))?;

    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(stderr)
    }
}

fn sync_repo(repo: &RepoInfo, cache_dir: &Path, user_agent: &str) -> Result<PathBuf, String> {
    let dest = cache_dir.join(&repo.name);
    let dest_str = dest.to_string_lossy().to_string();

    if dest.join(".git").is_dir() {
        let branch = if repo.default_branch.is_empty() {
            "HEAD"
        } else {
            repo.default_branch.as_str()
        };
        let fetch_res = run_git(
            &["-C", &dest_str, "fetch", "--depth", "1", "origin", branch],
            user_agent,
        );
        if fetch_res.is_ok()
            && run_git(&["-C", &dest_str, "reset", "--hard", "FETCH_HEAD"], user_agent).is_ok()
        {
            let _ = run_git(&["-C", &dest_str, "clean", "-fdx"], user_agent);
            return Ok(dest);
        }
        // Fallback: re-clone cleanly if cached repo is corrupted or branch diverged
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
                let byte_len = s.len();
                *total_bytes += byte_len;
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
        collect_repo_files(root, &sub, exclude_locks, out_files, skipped, total_bytes)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// UTC ISO-8601 timestamp (std-only)
// ---------------------------------------------------------------------------

fn utc_now_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;

    // Howard Hinnant's civil_from_days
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

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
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
        for (&k, &word) in Self::K.iter().zip(w.iter()) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(k)
                .wrapping_add(word);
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
// Compression helper
// ---------------------------------------------------------------------------

fn compress_output(md_path: &Path, mode: CompressMode) -> Result<Option<PathBuf>, String> {
    match mode {
        CompressMode::None => Ok(None),
        CompressMode::Zip => {
            let zip_path = PathBuf::from(format!("{}.zip", md_path.display()));
            if zip_path.exists() {
                let _ = fs::remove_file(&zip_path);
            }
            let status = Command::new("zip")
                .args(["-9", "-q", "-j"])
                .arg(&zip_path)
                .arg(md_path)
                .status()
                .map_err(|e| format!("failed to run `zip` (install `zip` package): {e}"))?;
            if !status.success() {
                return Err(format!("`zip` exited with status {status}"));
            }
            Ok(Some(zip_path))
        }
        CompressMode::Xz => {
            let xz_path = PathBuf::from(format!("{}.xz", md_path.display()));
            let status = Command::new("xz")
                .args(["-k", "-f", "-6"])
                .arg(md_path)
                .status()
                .map_err(|e| format!("failed to run `xz`: {e}"))?;
            if !status.success() {
                return Err(format!("`xz` exited with status {status}"));
            }
            Ok(Some(xz_path))
        }
        CompressMode::Gz => {
            let gz_path = PathBuf::from(format!("{}.gz", md_path.display()));
            let status = Command::new("gzip")
                .args(["-k", "-f", "-9"])
                .arg(md_path)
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

fn collect_repo_archive(repo: &RepoInfo, repo_dir: &Path, exclude_locks: bool) -> RepoArchive {
    let mut files = Vec::new();
    let mut skipped = 0usize;
    let mut total_bytes = 0usize;
    match collect_repo_files(
        repo_dir,
        repo_dir,
        exclude_locks,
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
            eprintln!("  [FAILED] {}: {}", repo.name, err);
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

fn main() {
    if let Err(e) = run() {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let cfg = parse_args()?;
    fs::create_dir_all(&cfg.cache_dir)
        .map_err(|e| format!("failed to create cache dir {}: {e}", cfg.cache_dir.display()))?;
    if let Some(parent) = cfg.out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create output dir {}: {e}", parent.display()))?;
        }
    }

    eprintln!("Fetching public repositories for {}...", cfg.user);
    let repos = fetch_public_repos(&cfg)?;
    eprintln!(
        "Found {} repositories. Syncing with {} workers into {}...",
        repos.len(),
        cfg.jobs,
        cfg.cache_dir.display()
    );

    let next_idx = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, RepoArchive)>> = Mutex::new(Vec::with_capacity(repos.len()));

    thread::scope(|s| {
        let worker_count = cfg.jobs.min(repos.len().max(1));
        for _ in 0..worker_count {
            s.spawn(|| loop {
                let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                if idx >= repos.len() {
                    break;
                }
                let repo = &repos[idx];
                let archive = match sync_repo(repo, &cfg.cache_dir, &cfg.user_agent) {
                    Ok(repo_dir) => collect_repo_archive(repo, &repo_dir, cfg.exclude_locks),
                    Err(err) => {
                        eprintln!("  [FAILED] {}: {}", repo.name, err);
                        RepoArchive {
                            info: repo.clone(),
                            status: Err(err),
                            files: Vec::new(),
                            skipped: 0,
                            total_bytes: 0,
                        }
                    }
                };
                results.lock().unwrap().push((idx, archive));
            });
        }
    });

    let mut archives = results.into_inner().unwrap();
    archives.sort_by_key(|(idx, _)| *idx);
    let archives: Vec<RepoArchive> = archives.into_iter().map(|(_, a)| a).collect();

    check_archive_complete(&archives)?;
    let failed_count = archives.iter().filter(|a| a.status.is_err()).count();
    let total_files: usize = archives.iter().map(|a| a.files.len()).sum();
    let total_skipped: usize = archives.iter().map(|a| a.skipped).sum();
    let total_raw_bytes: usize = archives.iter().map(|a| a.total_bytes).sum();
    let generated_at = utc_now_rfc3339();

    let file = File::create(&cfg.out_path)
        .map_err(|e| format!("failed to create {}: {e}", cfg.out_path.display()))?;
    let mut out = BufWriter::with_capacity(1024 * 1024, file);

    writeln!(
        out,
        "# {} All Public Repositories — Combined Text Archive\n",
        cfg.user
    )
    .and_then(|_| {
        writeln!(out, "- **GitHub Account**: `https://github.com/{}`", cfg.user)?;
        writeln!(out, "- **Generated At**: {generated_at}")?;
        writeln!(
            out,
            "- **Public Repositories**: {} (Failed: {failed_count})",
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

            if let Err(ref err) = a.status {
                writeln!(out, "> Error: {err}\n")?;
                continue;
            }

            for f in &a.files {
                let fence = choose_fence(&f.content);
                writeln!(out, "### `{}/{}`\n", a.info.name, f.rel_path)?;
                writeln!(out, "{fence}{}", f.lang)?;
                out.write_all(f.content.as_bytes())?;
                if !f.content.is_empty() && !f.content.ends_with('\n') {
                    writeln!(out)?;
                }
                writeln!(out, "{fence}\n")?;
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

    if let Some(comp_path) = compress_output(&cfg.out_path, cfg.compress)? {
        let comp_size = fs::metadata(&comp_path).map_err(|e| e.to_string())?.len();
        println!("Compressed: {}", comp_path.display());
        println!(
            "Comp Size:  {:.2} MiB ({comp_size} bytes)",
            comp_size as f64 / (1024.0 * 1024.0)
        );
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
        let archive = collect_repo_archive(&sample_repo("missing"), &missing, false);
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
}
