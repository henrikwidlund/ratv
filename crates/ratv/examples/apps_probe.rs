//! Guided device probe: how an Apple TV answers the app list and app launch requests of the
//! iPhone remote.
//!
//! ```text
//! cargo run --example apps_probe -- <ip:port> <credentials file> <results file> \
//!     <image folder> [bundle id]
//! ```
//!
//! The port is the one of the `_companion-link._tcp` service. The bundle id is the app that
//! step 5 launches; the default is the Settings app.
//! Each step waits for Enter, connects, sends its requests and writes every request and the
//! decoded answer to the results file. Step 2 also saves each data value of its answer to a
//! file in the image folder.
//! Set `RUST_LOG=ratv=debug` to log why a connection closed.
//!
//! Run B checks the library calls and not raw requests:
//!
//! ```text
//! cargo run --example apps_probe -- b <ip:port> <credentials file> <results file> \
//!     <image folder> [bundle id] [url]
//! ```
//!
//! It walks all apps with `app_details`, compares them with `apps`, saves each image, and
//! then calls `launch_app` with the bundle id, `launch_app` with an id of no app, and
//! `open_url`. The screen shows only what to do; the details go to the results file.
//!
//! The results file and the images hold the apps of the device. Do not commit them. Put them
//! under `docs/handover-files/`, which git ignores.

// A test tool: lints that only matter for library code are off.
#![allow(clippy::pedantic, clippy::nursery)]

#[path = "common/credentials.rs"]
mod credentials;

use std::fmt::Write as _;
use std::fs::File;
use std::io::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ratv::Credentials;
use ratv::companion::opack::{self, Encoder, Value};
use ratv::companion::{Client, ClientOptions, HidCommand, Outgoing};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

const STEPS: u32 = 6;
/// Number of apps that one page asks for.
const PAGE: u32 = 16;
/// A start index that no device has.
const FAR: u32 = 10_000;
/// A bundle id that no device has.
const UNKNOWN_APP: &str = "com.example.ratv.NoSuchApp";
/// Text longer than this is not written in full.
const MAX_TEXT: usize = 200;

/// The app list request with empty content.
struct FetchEmpty;

impl Outgoing for FetchEmpty {
    const ID: &str = "FetchLaunchableApplicationsEvent";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(0, |_| {});
    }
}

/// The app list request for one page. The two numbers go as decimal text.
struct FetchPage {
    start: u32,
    count: u32,
}

impl Outgoing for FetchPage {
    const ID: &str = "FetchLaunchableApplicationsEvent";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(4, |e| {
            e.str("IncludeAppMetadataKey").bool(true);
            e.str("AppRangeStartingIndexKey")
                .str(&self.start.to_string());
            e.str("AppRangeCountKey").str(&self.count.to_string());
            e.str("UsePNG").bool(true);
        });
    }
}

/// The launch request with a bundle id.
struct Launch<'a>(&'a str);

impl Outgoing for Launch<'_> {
    const ID: &str = "LaunchApp";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(1, |e| {
            e.str("BundleIDKey").str(self.0);
        });
    }
}

/// One line of the size table.
struct Row {
    request: String,
    result: String,
    elapsed: Duration,
}

struct Probe {
    addr: SocketAddr,
    credentials: Credentials,
    images: PathBuf,
    bundle_id: String,
    file: File,
    rows: Vec<Row>,
    /// Number of `AppInfos` entries in the answer of step 2.
    first_page: Option<usize>,
}

