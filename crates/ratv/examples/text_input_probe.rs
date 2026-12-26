//! Guided device probe for text input as the iPhone remote sends it: `text`, `text_field`,
//! `set_text`, `append_text`, `delete_text`, `clear_text` and the text events.
//!
//! ```text
//! cargo run -p ratv --example text_input_probe \
//!     --features companion,mrp,discovery,sensitive-logs -- <credentials file> <ip> [recheck]
//! ```
//!
//! The probe runs the same 11 steps two times: in a search field and in a password field.
//! Each step says what to prepare and what to watch, and waits for Enter (`s` and Enter skips
//! the step). It then sends its calls, reads the field back, checks the result, and asks what
//! the TV shows. The screen shows only the prompts and one PASS or FAIL line per step.
//!
//! With the word `recheck` after the address, the probe runs 4 other steps (R1 to R4) in the
//! search field of the TV app: the text of the field right after the connect, a delete on the
//! keyboard of the TV, and the text that the device reports after `delete_text`.
//!
//! Results go to `docs/handover-files/text-probe/results-library.txt`, and the messages
//! (`tracing` at trace level) to `results-library.log` in the same folder. Both files hold the
//! text of the fields. Do not commit them.

// A test tool: lints that only matter for library code are off.
#![allow(clippy::pedantic, clippy::nursery)]

#[path = "common/credentials.rs"]
mod credentials;
#[path = "common/host.rs"]
mod host;

use std::fs::File;
use std::io::Write as _;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ratv::companion::Event;
use ratv::discovery::{ScanOptions, scan};
use ratv::{AppleTv, ClientOptions, Endpoints, Error};
use tokio::sync::broadcast::{Receiver, error::RecvError};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

const STEPS: u32 = 11;
/// Number of steps of the recheck mode.
const RECHECK_STEPS: u32 = 4;
const DIR: &str = "docs/handover-files/text-probe";
/// Time between a change and the read that checks it.
const SETTLE: Duration = Duration::from_millis(500);
/// Longest wait for an event that follows an action of the owner.
const EVENT_WAIT: Duration = Duration::from_secs(60);
/// Longest wait for the event of a delete on the keyboard of the TV.
const DELETE_WAIT: Duration = Duration::from_secs(30);
const KEYS: &str = "Enter = run the step. s + Enter = skip the step.";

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

/// Writes a line to the results file only, with the time of day (UTC).
fn detail(file: &Mutex<File>, text: &str) {
    if let Ok(mut file) = file.lock() {
        let _ = writeln!(file, "{}  {text}", stamp().1);
    }
}

/// What a read must give.
enum Expect<'a> {
    /// A field has focus and its text is one of these.
    Text(&'a [&'a str]),
    /// A field has focus, with any text.
    Field,
    /// No field has focus.
    NoField,
}

struct Probe {
    tv: AppleTv,
    file: Arc<Mutex<File>>,
    /// Name of the field kind of the running part.
    part: &'static str,
    /// True in the recheck mode.
    recheck: bool,
    /// Result of each step, in run order.
    summary: Vec<String>,
}

impl Probe {
    fn detail(&self, text: &str) {
        detail(&self.file, text);
    }

    /// A new receiver of the Companion events.
    fn events(&self) -> Receiver<Event> {
        self.tv
            .companion()
            .expect("checked after the connect")
            .events()
    }

    /// Says what the step needs and waits for Enter. Returns false when the step is skipped.
    async fn start(&mut self, step: u32, title: &str, body: &str) -> bool {
        let part = self.part;
        let head = if self.recheck {
            format!("STEP R{step} of {RECHECK_STEPS} (recheck, search field)")
        } else {
            format!("STEP {step} of {STEPS} ({part} field)")
        };
        let key = ask(&format!("{head}: {title}\n{body}\n{KEYS}")).await;
        let skipped = key == "s";
        let state = if skipped { "SKIPPED" } else { "START" };
        self.detail(&format!("STEP {step} ({part}) {state}: {title}"));
        if skipped {
            self.summary.push(format!("{part} step {step}: skipped"));
        }
        !skipped
    }

