//! Guided device check for the MRP session: connect, now playing, commands, volume, Siri,
//! keyboard, close and message sizes. Run it two times with the same steps, with the library
//! before a change (label `baseline`) and after it (label `change`), and compare the two
//! results files line by line.
//!
//! ```text
//! cargo run -p ratv --example mrp_ios_probe --features mrp,discovery,opus -- \
//!     <ip> <credentials file> <label> <results file> \
//!     [--steps 4,5] [--idle 600] [--caf voice.caf] [--wav voice.wav]
//! ```
//!
//! `--steps` runs only the named steps. `--idle` is the idle time of step 1 in seconds.
//! `--caf` (16 kHz mono Opus, 20 ms packets) and `--wav` (16-bit, 16 kHz, mono PCM) hold the
//! spoken question of step 6. Without them the probe makes both files next to the results file
//! with `say` and `afconvert` (macOS).
//!
//! Each step says what to prepare and what to watch, and waits for Enter (`s` and Enter skips
//! the step). The probe sends each command itself and logs it with its time (UTC) and its
//! result. It logs each received MRP message with its type, its identifier and the size of its
//! encoded payload in bytes, and each change of the now playing value and of the volume. It
//! asks what happened only where no command can tell. The steps:
//!
//! 1. Connect, the first now playing value, then no call for the idle time.
//! 2. Now playing in the TV app, Music and an app of another company: the item, its image, an item
//!    change, pause and play.
//! 3. A paused app in the background: pause, Home (by hand), close, connect again.
//! 4. Each command family in the three apps.
//! 5. Volume and mute.
//! 6. Siri with `send` and with `push_pcm`.
//! 7. Keyboard messages while a text field is used with the remote of the device.
//! 8. Close and connect again, five times; then a drop of the last clone and a connect.
//! 9. Sizes: one more item, image and queue request. The summary at the end of each run has the
//!    largest message and the size of each queue answer.
//!
//! The results file is appended to. Do not commit it.
//! Set `RUST_LOG=ratv=trace` to log messages.

// A test tool: lints that only matter for library code are off.
#![allow(clippy::pedantic, clippy::nursery)]

#[path = "common/caf.rs"]
mod caf;
#[path = "common/credentials.rs"]
mod credentials;
#[path = "common/host.rs"]
mod host;
#[path = "common/wav.rs"]
mod wav;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write as _;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ratv::discovery::{ScanOptions, scan};
use ratv::mrp::proto::{
    KeyboardMessage, PlaybackQueueRequestMessage, SetStateMessage, protocol_message,
};
use ratv::mrp::{Client, Command, Envelope, NowPlaying, RepeatMode, ShuffleMode, Volume};
use ratv::{ClientOptions, Credentials, Endpoints, Error};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

const STEPS: u32 = 9;
/// The device gets this long to report new state after a command.
const SETTLE: Duration = Duration::from_secs(2);
/// Longest wait for the first now playing value after connect.
const FIRST_VALUE: Duration = Duration::from_secs(2);
/// Time to listen for the answer of Siri.
const SIRI_ANSWER: Duration = Duration::from_secs(8);
/// Samples of one voice packet (20 ms at 16 kHz).
const FRAMES: usize = 320;
const QUESTION: &str = "What's the weather tomorrow";
const APPS: [&str; 3] = ["the TV app", "Music", "an app of another company"];
/// How the screen names each app of [`APPS`].
const APP_HINTS: [&str; 3] = [
    "the Apple TV app (a movie or an episode)",
    "the Apple Music app (a playlist or an album with several songs)",
    "an app that is not from Apple, for example Netflix, HBO Max or Disney+",
];

/// Prints a line for the maintainer.
fn say(text: &str) {
    println!("{text}");
}

/// True if the bundle id `app` belongs to the app at `index` of [`APPS`].
fn is_app(index: usize, app: Option<&str>) -> bool {
    match (index, app) {
        (0, Some(app)) => app == "com.apple.TVWatchList",
        (1, Some(app)) => app == "com.apple.TVMusic",
        (_, Some(app)) => !app.starts_with("com.apple."),
        (_, None) => false,
    }
}

/// The date and the time of day (UTC) with milliseconds.
fn stamp() -> (String, String) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let (days, secs, ms) = (
        now.as_secs() / 86_400,
        now.as_secs() % 86_400,
        now.subsec_millis(),
    );
    // Days since 1970-01-01 to a date (civil from days).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, (mp + 2) % 12 + 1);
    let y = yoe + era * 400 + i64::from(m <= 2);
    (
        format!("{y:04}-{m:02}-{d:02}"),
        format!(
            "{:02}:{:02}:{:02}.{ms:03}",
            secs / 3600,
            secs / 60 % 60,
            secs % 60
        ),
    )
}

/// Prints `prompt` and reads one line. Reads off the runtime thread, so the connection stays
/// alive.
async fn ask(prompt: &str) -> String {
    println!();
    println!("------------------------------------------------------------");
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

fn type_name(kind: i32) -> &'static str {
    protocol_message::Type::try_from(kind).map_or("unknown", |t| t.as_str_name())
}