impl Probe {
    /// Writes a line to the screen and to the results file, with the time of day (UTC).
    fn line(&mut self, text: &str) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let (secs, ms) = (now.as_secs() % 86_400, now.subsec_millis());
        let line = format!(
            "{:02}:{:02}:{:02}.{ms:03}  {text}",
            secs / 3600,
            secs / 60 % 60,
            secs % 60
        );
        println!("{line}");
        let _ = writeln!(self.file, "{line}");
    }

    /// Writes text to the results file only.
    fn file_only(&mut self, text: &str) {
        let _ = self.file.write_all(text.as_bytes());
    }

    async fn connect(&mut self) -> Res<Client> {
        let mut options = ClientOptions::default();
        // A page with images can take longer than the default limit.
        options.timeout = Duration::from_secs(30);
        let client = Client::connect(self.addr, &self.credentials, &options).await?;
        self.line("connected");
        Ok(client)
    }

    /// Sends one request and logs the request and the answer. Returns the answer payload.
    /// With `save`, each data value of the answer goes to a file in the image folder.
    async fn send<M: Outgoing + Sync>(
        &mut self,
        client: &Client,
        msg: &M,
        save: bool,
    ) -> Option<Vec<u8>> {
        let mut content = Vec::new();
        msg.content(&mut Encoder::new(&mut content));
        let request = match opack::decode(&content) {
            Ok(value) => format!("{} {}", M::ID, inline(&value)),
            Err(err) => format!("{} (content not decoded: {err})", M::ID),
        };
        self.line(&format!("-> {request}"));
        let start = Instant::now();
        let result = client.request(msg).await;
        let elapsed = start.elapsed();
        let (result, payload) = match result {
            Ok(bytes) => {
                let mut stats = Stats::default();
                let mut text = String::new();
                match opack::decode(&bytes) {
                    Ok(value) => {
                        let dir = save.then(|| self.images.clone());
                        dump(&value, "answer", 1, &mut text, &mut stats, dir.as_deref());
                    }
                    Err(err) => {
                        let _ = writeln!(text, "  answer not decoded: {err}");
                    }
                }
                let result = format!(
                    "answer payload {} bytes, {} data values with {} bytes in total, largest {}",
                    bytes.len(),
                    stats.count,
                    stats.total,
                    stats.largest
                );
                self.line(&format!("<- {result}, after {elapsed:?}"));
                self.file_only(&text);
                if stats.saved > 0 {
                    self.line(&format!(
                        "saved {} files to {}",
                        stats.saved,
                        self.images.display()
                    ));
                }
                (result, Some(bytes.to_vec()))
            }
            Err(err) => {
                let result = format!("error: {err} ({err:?})");
                self.line(&format!("<- {result}, after {elapsed:?}"));
                (result, None)
            }
        };
        self.rows.push(Row {
            request,
            result,
            elapsed,
        });
        payload
    }

    /// Writes a line to the results file only, with the time of day (UTC).
    fn note(&mut self, text: &str) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let (secs, ms) = (now.as_secs() % 86_400, now.subsec_millis());
        let _ = writeln!(
            self.file,
            "{:02}:{:02}:{:02}.{ms:03}  {text}",
            secs / 3600,
            secs / 60 % 60,
            secs % 60
        );
    }

    /// Asks a question on the screen and writes the answer to the results file.
    async fn question(&mut self, prompt: &str) {
        let answer = ask(prompt).await;
        self.note(&format!("question: {prompt} answer: {answer}"));
    }

    /// Connects without a line on the screen.
    async fn connect_quiet(&mut self) -> Res<Client> {
        let client =
            Client::connect(self.addr, &self.credentials, &ClientOptions::default()).await?;
        self.note("connected");
        Ok(client)
    }

    /// Run B, part 1: walks the apps with `app_details`, compares them with `apps` and saves
    /// the images. Returns up to three saved image files.
    async fn walk(&mut self) -> Res<Vec<PathBuf>> {
        let client = self.connect_quiet().await?;
        let start = Instant::now();
        let mut walked = Vec::new();
        let mut files = Vec::new();
        let (mut with_image, mut largest) = (0, 0);
        let total;
        let mut index = 0;
        loop {
            let asked = Instant::now();
            let details = client.app_details(index).await?;
            let Some(app) = details.app else {
                self.note(&format!("index {index}: no app, total {}", details.total));
                total = details.total;
                break;
            };
            let len = app.image.as_ref().map_or(0, |image| image.len());
            self.note(&format!(
                "index {index}: {} {:?}, image {len} bytes ({}), type {:?}, genre {:?}, total \
                 {}, {:?}",
                app.bundle_id,
                app.name,
                app.image.as_deref().map_or("none", signature),
                app.app_type,
                app.genre,
                details.total,
                asked.elapsed()
            ));
            if let Some(image) = &app.image {
                with_image += 1;
                largest = largest.max(len);
                let path = self
                    .images
                    .join(format!("{index:02}-{}", file_name(&app.bundle_id, "png")));
                std::fs::write(&path, image)?;
                files.push(path);
            }
            walked.push(app.bundle_id);
            index += 1;
            if index >= details.total {
                total = details.total;
                break;
            }
        }
        let elapsed = start.elapsed();
        let mut listed: Vec<String> = client
            .apps()
            .await?
            .into_iter()
            .map(|app| app.bundle_id)
            .collect();
        client.close().await?;
        let count = walked.len();
        listed.sort_unstable();
        walked.sort_unstable();
        let same = listed == walked && Some(total) == u32::try_from(listed.len()).ok();
        self.note(&format!(
            "walk: {count} apps in {elapsed:?}, total {total}, {with_image} with an image, \
             largest image {largest} bytes; apps: {} apps; same bundle ids and number: {same}",
            listed.len()
        ));
        if !same {
            self.note(&format!("only in the walk: {:?}", diff(&walked, &listed)));
            self.note(&format!("only in apps: {:?}", diff(&listed, &walked)));
        }
        println!(
            "Walk: {count} apps, {with_image} with an image, largest {largest} bytes, \
             {elapsed:?}."
        );
        println!(
            "Same bundle ids and number of apps as `apps`: {}",
            if same {
                "yes"
            } else {
                "NO (see the results file)"
            }
        );
        // The first, the middle and the last image.
        let picks = [0, files.len() / 2, files.len().saturating_sub(1)];
        let mut shown: Vec<PathBuf> = Vec::new();
        for pick in picks {
            if let Some(file) = files.get(pick)
                && !shown.contains(file)
            {
                shown.push(file.clone());
            }
        }
        Ok(shown)
    }

    /// Run B: the library calls.
    async fn run_b(&mut self, url: &str) -> Res<()> {
        self.note("run B");
        println!();
        println!("=== Part 1 of 4: walk all apps. Nothing changes on the TV.");
        if ask("Prepare: TV awake. Press Enter to start (s + Enter skips this part).").await == "s"
        {
            self.note("part 1 skipped");
        } else {
            match self.walk().await {
                Ok(files) => {
                    println!("Open these images:");
                    for file in &files {
                        println!("  {}", file.display());
                    }
                    self.question("Does each of them show an app icon? Type y or n, then Enter.")
                        .await;
                }
                Err(err) => {
                    self.note(&format!("part 1 failed: {err} ({err:?})"));
                    println!("Part 1 failed: {err}");
                }
            }
        }

        let bundle_id = self.bundle_id.clone();
        let parts: [(&str, String, &str); 3] = [
            (
                "launch_app",
                bundle_id,
                "Did the app open? Type y or n, then Enter.",
            ),
            (
                "launch_app",
                UNKNOWN_APP.to_owned(),
                "Did anything open or change on the TV? Type y or n, then Enter.",
            ),
            (
                "open_url",
                url.to_owned(),
                "Did the TV open the page of the URL? Type y or n, then Enter.",
            ),
        ];
        for (n, (call, target, question)) in parts.into_iter().enumerate() {
            println!();
            println!("=== Part {} of 4: {call} with {target}", n + 2);
            println!("The probe goes to the Home Screen first, then sends the call.");
            if ask("Prepare: watch the TV. Press Enter to send (s + Enter skips this part).").await
                == "s"
            {
                self.note(&format!("{call} {target}: skipped"));
                continue;
            }
            let result = async {
                let client = self.connect_quiet().await?;
                client.press(HidCommand::Home).await?;
                tokio::time::sleep(Duration::from_secs(2)).await;
                let start = Instant::now();
                let result = if call == "open_url" {
                    client.open_url(&target).await
                } else {
                    client.launch_app(&target).await
                };
                let elapsed = start.elapsed();
                // A device ends the session at a launch, so the close can fail.
                let _ = client.close().await;
                Ok::<_, Box<dyn std::error::Error>>((result, elapsed))
            }
            .await;
            match result {
                Ok((result, elapsed)) => {
                    self.note(&format!("{call} {target}: {result:?} after {elapsed:?}"));
                    println!("Sent. Result: {result:?}");
                }
                Err(err) => {
                    self.note(&format!("{call} {target}: not sent: {err} ({err:?})"));
                    println!("Not sent: {err}");
                }
            }
            self.question(question).await;
        }
        self.note("run B done");
        println!();
        println!("Done.");
        Ok(())
    }

    async fn run_step(&mut self, n: u32) -> Res<()> {
        if n == 6 {
            self.line("request | result | time");
            for row in std::mem::take(&mut self.rows) {
                self.line(&format!(
                    "{} | {} | {:?}",
                    row.request, row.result, row.elapsed
                ));
            }
            return Ok(());
        }
        let client = self.connect().await?;
        match n {
            1 => {
                self.send(&client, &FetchEmpty, false).await;
            }
            2 => {
                let page = FetchPage {
                    start: 0,
                    count: PAGE,
                };
                if let Some(payload) = self.send(&client, &page, true).await {
                    self.first_page = entries(&payload);
                    let count = self.first_page;
                    self.line(&format!("entries in AppInfos: {count:?}"));
                }
            }
            3 => {
                // The next page starts after the entries of the first page.
                let start = self
                    .first_page
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|&n| n > 0)
                    .unwrap_or(PAGE);
                let next = FetchPage { start, count: PAGE };
                self.send(&client, &next, false).await;
                let far = FetchPage {
                    start: FAR,
                    count: PAGE,
                };
                self.send(&client, &far, false).await;
            }
            4 => {
                for count in [2, 1] {
                    let page = FetchPage { start: 0, count };
                    if let Some(payload) = self.send(&client, &page, false).await {
                        let entries = entries(&payload);
                        self.line(&format!("entries in AppInfos: {entries:?}"));
                    }
                }
            }
            _ => {
                let bundle_id = self.bundle_id.clone();
                self.send(&client, &Launch(&bundle_id), false).await;
                ask("Look at the TV: did the app open? Then press Enter to send the unknown id.")
                    .await;
                self.send(&client, &Launch(UNKNOWN_APP), false).await;
            }
        }
        client.close().await?;
        Ok(())
    }
}