    /// Prints and stores the result of a step.
    fn finish(&mut self, step: u32, pass: bool) {
        self.finish_as(step, if pass { "PASS" } else { "FAIL" });
    }

    /// Prints and stores the result line of a step.
    fn finish_as(&mut self, step: u32, result: &str) {
        let line = format!("{} step {step}: {result}", self.part);
        println!("{line}");
        self.detail(&format!("RESULT {line}"));
        self.summary.push(line);
    }

    /// Logs a text call with the time before it was sent. Returns true when it succeeded.
    fn sent(&self, time: &str, name: &str, result: &Result<(), Error>) -> bool {
        if let Ok(mut file) = self.file.lock() {
            let _ = writeln!(file, "{time}  CALL {name}: {result:?}");
        }
        result.is_ok()
    }

    async fn set(&self, text: &str) -> bool {
        let time = stamp().1;
        let result = self.tv.set_text(text).await;
        self.sent(&time, &format!("set_text({text:?})"), &result)
    }

    async fn append(&self, text: &str) -> bool {
        let time = stamp().1;
        let result = self.tv.append_text(text).await;
        self.sent(&time, &format!("append_text({text:?})"), &result)
    }

    async fn delete(&self, count: u32) -> bool {
        let time = stamp().1;
        let result = self.tv.delete_text(count).await;
        self.sent(&time, &format!("delete_text({count})"), &result)
    }

    async fn clear(&self) -> bool {
        let time = stamp().1;
        let result = self.tv.clear_text().await;
        self.sent(&time, "clear_text()", &result)
    }

    /// Waits a short time, reads `text` and `text_field`, and checks them against `expect`.
    /// Returns the result of the check and the text that was read.
    async fn read(&self, expect: Expect<'_>) -> (bool, Option<String>) {
        tokio::time::sleep(SETTLE).await;
        let text = self.tv.text().await;
        self.detail(&format!("CALL text(): {text:?}"));
        let field = self.tv.text_field().await;
        self.detail(&format!("CALL text_field(): {field:?}"));
        if let Ok(Some(field)) = &field {
            self.detail(&format!(
                "FIELD text_before {:?}, text_after {:?}, title {:?}, secure {:?}",
                field.text_before, field.text_after, field.title, field.secure
            ));
        }
        // `text` is the text before the cursor followed by the text after it.
        let same = match (&text, &field) {
            (Ok(Some(text)), Ok(Some(field))) => {
                *text == format!("{}{}", field.text_before, field.text_after)
            }
            (Ok(None), Ok(None)) => true,
            _ => false,
        };
        let (wanted, fits) = match (&expect, &text) {
            (Expect::Text(texts), Ok(Some(text))) => {
                (format!("one of {texts:?}"), texts.contains(&text.as_str()))
            }
            (Expect::Text(texts), _) => (format!("one of {texts:?}"), false),
            (Expect::Field, text) => ("a field".to_owned(), matches!(text, Ok(Some(_)))),
            (Expect::NoField, text) => ("no field".to_owned(), matches!(text, Ok(None))),
        };
        let pass = same && fits;
        self.detail(&format!(
            "CHECK expected {wanted}, read {text:?}, text and text_field agree: {same}: {}",
            if pass { "PASS" } else { "FAIL" }
        ));
        (pass, text.ok().flatten())
    }

    /// Asks what the owner saw, saves the answer and returns it.
    async fn answer(&self, question: &str) -> String {
        let answer = ask(&format!("{question} Type it and press Enter.")).await;
        self.detail(&format!("QUESTION: {question}"));
        self.detail(&format!("ANSWER: {answer}"));
        answer
    }