/// The now playing value in one line. The position is in whole seconds.
fn np_short(np: &NowPlaying) -> String {
    format!(
        "app {:?}, state {:?}, title {:?}, position {:?}, duration {:?}, rate {:?}, shuffle \
         {:?}, repeat {:?}, image id {:?}, {} commands, {} up next",
        np.app,
        np.state,
        np.title,
        np.position_at(SystemTime::now()).map(f64::round),
        np.duration.map(f64::round),
        np.rate,
        np.shuffle,
        np.repeat,
        np.artwork_id,
        np.commands.len(),
        np.up_next.len(),
    )
}

/// [`np_short`] with the command list and the values that the commands of step 4 use.
fn np_full(np: &NowPlaying) -> String {
    let tag =
        |o: &Option<ratv::mrp::LanguageOption>| o.as_ref().and_then(|o| o.language_tag.clone());
    format!(
        "{}, audio {:?} of {}, subtitles {:?} of {}, rates {:?}, skip {:?}/{:?}, liked {:?}, \
         rating range {:?}, commands {:?}",
        np_short(np),
        tag(&np.audio_language),
        np.audio_languages.len(),
        tag(&np.subtitle_language),
        np.subtitle_languages.len(),
        np.supported_rates,
        np.skip_forward_interval,
        np.skip_backward_interval,
        np.liked,
        np.rating_range,
        np.commands,
    )
}

fn volume_text(v: &Volume) -> String {
    format!(
        "level {:?}, muted {:?}, available {:?}, capabilities {:?}, {} outputs",
        v.level,
        v.muted,
        v.available,
        v.capabilities.map(|c| c.0),
        v.outputs.len()
    )
}

/// The results file and what the message tasks collect.
struct Log {
    file: File,
    /// Received messages per type.
    types: BTreeMap<i32, u32>,
    /// Payload size and type of the largest received message.
    largest: (usize, i32),
    /// Size of each received `SET_STATE` message with an identifier: a queue answer.
    queue: Vec<String>,
    /// Keyboard and text input messages that step 7 has not printed yet.
    keyboard: Vec<String>,
    /// Messages received since the last call of the probe started.
    recent: Vec<String>,
    /// Messages with an identifier that arrived while no call of the probe was open.
    stray: Vec<String>,
    /// The open call of the probe, until the state has settled after it.
    call: Option<String>,
}

impl Log {
    /// Writes a line to the results file, with the time of day (UTC). The screen shows only
    /// what the maintainer has to do.
    fn line(&mut self, text: &str) {
        let line = format!("{}  {text}", stamp().1);
        let _ = writeln!(self.file, "{line}");
    }

    /// Logs one received message of connection `conn`.
    fn message(&mut self, conn: u32, env: &Envelope) {
        let name = type_name(env.kind());
        let size = env.payload_bytes().map_or(0, |b| b.len());
        let id = env.identifier();
        let mut text = format!("{name} id {id:?} payload {size} B");
        if env.error_code() != 0 {
            text.push_str(&format!(" error {}", env.error_code()));
        }
        *self.types.entry(env.kind()).or_default() += 1;
        if size > self.largest.0 {
            self.largest = (size, env.kind());
        }
        if id.is_some() && env.is::<SetStateMessage>() {
            let call = self.call.as_deref().unwrap_or("no call");
            self.queue.push(format!("c{conn} {size} B during {call}"));
        }
        if name.contains("KEYBOARD") || name.contains("TEXT_INPUT") {
            // The text is not logged, only the state.
            let state = env.payload::<KeyboardMessage>().ok().and_then(|m| m.state);
            self.keyboard
                .push(format!("{} c{conn} {text} state {state:?}", stamp().1));
        }
        self.recent.push(format!("{name}({})", id.unwrap_or("-")));
        if id.is_some() && self.call.is_none() {
            self.stray.push(format!("{} c{conn} {text}", stamp().1));
            text.push_str(" [identifier, no call of the probe open]");
        }
        self.line(&format!("RECV c{conn} {text}"));
    }
}

type Shared = Arc<Mutex<Log>>;

fn lock(log: &Shared) -> MutexGuard<'_, Log> {
    log.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Logs each received message until the connection closes.
async fn watch_messages(mut messages: broadcast::Receiver<Envelope>, log: Shared, conn: u32) {
    loop {
        match messages.recv().await {
            Ok(env) => lock(&log).message(conn, &env),
            Err(RecvError::Lagged(count)) => {
                lock(&log).line(&format!("RECV c{conn} MISSED {count} messages"));
            }
            Err(RecvError::Closed) => {
                lock(&log).line(&format!("CLOSED c{conn}: no more messages"));
                break;
            }
        }
    }
}