/// Sizes of the data values of one answer.
#[derive(Default)]
struct Stats {
    count: usize,
    total: usize,
    largest: usize,
    saved: usize,
}

/// The values of `a` that are not in `b`. Both are sorted.
fn diff<'a>(a: &'a [String], b: &[String]) -> Vec<&'a str> {
    a.iter()
        .filter(|id| b.binary_search(id).is_err())
        .map(String::as_str)
        .collect()
}

/// Number of entries of `AppInfos` in the content of an answer.
fn entries(payload: &[u8]) -> Option<usize> {
    let value = opack::decode(payload).ok()?;
    let infos = value.get("_c")?.get("AppInfos")?;
    infos
        .as_array()
        .map(<[_]>::len)
        .or_else(|| infos.as_dict().map(<[_]>::len))
}

/// A short value on one line, for requests and dictionary keys.
fn inline(value: &Value<'_>) -> String {
    match value {
        Value::Str(s) => format!("{s:?}"),
        Value::Dict(pairs) => {
            let pairs: Vec<String> = pairs
                .iter()
                .map(|(k, v)| format!("{}: {}", inline(k), inline(v)))
                .collect();
            format!("{{{}}}", pairs.join(", "))
        }
        other => format!("{other:?}"),
    }
}

/// The image format that the first bytes show.
fn signature(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "PNG"
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "JPEG"
    } else {
        "no PNG or JPEG signature"
    }
}