    /// Says what the owner does next and waits for Enter.
    async fn enter(&self, next: &str) {
        ask(&format!("Next: {next} Do not do it yet.\nEnter = go on.")).await;
    }

    /// Asks what the field on the TV shows.
    async fn shown(&self) {
        self.answer(
            "What text does the field on the TV show now? (Password field: say how many \
             dots or characters. Empty field: type \"empty\".)",
        )
        .await;
    }

    /// Tells the owner to act and waits for `want`, at most for `limit`. Returns false when it
    /// did not come in time.
    async fn wait_event(
        &self,
        events: &mut Receiver<Event>,
        action: &str,
        want: Event,
        limit: Duration,
    ) -> bool {
        println!("\n{action} The probe waits up to {} s.", limit.as_secs());
        self.detail(&format!("WAIT for {want:?}"));
        let found = tokio::time::timeout(limit, async {
            loop {
                match events.recv().await {
                    Ok(event) if event == want => break true,
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => break false,
                }
            }
        })
        .await
        .unwrap_or(false);
        self.detail(&format!("WAIT for {want:?}: found {found}"));
        found
    }

    /// Tells the owner to leave `screen` with the Back button, waits for the stop event, then
    /// tells the owner to open it again and waits for the start event. Returns true when both
    /// events came.
    async fn leave_and_open(&self, screen: &str) -> bool {
        self.enter(&format!(
            "leave the {screen} with the Back button of the remote."
        ))
        .await;
        let mut events = self.events();
        let stopped = self
            .wait_event(
                &mut events,
                &format!("NOW leave the {screen} with the Back button of the remote."),
                Event::TextInputStopped,
                EVENT_WAIT,
            )
            .await;
        self.enter(&format!(
            "open the {screen} again, so that the field has focus."
        ))
        .await;
        let started = self
            .wait_event(
                &mut events,
                &format!("NOW open the {screen} again, so that the field has focus."),
                Event::TextInputStarted,
                EVENT_WAIT,
            )
            .await;
        stopped && started
    }