/// Logs each change of the now playing value.
async fn watch_now_playing(mut np: watch::Receiver<NowPlaying>, log: Shared, conn: u32) {
    let mut last = String::new();
    while np.changed().await.is_ok() {
        let text = np_short(&np.borrow_and_update());
        if text != last {
            lock(&log).line(&format!("NOW PLAYING c{conn}: {text}"));
            last = text;
        }
    }
}

/// Logs each change of the volume value.
async fn watch_volume(mut volume: watch::Receiver<Volume>, log: Shared, conn: u32) {
    while volume.changed().await.is_ok() {
        let text = volume_text(&volume.borrow_and_update());
        lock(&log).line(&format!("VOLUME c{conn}: {text}"));
    }
}

struct Probe {
    /// The AirPlay service of the device.
    addr: SocketAddr,
    credentials: Credentials,
    log: Shared,
    client: Option<Client>,
    /// The tasks that log the messages and the values of the connection.
    tasks: Vec<JoinHandle<()>>,
    /// Number of the connection, in the log as `c<number>`.
    conn: u32,
    steps: Vec<u32>,
    idle: Duration,
    caf: Option<String>,
    wav: Option<String>,
    results: String,
}

impl Probe {
    fn line(&self, text: &str) {
        lock(&self.log).line(text);
    }

    fn client(&self) -> Res<Client> {
        Ok(self.client.clone().ok_or("not connected")?)
    }

    /// Connects and logs the time and the first now playing value. Returns false when the
    /// connect failed.
    async fn connect(&mut self) -> bool {
        self.line("SEND connect");
        let start = Instant::now();
        let result = Client::connect(self.addr, &self.credentials, &ClientOptions::default()).await;
        let time = start.elapsed().as_millis();
        let client = match result {
            Ok(client) => client,
            Err(err) => {
                self.line(&format!("RESULT connect: Err({err:?}), {time} ms"));
                return false;
            }
        };
        self.conn += 1;
        let conn = self.conn;
        // Before the first await, so no message of the new connection is missed.
        let messages = client.messages();
        self.tasks.push(tokio::spawn(watch_messages(
            messages,
            self.log.clone(),
            conn,
        )));
        self.line(&format!(
            "RESULT connect: Ok, connection c{conn}, {time} ms"
        ));

        let mut np = client.now_playing();
        let changed = tokio::time::timeout(FIRST_VALUE, np.changed()).await;
        let text = np_full(&np.borrow_and_update());
        self.line(&format!(
            "FIRST NOW PLAYING c{conn}, {} ms after the connect started, sent by the library \
             {}: {text}",
            start.elapsed().as_millis(),
            matches!(changed, Ok(Ok(())))
        ));
        self.line(&format!(
            "VOLUME c{conn} at connect: {}",
            volume_text(&client.volume().borrow())
        ));
        self.tasks
            .push(tokio::spawn(watch_now_playing(np, self.log.clone(), conn)));
        self.tasks.push(tokio::spawn(watch_volume(
            client.volume(),
            self.log.clone(),
            conn,
        )));
        self.client = Some(client);
        true
    }

    /// Connects when no open connection exists.
    async fn ensure(&mut self) -> Res<Client> {
        if !self.client.as_ref().is_some_and(Client::is_connected) {
            self.close().await;
            if !self.connect().await {
                return Err("connect failed".into());
            }
        }
        self.client()
    }

    /// Closes the connection, when one exists, and logs the result and the time.
    async fn close(&mut self) {
        if let Some(client) = self.client.take() {
            self.line("SEND close");
            let start = Instant::now();
            let result = client.close().await;
            let closed = tokio::time::timeout(Duration::from_secs(5), client.closed()).await;
            self.line(&format!(
                "RESULT close: {result:?}, closed {closed:?}, {} ms",
                start.elapsed().as_millis()
            ));
        }
        for task in self.tasks.drain(..) {
            task.abort();
        }
    }

    /// Marks the start of a call of the probe.
    fn open(&self, name: &str) {
        let mut log = lock(&self.log);
        log.recent.clear();
        log.call = Some(name.to_owned());
        log.line(&format!("SEND {name}"));
        say(&format!("  probe sends: {name}"));
    }

    /// Waits for the state to settle after a call, then logs what arrived since its start and
    /// the now playing value.
    async fn done(&self, name: &str) {
        tokio::time::sleep(SETTLE).await;
        {
            let mut log = lock(&self.log);
            log.call = None;
            let recent = std::mem::take(&mut log.recent).join(" ");
            log.line(&format!("RECEIVED since {name}: {recent}"));
        }
        if let Some(client) = &self.client {
            let text = np_short(&client.now_playing().borrow());
            self.line(&format!("NOW PLAYING after {name}: {text}"));
        }
    }

    /// One command: logs it, its result and its time, then what [`done`](Self::done) logs.
    async fn cmd(&self, name: &str, call: impl Future<Output = Result<(), Error>>) {
        self.open(name);
        let start = Instant::now();
        let result = call.await;
        self.line(&format!(
            "RESULT {name}: {result:?}, {} ms",
            start.elapsed().as_millis()
        ));
        self.done(name).await;
    }