/// A file name from the path of a value.
fn file_name(path: &str, ext: &str) -> String {
    let name: String = path
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .take(120)
        .collect();
    format!("{name}.{ext}")
}

fn save_file(dir: &Path, name: &str, bytes: &[u8], out: &mut String, stats: &mut Stats) {
    match std::fs::write(dir.join(name), bytes) {
        Ok(()) => {
            stats.saved += 1;
            let _ = write!(out, ", saved as {name}");
        }
        Err(err) => {
            let _ = write!(out, ", not saved: {err}");
        }
    }
}

/// Writes the value tree to `out`. A data value is shown as its length, its first 16 bytes
/// and its image signature. With `dir`, each data value and each long text goes to a file.
fn dump(
    value: &Value<'_>,
    path: &str,
    depth: usize,
    out: &mut String,
    stats: &mut Stats,
    dir: Option<&Path>,
) {
    let pad = "  ".repeat(depth);
    match value {
        Value::Dict(pairs) => {
            let _ = writeln!(out, "dict, {} entries", pairs.len());
            for (key, child) in pairs {
                let key = inline(key);
                let _ = write!(out, "{pad}{key}: ");
                let path = format!("{path}.{}", key.trim_matches('"'));
                dump(child, &path, depth + 1, out, stats, dir);
            }
        }
        Value::Array(items) => {
            let _ = writeln!(out, "array, {} items", items.len());
            for (i, child) in items.iter().enumerate() {
                let _ = write!(out, "{pad}[{i}]: ");
                dump(child, &format!("{path}.{i}"), depth + 1, out, stats, dir);
            }
        }
        Value::Data(bytes) => {
            stats.count += 1;
            stats.total += bytes.len();
            stats.largest = stats.largest.max(bytes.len());
            let head: String = bytes.iter().take(16).map(|b| format!("{b:02x}")).collect();
            let kind = signature(bytes);
            let _ = write!(out, "data, {} bytes, starts {head}, {kind}", bytes.len());
            if let Some(dir) = dir {
                let ext = match kind {
                    "PNG" => "png",
                    "JPEG" => "jpg",
                    _ => "bin",
                };
                save_file(dir, &file_name(path, ext), bytes, out, stats);
            }
            let _ = writeln!(out);
        }
        Value::Str(text) if text.len() > MAX_TEXT => {
            let head: String = text.chars().take(64).collect();
            // Base64 of a PNG or JPEG file starts with these letters.
            let kind = if text.starts_with("iVBORw0KGgo") {
                ", base64 of PNG"
            } else if text.starts_with("/9j/") {
                ", base64 of JPEG"
            } else {
                ""
            };
            let _ = write!(out, "text, {} bytes, starts {head:?}{kind}", text.len());
            if let Some(dir) = dir {
                save_file(dir, &file_name(path, "txt"), text.as_bytes(), out, stats);
            }
            let _ = writeln!(out);
        }
        Value::Str(text) => {
            let _ = writeln!(out, "text {text:?}");
        }
        other => {
            let _ = writeln!(out, "{other:?}");
        }
    }
}