    /// Runs the steps of the recheck mode, in the search field of the TV app.
    async fn recheck(&mut self) {
        self.part = "recheck";
        self.recheck = true;
        const SCREEN: &str = "Search screen of the TV app";

        // R1: the state right after the connect, before any action.
        self.detail("STEP 1 (recheck) START: read right after the connect");
        let text = self.tv.text().await;
        let field = match self.tv.text_field().await {
            Ok(Some(field)) => format!(
                "text_before {:?}, text_after {:?}, title {:?}, secure {:?}",
                field.text_before, field.text_after, field.title, field.secure
            ),
            other => format!("{other:?}"),
        };
        self.detail(&format!("CALL text(): {text:?}"));
        self.detail(&format!("CALL text_field(): {field}"));
        self.answer(
            "STEP R1: What text does the search field on the TV show right now? (type it, or \
             'empty', or 'no field' if Search is not open)",
        )
        .await;
        self.finish_as(1, &format!("INFO text {text:?}, text_field {field}"));

        if self
            .start(
                2,
                "type and delete on the TV keyboard",
                "Prepare: open Search in the TV app, so that the search field has focus. Do \
                 not type yet.\n\
                 The step: after Enter, the probe tells you to type the two letters a and b \
                 with the keyboard on the TV, and waits for the change events. After one \
                 more Enter, it tells you to delete ONE letter with the delete key of the \
                 keyboard on the TV, and waits for a change event.\n\
                 Watch: the text in the field on the TV.",
            )
            .await
        {
            let (_, before) = self.read(Expect::Field).await;
            let wanted = before.unwrap_or_default().chars().count() + 2;
            let mut events = self.events();
            println!(
                "\nNOW type the two letters a and b with the keyboard on the TV. The probe \
                 waits up to 60 s."
            );
            // Counts the change events until the text has two more characters.
            let mut changes = 0;
            let typed = tokio::time::timeout(EVENT_WAIT, async {
                loop {
                    match events.recv().await {
                        Ok(Event::TextInputChanged) => {
                            changes += 1;
                            self.detail(&format!("CHANGE EVENT {changes} while typing"));
                            let text = self.tv.text().await.ok().flatten().unwrap_or_default();
                            if text.chars().count() >= wanted {
                                break true;
                            }
                        }
                        Ok(_) | Err(RecvError::Lagged(_)) => {}
                        Err(RecvError::Closed) => break false,
                    }
                }
            })
            .await
            .unwrap_or(false);
            self.detail(&format!(
                "TYPED: {changes} change events, two more characters: {typed}"
            ));
            self.read(Expect::Field).await;

            self.enter("delete ONE letter with the delete key of the keyboard on the TV.")
                .await;
            let mut events = self.events();
            let event = self
                .wait_event(
                    &mut events,
                    "NOW delete ONE letter with the delete key of the keyboard on the TV.",
                    Event::TextInputChanged,
                    DELETE_WAIT,
                )
                .await;
            let (_, read) = self.read(Expect::Field).await;
            let shown = self
                .answer("What text does the search field on the TV show now? (type it, or 'empty')")
                .await;
            let shown = if shown == "empty" { "" } else { shown.as_str() };
            let same = read.as_deref() == Some(shown);
            let result = match (event, same) {
                (true, true) => "PASS",
                (false, true) => "FAIL (no change event for the delete)",
                (true, false) => "FAIL (the read text differs from the answer)",
                (false, false) => {
                    "FAIL (no change event for the delete, and the read text differs from the \
                     answer)"
                }
            };
            self.detail(&format!(
                "CHECK delete event {event}, read {read:?}, answer {shown:?}"
            ));
            self.finish_as(2, result);
        }

        if self
            .start(
                3,
                "delete an emoji, read the text that the device reports",
                "Prepare: Search in the TV app is open and the search field has focus.\n\
                 The step: sets \"ok\" followed by one smiley emoji and deletes the last \
                 character. After your answer, the probe tells you to leave the Search \
                 screen with the Back button of the remote and to open Search again. It \
                 then reads the text that the device reports: it must be \"ok\".\n\
                 Watch: the text in the field on the TV.",
            )
            .await
        {
            let sent = self.set("ok\u{1F600}").await && self.delete(1).await;
            self.read(Expect::Text(&["ok"])).await;
            self.shown().await;
            let events = self.leave_and_open(SCREEN).await;
            let (pass, _) = self.read(Expect::Text(&["ok"])).await;
            self.finish(3, sent && events && pass);
        }

        if self
            .start(
                4,
                "delete all text on the TV keyboard, read the text that the device reports",
                "Prepare: Search in the TV app is open and the search field has focus.\n\
                 The step: after Enter, the probe tells you to delete all text with the \
                 delete key of the keyboard on the TV, then to leave the Search screen with \
                 the Back button of the remote and to open Search again. It then reads the \
                 text that the device reports: it must be empty.\n\
                 Watch: the text in the field on the TV.",
            )
            .await
        {
            ask(
                "NOW delete all text in the search field with the delete key of the keyboard \
                 on the TV.\nEnter = the field is empty.",
            )
            .await;
            self.detail("OWNER deleted all text on the TV keyboard");
            self.read(Expect::Field).await;
            let events = self.leave_and_open(SCREEN).await;
            let (pass, _) = self.read(Expect::Text(&[""])).await;
            self.shown().await;
            self.finish(4, events && pass);
        }
    }