    /// Logs the volume value.
    fn volume(&self, client: &Client) {
        self.line(&format!(
            "VOLUME: {}",
            volume_text(&client.volume().borrow())
        ));
    }

    /// Logs the full now playing value, the result and the size of `artwork`, and the answer
    /// to a queue request.
    async fn item(&self, client: &Client, label: &str) {
        let text = np_full(&client.now_playing().borrow());
        self.line(&format!("ITEM {label}: {text}"));

        let name = "artwork(600, 600)";
        self.open(name);
        let text = match client.artwork(600, 600).await {
            Ok(Some(a)) => format!(
                "Ok, {:?}, {:?} x {:?}, {} B",
                a.mime_type,
                a.width,
                a.height,
                a.data.len()
            ),
            Ok(None) => "Ok, no image".to_owned(),
            Err(err) => format!("Err({err:?})"),
        };
        self.line(&format!("RESULT {name}: {text}"));
        self.done(name).await;

        let name = "queue request (5 items with metadata)";
        self.open(name);
        let request = PlaybackQueueRequestMessage {
            location: Some(0),
            length: Some(5),
            include_metadata: Some(true),
            include_info: Some(true),
            include_language_options: Some(true),
            ..Default::default()
        };
        let text = match client.request(&request).await {
            Ok(env) => {
                let items = env
                    .payload::<SetStateMessage>()
                    .ok()
                    .and_then(|m| m.playback_queue)
                    .map(|q| q.content_items.len());
                format!(
                    "Ok, {}, payload {} B, items {items:?}",
                    type_name(env.kind()),
                    env.payload_bytes().map_or(0, |b| b.len())
                )
            }
            Err(err) => format!("Err({err:?})"),
        };
        self.line(&format!("RESULT {name}: {text}"));
        self.done(name).await;
    }

    /// Says what the step needs and waits for Enter. Returns false when the step is not
    /// selected or is skipped.
    async fn start(&self, step: u32, title: &str, prepare: &str) -> bool {
        if !self.steps.contains(&step) {
            return false;
        }
        let key = ask(&format!(
            "STEP {step} of {STEPS}: {title}\n\n\
             DO NOW: {prepare}\n\n\
             KEYS: Enter = start the step. s + Enter = skip the step."
        ))
        .await;
        let skipped = key == "s";
        let state = if skipped { "SKIPPED" } else { "START" };
        self.line(&format!("STEP {step} {state}: {title}"));
        !skipped
    }

    /// Asks for the app at `index` of [`APPS`] with a playing item, and checks that the
    /// device reports that app. Returns `None` when the part is skipped.
    async fn want_app(&mut self, index: usize, part: &str) -> Res<Option<Client>> {
        let app = APPS[index];
        let mut note = String::new();
        loop {
            let key = ask(&format!(
                "{note}DO NOW: on the TV, open {} and start playback. Wait until it plays.\n\n\
                 KEYS: Enter = it plays now. s + Enter = skip this part. f + Enter = go on \
                 with what plays now.",
                APP_HINTS[index]
            ))
            .await;
            if key == "s" {
                self.line(&format!("PART SKIPPED: {part} in {app}"));
                return Ok(None);
            }
            let client = self.ensure().await?;
            let (found, state) = {
                let np = client.now_playing().borrow().clone();
                (np.app, np.state)
            };
            if key == "f" || is_app(index, found.as_deref()) {
                self.line(&format!(
                    "PART START: {part} in {app}, device reports {found:?}, forced {}",
                    key == "f"
                ));
                return Ok(Some(client));
            }
            note = format!(
                "NOT READY: the TV reports the app {found:?} with the state {state:?}. That \
                 is not {app}.\n\n"
            );
        }
    }

    /// Asks the maintainer to act by hand and waits for Enter.
    async fn by_hand(&self, action: &str) {
        let note = ask(&format!(
            "DO NOW: {action}\n\nKEYS: Enter = done. A note can be typed before Enter."
        ))
        .await;
        self.line(&format!("BY HAND: {action} Note: {note}"));
    }

    /// Asks a question about what the screen showed and saves the answer.
    async fn answer(&self, question: &str) {
        let answer = ask(&format!(
            "QUESTION: {question}\n\n\
             KEYS: y + Enter = yes. n + Enter = no. Or type what happened, then Enter."
        ))
        .await;
        self.line(&format!("QUESTION: {question} ANSWER: {answer}"));
    }