/// Prints `prompt` and reads one line. Reads off the runtime thread, so the connection stays
/// alive.
async fn ask(prompt: &str) -> String {
    println!();
    println!("{prompt}");
    print!("> ");
    let _ = std::io::stdout().flush();
    tokio::task::spawn_blocking(|| {
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        line.trim().to_owned()
    })
    .await
    .unwrap_or_default()
}

/// Name of a step and what to prepare for it.
fn step_text(n: u32, bundle_id: &str) -> (String, String) {
    let ready = "TV awake.".to_owned();
    match n {
        1 => ("app list, request with empty content".to_owned(), ready),
        2 => (
            format!("app list, first page (start 0, count {PAGE}), images saved"),
            ready,
        ),
        3 => (
            format!("app list, next page and a page that starts at {FAR}"),
            "TV awake. Run step 2 before this step, so the next start index is known.".to_owned(),
        ),
        4 => ("app list, pages of 2 and of 1".to_owned(), ready),
        5 => (
            format!("launch {bundle_id}, then launch {UNKNOWN_APP}"),
            "TV awake, Home Screen in front. Watch the TV after Enter.".to_owned(),
        ),
        _ => (
            "sizes and times of all answers".to_owned(),
            "Nothing. This step sends nothing.".to_owned(),
        ),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Res<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_ansi(false)
        .with_writer(std::io::stderr)
        .init();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let run_b = args.first().is_some_and(|arg| arg == "b");
    if run_b {
        args.remove(0);
    }
    let [addr, credentials, results, images, rest @ ..] = args.as_slice() else {
        return Err(
            "usage: apps_probe <ip:port> <credentials file> <results file> <image folder> \
             [bundle id]\n       apps_probe b <ip:port> <credentials file> <results file> \
             <image folder> [bundle id] [url]"
                .into(),
        );
    };
    std::fs::create_dir_all(images)?;
    let mut probe = Probe {
        addr: addr.parse()?,
        credentials: credentials::load(credentials)?,
        images: PathBuf::from(images),
        bundle_id: rest
            .first()
            .map_or("com.apple.TVSettings", String::as_str)
            .to_owned(),
        file: std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(results)?,
        rows: Vec::new(),
        first_page: None,
    };
    if run_b {
        let url = rest.get(1).map_or("https://tv.apple.com", String::as_str);
        return probe.run_b(url).await;
    }
    probe.line("apps probe, times in UTC");

    for n in 1..=STEPS {
        let (name, prepare) = step_text(n, &probe.bundle_id);
        println!();
        println!("=== Step {n} of {STEPS}: {name}");
        println!("Prepare: {prepare}");
        let key = ask(
            "Press Enter to run this step. Type s and press Enter to skip it. Type q and press \
             Enter to stop the probe.",
        )
        .await;
        probe.line(&format!("=== Step {n}: {name}"));
        match key.as_str() {
            "q" => {
                probe.line("stopped by the owner");
                break;
            }
            "s" => {
                probe.line("skipped");
                continue;
            }
            _ => {}
        }
        if let Err(err) = probe.run_step(n).await {
            probe.line(&format!("step failed: {err}"));
        }
        if n < STEPS {
            let note =
                ask("Type a note if something was odd, then press Enter (Enter alone = no note).")
                    .await;
            probe.line(&format!("note: {note}"));
        }
    }
    probe.line("done");
    Ok(())
}