    /// Runs the steps in one kind of field. `screen` is the screen that holds the field.
    async fn part(&mut self, open: &str, screen: &str) {
        if self
            .start(
                1,
                "read the empty field",
                &format!(
                    "Prepare: {open} The keyboard on the TV must be open and the field \
                     must be empty.\n\
                     The step: reads the text, the title and the secure flag of the field. \
                     It changes nothing.\n\
                     Watch: nothing changes on the TV."
                ),
            )
            .await
        {
            let (pass, _) = self.read(Expect::Text(&[""])).await;
            self.answer("What kind of field is it (which app, which screen, which field)?")
                .await;
            self.answer("Is the field empty? (yes or no)").await;
            self.finish(1, pass);
        }

        if self
            .start(
                2,
                "append \"abc\"",
                "Prepare: the same field, keyboard open, field empty.\n\
                 The step: adds the text \"abc\".\n\
                 Watch: the text in the field on the TV.",
            )
            .await
        {
            let sent = self.append("abc").await;
            let (pass, _) = self.read(Expect::Text(&["abc"])).await;
            self.shown().await;
            self.finish(2, sent && pass);
        }

        if self
            .start(
                3,
                "set \"hello\"",
                "Prepare: the same field, keyboard open.\n\
                 The step: replaces the text of the field with \"hello\".\n\
                 Watch: the text in the field on the TV.",
            )
            .await
        {
            let sent = self.set("hello").await;
            let (pass, _) = self.read(Expect::Text(&["hello"])).await;
            self.shown().await;
            self.finish(3, sent && pass);
        }

        if self
            .start(
                4,
                "delete 1 character",
                "Prepare: the same field, keyboard open.\n\
                 The step: sets \"hello\" and deletes the last character. The field must \
                 then hold \"hell\".\n\
                 Watch: the text in the field on the TV.",
            )
            .await
        {
            let sent = self.set("hello").await && self.delete(1).await;
            let (pass, _) = self.read(Expect::Text(&["hell"])).await;
            self.shown().await;
            self.finish(4, sent && pass);
        }

        if self
            .start(
                5,
                "set text with an emoji, delete 1",
                "Prepare: the same field, keyboard open.\n\
                 The step: sets \"ok\" followed by one smiley emoji and deletes the last \
                 character. The field must then hold \"ok\".\n\
                 Watch: the text in the field on the TV.",
            )
            .await
        {
            let sent = self.set("ok\u{1F600}").await && self.delete(1).await;
            let (pass, _) = self.read(Expect::Text(&["ok"])).await;
            self.shown().await;
            self.finish(5, sent && pass);
        }

        if self
            .start(
                6,
                "set an accented letter and a flag, delete 1 two times",
                "Prepare: the same field, keyboard open.\n\
                 The step: sets the letter e with an acute accent, followed by one flag \
                 emoji, and deletes the last character. The field must then hold only the \
                 accented letter. After your answer it deletes one more character. The \
                 field must then be empty.\n\
                 Watch: the text in the field on the TV after each delete.",
            )
            .await
        {
            let sent = self.set("e\u{301}\u{1F1F8}\u{1F1EA}").await && self.delete(1).await;
            let (first, _) = self.read(Expect::Text(&["e\u{301}"])).await;
            self.shown().await;
            let sent = sent && self.delete(1).await;
            let (second, _) = self.read(Expect::Text(&[""])).await;
            self.shown().await;
            self.finish(6, sent && first && second);
        }

        if self
            .start(
                7,
                "clear",
                "Prepare: the same field, keyboard open.\n\
                 The step: sets \"xyz\" and then clears the field. The field must then be \
                 empty.\n\
                 Watch: the text in the field on the TV.",
            )
            .await
        {
            let sent = self.set("xyz").await && self.clear().await;
            let (pass, _) = self.read(Expect::Text(&[""])).await;
            self.shown().await;
            self.finish(7, sent && pass);
        }

        if self
            .start(
                8,
                "two appends at the same time",
                "Prepare: the same field, keyboard open.\n\
                 The step: clears the field and sends two appends with no wait between \
                 them: \"12\" and \"34\". The field must then hold \"1234\" or \"3412\".\n\
                 Watch: the text in the field on the TV.",
            )
            .await
        {
            let cleared = self.clear().await;
            let time = stamp().1;
            let (a, b) = tokio::join!(self.tv.append_text("12"), self.tv.append_text("34"));
            let a = self.sent(&time, "append_text(\"12\"), joined", &a);
            let b = self.sent(&time, "append_text(\"34\"), joined", &b);
            let (pass, _) = self.read(Expect::Text(&["1234", "3412"])).await;
            self.shown().await;
            self.finish(8, cleared && a && b && pass);
        }

        if self
            .start(
                9,
                "type one letter on the TV",
                "Prepare: the same field, keyboard open. Do not type yet.\n\
                 The step: after Enter, the probe tells you to type ONE letter with the \
                 keyboard on the TV. It waits for the change event, reads the field, \
                 deletes the letter and reads again.\n\
                 Watch: your letter shows at the end of the text and then goes away.",
            )
            .await
        {
            let (_, before) = self.read(Expect::Field).await;
            let before = before.unwrap_or_default();
            let mut events = self.events();
            let found = self
                .wait_event(
                    &mut events,
                    "NOW type ONE letter with the keyboard on the TV.",
                    Event::TextInputChanged,
                    EVENT_WAIT,
                )
                .await;
            let (_, typed) = self.read(Expect::Field).await;
            let typed = typed.unwrap_or_default();
            // The letter is at the end: text changes only at the end of a tvOS field.
            let grown =
                typed.starts_with(&before) && typed.chars().count() == before.chars().count() + 1;
            self.detail(&format!(
                "CHECK expected {before:?} plus one letter, read {typed:?}: {}",
                if grown { "PASS" } else { "FAIL" }
            ));
            self.answer("Which letter did you type, and what text does the field show now?")
                .await;
            let sent = self.delete(1).await;
            let (pass, _) = self.read(Expect::Text(&[&before])).await;
            self.shown().await;
            self.finish(9, found && grown && sent && pass);
        }

        if self
            .start(
                10,
                "leave the screen of the field",
                &format!(
                    "Prepare: the same field, keyboard open. Do not leave it yet.\n\
                     The step: after Enter, the probe tells you to leave the {screen} with \
                     the Back button of the remote. Submit nothing. It waits for the stop \
                     event and reads: no field must have focus.\n\
                     Watch: the TV shows the screen before the {screen}."
                ),
            )
            .await
        {
            let mut events = self.events();
            let found = self
                .wait_event(
                    &mut events,
                    &format!("NOW leave the {screen} with the Back button of the remote."),
                    Event::TextInputStopped,
                    EVENT_WAIT,
                )
                .await;
            let (pass, _) = self.read(Expect::NoField).await;
            self.answer("Which screen does the TV show now?").await;
            self.finish(10, found && pass);
        }

        if self
            .start(
                11,
                "open the field again",
                &format!(
                    "Prepare: the TV does not show the {screen}. Do not open it yet.\n\
                     The step: after Enter, the probe tells you to open the {screen} again, \
                     so that the field has focus. It waits for the start event and reads \
                     the field.\n\
                     Watch: the TV shows the {screen} with the field."
                ),
            )
            .await
        {
            let mut events = self.events();
            let found = self
                .wait_event(
                    &mut events,
                    &format!("NOW open the {screen} again, so that the field has focus."),
                    Event::TextInputStarted,
                    EVENT_WAIT,
                )
                .await;
            let (pass, _) = self.read(Expect::Field).await;
            self.answer("Which field is open?").await;
            self.shown().await;
            self.finish(11, found && pass);
        }
    }