    /// The paths of the Opus file and the PCM file of step 6. Makes the files that were not
    /// given with `say` and `afconvert`.
    fn voice_files(&self) -> Res<(String, String)> {
        let run = |program: &str, args: &[&str]| -> Res<()> {
            let status = std::process::Command::new(program).args(args).status()?;
            if status.success() {
                Ok(())
            } else {
                Err(format!("{program} failed: {status}").into())
            }
        };
        let wav = match &self.wav {
            Some(path) => path.clone(),
            None => {
                let path = format!("{}.voice.wav", self.results);
                run("say", &["-o", &path, "--data-format=LEI16@16000", QUESTION])?;
                path
            }
        };
        let caf = match &self.caf {
            Some(path) => path.clone(),
            None => {
                let path = format!("{}.voice.caf", self.results);
                run(
                    "afconvert",
                    &["-f", "caff", "-d", "opus@16000", "-c", "1", &wav, &path],
                )?;
                path
            }
        };
        Ok((caf, wav))
    }

    /// Holds Siri, sends the question and releases Siri. `opus` sends the packets of the Opus
    /// file with `send`; otherwise the samples of the PCM file go to `push_pcm`.
    async fn siri(&self, client: &Client, path: &str, opus: bool) -> Res<()> {
        let file = std::fs::read(path)?;
        let name = if opus { "Siri send" } else { "Siri push_pcm" };
        let packets = if opus {
            caf::packets(&file)?
        } else {
            Vec::new()
        };
        let samples: Vec<i16> = if opus {
            Vec::new()
        } else {
            wav::pcm(&file)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b))
                .collect()
        };
        let count = if opus {
            packets.len()
        } else {
            samples.len().div_ceil(FRAMES)
        };

        self.open(name);
        let mut siri = match client.start_siri().await {
            Ok(siri) => siri,
            Err(err) => {
                self.line(&format!("RESULT start_siri: Err({err:?})"));
                self.done(name).await;
                return Ok(());
            }
        };
        self.line(&format!(
            "RESULT start_siri: Ok, sending {count} packets of 20 ms"
        ));
        let mut interval = tokio::time::interval(Duration::from_millis(20));
        let mut failed = None;
        for i in 0..count {
            interval.tick().await;
            let result = if opus {
                siri.send(packets[i].to_vec()).await
            } else {
                let end = samples.len().min((i + 1) * FRAMES);
                siri.push_pcm(&samples[i * FRAMES..end]).await
            };
            if let Err(err) = result {
                failed = Some((i, err));
                break;
            }
        }
        self.line(&format!("RESULT {name}: first failed packet {failed:?}"));
        let result = siri.finish().await;
        self.line(&format!("RESULT Siri finish: {result:?}"));
        self.line("listening for the answer");
        tokio::time::sleep(SIRI_ANSWER).await;
        self.done(name).await;
        Ok(())
    }

    /// Logs and removes the collected keyboard messages.
    fn keyboard(&self, label: &str) {
        let mut log = lock(&self.log);
        let messages = std::mem::take(&mut log.keyboard);
        log.line(&format!("KEYBOARD {label}: {} messages", messages.len()));
        for message in messages {
            log.line(&format!("KEYBOARD   {message}"));
        }
    }

    /// Logs the message types, the largest message, the queue answers and the messages with
    /// an identifier that arrived outside a call of the probe.
    fn summary(&self) {
        let mut log = lock(&self.log);
        log.line("SUMMARY of this run (all connections)");
        let types: Vec<String> = log
            .types
            .iter()
            .map(|(kind, count)| format!("{} x {count}", type_name(*kind)))
            .collect();
        log.line(&format!("SUMMARY received types: {}", types.join(", ")));
        let (size, kind) = log.largest;
        log.line(&format!(
            "SUMMARY largest received message: payload {size} B, {}",
            type_name(kind)
        ));
        let queue = log.queue.join("; ");
        log.line(&format!("SUMMARY queue answers: {queue}"));
        let stray = log.stray.clone();
        log.line(&format!(
            "SUMMARY messages with an identifier outside a call of the probe: {}",
            stray.len()
        ));
        for message in stray {
            log.line(&format!("SUMMARY   {message}"));
        }
    }
}

async fn step_connect(probe: &mut Probe) -> Res<()> {
    probe.close().await;
    if !probe.connect().await {
        return Err("connect failed".into());
    }
    let client = probe.client()?;
    let idle = probe.idle;
    say(&format!(
        "Connected. Now the probe waits {} s. Do nothing, do not touch the remote.",
        idle.as_secs()
    ));
    probe.line(&format!("IDLE: no call for {} s", idle.as_secs()));
    match tokio::time::timeout(idle, client.closed()).await {
        Ok(err) => probe.line(&format!("IDLE: the connection CLOSED: {err:?}")),
        Err(_) => probe.line(&format!(
            "IDLE: no close in {} s, connected {}",
            idle.as_secs(),
            client.is_connected()
        )),
    }
    probe.summary();
    Ok(())
}

async fn step_now_playing(probe: &mut Probe) -> Res<()> {
    for (index, app) in APPS.into_iter().enumerate() {
        let Some(client) = probe.want_app(index, "now playing").await? else {
            continue;
        };
        say("The probe reads the item and sends next track. Watch the TV.");
        probe.item(&client, app).await;
        probe
            .cmd("command(NextTrack)", client.command(Command::NextTrack))
            .await;
        probe
            .by_hand(&format!(
                "look at the TV. If {app} still plays the same item, start another item in \
                 the same app with the remote. If it plays a new item, do nothing."
            ))
            .await;
        say("The probe reads the item, then pauses and plays. Watch the TV.");
        probe
            .item(&client, &format!("{app}, after the change"))
            .await;
        probe
            .cmd("command(Pause)", client.command(Command::Pause))
            .await;
        probe
            .cmd("command(Play)", client.command(Command::Play))
            .await;
        probe
            .answer(&format!(
                "{app}: did playback pause and then play again on the TV?"
            ))
            .await;
    }
    Ok(())
}

async fn step_background(probe: &mut Probe) -> Res<()> {
    let Some(client) = probe.want_app(1, "paused app in the background").await? else {
        return Ok(());
    };
    say("The probe pauses the song.");
    probe.item(&client, "before the pause").await;
    probe
        .cmd("command(Pause)", client.command(Command::Pause))
        .await;
    drop(client);
    probe
        .by_hand(
            "press the TV button (Home) on the remote of the TV until the Home Screen shows. \
             Do not start anything.",
        )
        .await;
    say("The probe closes the connection and connects again.");
    probe.close().await;
    if !probe.connect().await {
        return Err("connect failed".into());
    }
    let client = probe.client()?;
    let present = client.now_playing().borrow().title.is_some();
    probe.line(&format!(
        "CHECK the paused item is in the first now playing value: {present}"
    ));
    Ok(())
}

/// The commands of step 4 for the app at `index` of [`APPS`].
async fn commands(probe: &Probe, client: &Client, index: usize) {
    probe
        .cmd("command(Pause)", client.command(Command::Pause))
        .await;
    probe
        .cmd("command(Play)", client.command(Command::Play))
        .await;
    probe
        .cmd("command(NextTrack)", client.command(Command::NextTrack))
        .await;
    probe
        .cmd(
            "command(PreviousTrack)",
            client.command(Command::PreviousTrack),
        )
        .await;
    probe.cmd("seek(60.0)", client.seek(60.0)).await;
    probe.cmd("skip(10.0)", client.skip(10.0)).await;
    probe.cmd("skip(-10.0)", client.skip(-10.0)).await;

    // A listed rate other than normal speed, or 2.0 when the app lists none.
    let rate = {
        let np = client.now_playing().borrow().clone();
        np.supported_rates
            .iter()
            .copied()
            .find(|r| *r > 1.0)
            .unwrap_or(2.0)
    };
    probe
        .cmd(
            &format!("set_playback_rate({rate})"),
            client.set_playback_rate(rate),
        )
        .await;
    probe
        .cmd(
            "command(Play), back to normal speed",
            client.command(Command::Play),
        )
        .await;

    if index == 0 {
        languages(probe, client).await;
    }
    if index == 1 {
        probe
            .cmd("set_shuffle(Songs)", client.set_shuffle(ShuffleMode::Songs))
            .await;
        probe
            .cmd("set_shuffle(Off)", client.set_shuffle(ShuffleMode::Off))
            .await;
        probe
            .cmd("set_repeat(All)", client.set_repeat(RepeatMode::All))
            .await;
        probe
            .cmd("set_repeat(Off)", client.set_repeat(RepeatMode::Off))
            .await;
        probe
            .cmd("play_queue_item(0)", client.play_queue_item(0))
            .await;
    }

    let np = client.now_playing().borrow().clone();
    if np.listed(Command::LikeTrack) == Some(true) {
        probe.cmd("set_liked(true)", client.set_liked(true)).await;
        probe.cmd("set_liked(false)", client.set_liked(false)).await;
    } else {
        probe.line("NOT LISTED LikeTrack: set_liked not sent");
    }
    match np.rating_range {
        Some((_, max)) if np.listed(Command::RateTrack) == Some(true) => {
            probe
                .cmd(&format!("set_rating({max})"), client.set_rating(max))
                .await;
        }
        _ => probe.line("NOT LISTED RateTrack: set_rating not sent"),
    }
}

/// Changes the audio language and back, then turns subtitles on and off.
async fn languages(probe: &Probe, client: &Client) {
    let np = client.now_playing().borrow().clone();
    let current = np.audio_language.as_ref();
    match np.audio_languages.iter().find(|o| Some(*o) != current) {
        Some(other) => {
            let name = format!("enable_language(audio {:?})", other.language_tag);
            probe.cmd(&name, client.enable_language(other)).await;
            if let Some(current) = current {
                let name = format!("enable_language(audio {:?}), back", current.language_tag);
                probe.cmd(&name, client.enable_language(current)).await;
            }
        }
        None => probe.line("NOT LISTED a second audio language: enable_language not sent"),
    }
    match np.subtitle_languages.first() {
        Some(option) => {
            let name = format!("enable_language(subtitles {:?})", option.language_tag);
            probe.cmd(&name, client.enable_language(option)).await;
            probe
                .cmd("disable_subtitles", client.disable_subtitles())
                .await;
        }
        None => probe.line("NOT LISTED subtitles: enable_language not sent"),
    }
}