    /// Asks if a part runs. Returns false when the owner skips it.
    async fn part_start(&mut self, number: u32, part: &'static str, intro: &str) -> bool {
        self.part = part;
        let key = ask(&format!(
            "PART {number} of 2: {part} field, {STEPS} steps.\n{intro}\n\
             Enter = run this part. s + Enter = skip this part."
        ))
        .await;
        let skipped = key == "s";
        let state = if skipped { "SKIPPED" } else { "START" };
        self.detail(&format!("PART {number} ({part} field) {state}"));
        if skipped {
            self.summary.push(format!("{part} part: skipped"));
        }
        !skipped
    }
}

async fn run(probe: &mut Probe) {
    if probe
        .part_start(
            1,
            "search",
            "You will open a search field on the TV, for example Search in the TV app.",
        )
        .await
    {
        probe
            .part(
                "open a search field on the TV, for example Search in the TV app.",
                "Search screen",
            )
            .await;
    }

    if probe
        .part_start(
            2,
            "password",
            "WARNING: the probe types test text into a password field. The test texts are \
             harmless (\"abc\", \"hello\", \"1234\"). Submit NOTHING: never select Done, \
             Continue, Join or Sign In. Leave the field only with the Back button (Menu).\n\
             You will open a password field on the TV, for example in Settings: the \
             password dialog of a Wi-Fi network (Network > Wi-Fi > Other) or of an account.",
        )
        .await
    {
        probe
            .part(
                "open a password field on the TV, for example in Settings: the password \
                 dialog of a Wi-Fi network or of an account. Submit nothing.",
                "password dialog",
            )
            .await;
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let credentials = credentials::load(args.first().ok_or("missing credentials file")?)?;
    let addr = host::mdns_addr(args.get(1).ok_or("missing address")?).ok_or("bad address")?;
    let recheck = match args.get(2).map(String::as_str) {
        None => false,
        Some("recheck") => true,
        Some(_) => return Err("the third word must be recheck".into()),
    };

    std::fs::create_dir_all(DIR)?;
    let dir = std::fs::canonicalize(DIR)?;
    let (results, log) = (
        dir.join("results-library.txt"),
        dir.join("results-library.log"),
    );
    let open = |path: &std::path::Path| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    };
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new(
            "ratv=trace,ratv_companion=trace",
        ))
        .with_ansi(false)
        .with_writer(Mutex::new(open(&log)?))
        .init();
    let file = Arc::new(Mutex::new(open(&results)?));

    let mut options = ScanOptions::default();
    if addr.is_ipv6() {
        options.bind = (std::net::Ipv6Addr::UNSPECIFIED, 0).into();
    }
    options.targets = vec![addr];
    let devices = scan(&options).await?;
    let device = devices.first().ok_or("device not found")?;
    // Companion only, so the log file holds only its messages.
    let endpoints = Endpoints::new(Endpoints::from(device).companion, None);
    let tv = AppleTv::connect(&endpoints, &credentials, &ClientOptions::default()).await?;

    // Logs each event with its time, for the whole run.
    let mut events = tv.companion().ok_or("no Companion connection")?.events();
    let event_file = Arc::clone(&file);
    tokio::spawn(async move {
        loop {
            match events.recv().await {
                Ok(event) => detail(&event_file, &format!("EVENT {event:?}")),
                Err(RecvError::Lagged(n)) => detail(&event_file, &format!("EVENT missed {n}")),
                Err(RecvError::Closed) => break,
            }
        }
    });

    let mut probe = Probe {
        tv,
        file,
        part: "",
        recheck: false,
        summary: Vec::new(),
    };
    let date = stamp().0;
    probe.detail(&format!(
        "text_input_probe, {date}, sensitive-logs {}, recheck {recheck}",
        cfg!(feature = "sensitive-logs")
    ));

    if recheck {
        probe.recheck().await;
    } else {
        run(&mut probe).await;
    }
    let time = stamp().1;
    let closed = probe.tv.close().await;
    probe.sent(&time, "close()", &closed);
    probe.detail("SUMMARY");
    for line in &probe.summary {
        probe.detail(&format!("  {line}"));
    }
    probe.detail("DONE");

    println!("\nResults: {}", results.display());
    println!("Log:     {}", log.display());
    closed?;
    Ok(())
}