async fn step_commands(probe: &mut Probe) -> Res<()> {
    for (index, app) in APPS.into_iter().enumerate() {
        match index {
            0 => say(
                "\nFor the TV app: pick an item with more than one audio language and with \
                 subtitles, if there is one.",
            ),
            1 => say("\nFor Music: pick a playlist or an album with several songs."),
            _ => {}
        }
        let Some(client) = probe.want_app(index, "commands").await? else {
            continue;
        };
        say(
            "The probe sends many commands, each named below. It takes 1 to 2 minutes. \
             Watch the TV and do not touch the remote.",
        );
        probe.item(&client, app).await;
        commands(probe, &client, index).await;
        probe
            .answer(&format!(
                "{app}: did the TV react to the commands (pause, play, seek, skip)? If one \
                 named above did nothing, type its name."
            ))
            .await;
    }
    Ok(())
}

async fn step_volume(probe: &mut Probe) -> Res<()> {
    let client = probe.ensure().await?;
    say("The probe changes the volume a little and sets it back. Listen.");
    probe.volume(&client);
    let level = client.volume().borrow().level;
    // A small step away from the level, so the change shows but is not loud.
    let target = level.map_or(0.3, |l| if l > 0.5 { l - 0.05 } else { l + 0.05 });
    let name = format!("set_volume({target})");
    probe.cmd(&name, client.set_volume(target)).await;
    probe.volume(&client);
    if let Some(level) = level {
        let name = format!("set_volume({level}), back");
        probe.cmd(&name, client.set_volume(level)).await;
        probe.volume(&client);
    }
    probe.answer("Did the volume change for a moment?").await;
    say("The probe mutes. Listen.");
    probe.cmd("set_muted(true)", client.set_muted(true)).await;
    probe.volume(&client);
    probe.answer("Did the sound stop?").await;
    say("The probe ends the mute. Listen.");
    probe.cmd("set_muted(false)", client.set_muted(false)).await;
    probe.volume(&client);
    probe.answer("Is the sound on now?").await;
    Ok(())
}

async fn step_siri(probe: &mut Probe) -> Res<()> {
    let (caf, wav) = match probe.voice_files() {
        Ok(files) => files,
        Err(err) => {
            probe.line(&format!("STEP 6 NOT RUN: no voice files: {err}"));
            say(&format!("Step 6 not run: no voice files: {err}"));
            return Ok(());
        }
    };
    for (round, (name, path, opus)) in [("send", caf, true), ("push_pcm", wav, false)]
        .into_iter()
        .enumerate()
    {
        let key = ask(&format!(
            "Siri, try {} of 2.\n\n\
             DO NOW: go to the Home Screen of the TV. Siri must not be open.\n\n\
             KEYS: Enter = the Home Screen shows. s + Enter = skip this try.",
            round + 1
        ))
        .await;
        if key == "s" {
            probe.line(&format!("PART SKIPPED: Siri with {name}"));
            continue;
        }
        probe.line(&format!("PART START: Siri with {name}"));
        say(&format!(
            "The probe holds Siri and sends the spoken question \"{QUESTION}\". Watch the \
             TV for about 15 s."
        ));
        let client = probe.ensure().await?;
        probe.siri(&client, &path, opus).await?;
        probe
            .answer(&format!(
                "{name}: did Siri open on the TV and answer the question \"{QUESTION}\"?"
            ))
            .await;
    }
    Ok(())
}

async fn step_keyboard(probe: &mut Probe) -> Res<()> {
    probe.ensure().await?;
    // The answer to GET_KEYBOARD_SESSION arrives right after each connect.
    tokio::time::sleep(SETTLE).await;
    probe.keyboard("since the start of the run, the answers to GET_KEYBOARD_SESSION included");
    probe
        .by_hand(
            "with the remote of the TV, type three letters into the search field. Then press \
             Back (or Menu) one time to leave the search screen.",
        )
        .await;
    tokio::time::sleep(SETTLE).await;
    probe.keyboard("while the text field was used");
    probe
        .answer("Did the three letters show in the search field?")
        .await;
    Ok(())
}

async fn step_close(probe: &mut Probe) -> Res<()> {
    probe.ensure().await?;
    for round in 1..=5 {
        probe.line(&format!("ROUND {round} of 5: close, then connect at once"));
        probe.close().await;
        probe.connect().await;
    }
    probe.line("SEND drop of the last clone, without close");
    let start = Instant::now();
    drop(probe.client.take());
    // The message task ends when the connection is closed.
    let ended = match probe.tasks.first_mut() {
        Some(task) => tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .is_ok(),
        None => false,
    };
    probe.line(&format!(
        "RESULT drop: connection closed {ended}, {} ms",
        start.elapsed().as_millis()
    ));
    probe.close().await;
    probe.connect().await;
    Ok(())
}

async fn step_sizes(probe: &mut Probe) -> Res<()> {
    let client = probe.ensure().await?;
    probe.item(&client, "sizes").await;
    probe.cmd("refresh", client.refresh()).await;
    Ok(())
}

async fn run(probe: &mut Probe) -> Res<()> {
    let idle = probe.idle.as_secs();
    if probe
        .start(
            1,
            "connect and stay idle",
            &format!(
                "nothing. The TV must be on. The probe connects and then waits {idle} s. \
                 Do not use the TV or its remote in that time."
            ),
        )
        .await
    {
        step_connect(probe).await?;
    }
    if probe
        .start(
            2,
            "now playing in three apps",
            "nothing yet. The step asks for three apps, one after the other: the Apple TV \
             app, Music, and an app that is not from Apple.",
        )
        .await
    {
        step_now_playing(probe).await?;
    }
    if probe
        .start(
            3,
            "a paused app in the background",
            "nothing yet. The step asks for a song in Music, pauses it and then asks for \
             a press of Home.",
        )
        .await
    {
        step_background(probe).await?;
    }
    if probe
        .start(
            4,
            "commands in three apps",
            "nothing yet. The step asks for the same three apps again and sends many \
             commands in each.",
        )
        .await
    {
        step_commands(probe).await?;
    }
    if probe
        .start(
            5,
            "volume and mute",
            "make sure that an app plays sound on the TV.",
        )
        .await
    {
        step_volume(probe).await?;
    }
    if probe
        .start(
            6,
            "Siri over MRP, with send and with push_pcm",
            "nothing yet. Siri must be on in the settings of the TV. The step asks for \
             the Home Screen two times.",
        )
        .await
    {
        step_siri(probe).await?;
    }
    if probe
        .start(
            7,
            "keyboard messages",
            "on the TV, open the Search of the Apple TV app (or of another app), so that \
             the search field with its letters shows. Do not type yet.",
        )
        .await
    {
        step_keyboard(probe).await?;
    }
    if probe
        .start(
            8,
            "close and connect again, five times, then a drop",
            "nothing. The probe closes and connects several times. It takes a few \
             seconds.",
        )
        .await
    {
        step_close(probe).await?;
    }
    if probe
        .start(
            9,
            "sizes (a note, the step cannot fail)",
            "start a song in Music, in a playlist or an album with several songs.",
        )
        .await
    {
        step_sizes(probe).await?;
    }
    probe.line("DONE");
    Ok(())
}

/// The value of the option `name`, for example `--steps`.
fn option<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let at = args.iter().position(|a| a == name)?;
    args.get(at + 1).map(String::as_str)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Res<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: mrp_ios_probe <ip> <credentials file> <label> <results file> \
                 [--steps 4,5] [--idle 600] [--caf file] [--wav file]";
    let [ip, credentials, label, results, ..] = args.as_slice() else {
        return Err(usage.into());
    };
    let credentials = credentials::load(credentials)?;
    let steps: Vec<u32> = match option(&args, "--steps") {
        Some(list) => list
            .split(',')
            .map(|s| s.trim().parse().map_err(|_| "bad --steps"))
            .collect::<Result<_, _>>()?,
        None => (1..=STEPS).collect(),
    };
    let idle = match option(&args, "--idle") {
        Some(seconds) => seconds.parse().map_err(|_| "bad --idle")?,
        None => 600,
    };

    let mdns = host::mdns_addr(ip).ok_or("bad address")?;
    let mut options = ScanOptions::default();
    if mdns.is_ipv6() {
        options.bind = (std::net::Ipv6Addr::UNSPECIFIED, 0).into();
    }
    options.targets = vec![mdns];
    let devices = scan(&options).await?;
    let device = devices.first().ok_or("device not found")?;
    let addr = Endpoints::from(device)
        .airplay
        .ok_or("no AirPlay service")?;

    let file = File::options().create(true).append(true).open(results)?;
    let log = Log {
        file,
        types: BTreeMap::new(),
        largest: (0, 0),
        queue: Vec::new(),
        keyboard: Vec::new(),
        recent: Vec::new(),
        stray: Vec::new(),
        call: None,
    };
    let mut probe = Probe {
        addr,
        credentials,
        log: Arc::new(Mutex::new(log)),
        client: None,
        tasks: Vec::new(),
        conn: 0,
        steps,
        idle: Duration::from_secs(idle),
        caf: option(&args, "--caf").map(str::to_owned),
        wav: option(&args, "--wav").map(str::to_owned),
        results: results.clone(),
    };
    probe.line(&format!(
        "mrp_ios_probe, run {label}, {}, steps {:?}, idle {idle} s",
        stamp().0,
        probe.steps
    ));

    let result = run(&mut probe).await;
    if let Err(err) = &result {
        probe.line(&format!("STOPPED: {err}"));
        say(&format!("\nSTOPPED: {err}"));
    }
    probe.close().await;
    probe.summary();
    println!("\nResults: {results}");
    result
}
