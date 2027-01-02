//! Find an Apple TV, connect with Companion and MRP, and send a command.
//!
//! ```text
//! cargo run --example remote -- <credentials file> <command> [device name or IP]
//! ```
//!
//! Without a name the first Apple TV found is used. A link-local IPv6 address
//! needs the interface index, for example `fe80::1%4`. Commands: `up`, `down`,
//! `left`, `right`, `select`, `menu`, `home`, `top_menu`, `guide`, `control_center`, `play`,
//! `pause`, `toggle`, `next`, `previous`, `stop`, `on`, `off`, `power` (print the power state),
//! `seek=<s>`, `skip=<s>`, `volume=<0..1>`, `launch=<bundle id>`, `artwork=<file>`, `watch`,
//! `text` (print the text of the focused text field), `text_field` (print its text before and
//! after the cursor, its title and its secure flag), `text=<text>`, `append=<text>`,
//! `delete=<count>` (delete characters before the cursor), `clear_text`,
//! `swipe_up`, `swipe_down`, `swipe_left`, `swipe_right`, `progress`,
//! `volume` (print volume and mute), `watch_volume`, `mute`, `unmute`, `page_up`, `page_down`,
//! `mute_key`, `power_key`, `screensaver`, `siri`, `tap`,
//! `speed=<rate>`, `rate=<rating>`, `like`, `unlike`, `dislike`, `undislike`, `accounts`,
//! `account=<id>`, `app_switcher`, `context_menu`, `double_tap=<key>` (key name from this list, for
//! example `home`), `hold=<key>,<s>` (hold a key for some seconds),
//! `key=<key>,<s>` (key down, wait some seconds, key up, with separate events),
//! `swipe=<x1>,<y1>,<x2>,<y2>,<ms>` (0.0 to 1.0, duration in ms),
//! `swipe_dir=<up|down|left|right>,<distance>,<ms>` (distance in touch areas, 0.0 to 8.0),
//! `touch=<x>,<y>,<began|moved|stationary|ended|canceled>` (one touch event, 0.0 to 1.0),
//! `ff=<s>` and `rw=<s>` (fast forward or rewind for some seconds),
//! `ff_companion=<s>`, `rw_companion=<s>`, `ff_mrp=<s>`, `rw_mrp=<s>` (the same with one protocol
//! only), `shuffle`, `repeat` (next mode), `shuffle=<off|songs|albums>`, `repeat=<off|one|all>`,
//! `info` (print all now playing fields), `device_info` (print the MRP device info),
//! `outputs=<uid>,...` (set the output devices), `languages` (list with tags), `audio=<tag>`,
//! `subtitles=<tag>` (for example `sv`), `subtitles_off`, `captions` (the captions toggle),
//! `queue`, `play_item=<n>` (number from `queue`),
//! `music=<start>,<album id>,<song id>,...` (plays Apple Music songs from the song with the index
//! `start`; the album id 0 means no album),
//! `chapters`, `next_chapter`, `previous_chapter`,
//! `siri=<file.caf>` (ask Siri with 16 kHz mono Opus audio), `siri_pcm=<file.wav>` (ask Siri with
//! 16-bit 16 kHz mono PCM, feature `opus`), `siri_mrp_pcm=<file.wav>` (the same over MRP).
//! `watch` prints changes until the connection ends or Ctrl+C.
//! `progress` prints the position every second and marks updates from the device.
//! Set `RUST_LOG=ratv=debug` to see which protocols connect.

#[path = "common/caf.rs"]
mod caf;
#[path = "common/credentials.rs"]
mod credentials;
#[path = "common/host.rs"]
mod host;
#[cfg(feature = "opus")]
#[path = "common/wav.rs"]
mod wav;

use std::time::{Duration, SystemTime};

use ratv::companion::{MediaControl, TouchPhase};
use ratv::discovery::{Device, ScanOptions, scan};
use ratv::mrp::{self, RepeatMode, ShuffleMode};
use ratv::{AppleTv, ClientOptions, Endpoints, Key, SwipeDirection};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let credentials = credentials::load(args.first().ok_or("missing credentials file")?)?;
    let command = args.get(1).ok_or("missing command")?.as_str();
    let wanted = args.get(2);

    let device = find_device(wanted.map(String::as_str)).await?;
    let endpoints = Endpoints::from(&device);
    println!(
        "{}: companion {:?}, airplay {:?}",
        device.name(),
        endpoints.companion,
        endpoints.airplay
    );

    let tv = AppleTv::connect(&endpoints, &credentials, &ClientOptions::default()).await?;
    println!(
        "connected: companion {}, mrp {}",
        tv.companion().is_some(),
        tv.mrp().is_some()
    );
    // `ff_*`, `rw_*`, `hold=` and `key=` do not use the playback calls of
    // `AppleTv`, which wait for the app's command list by themselves. Apps may
    // ignore commands sent before it.
    if ["ff_", "rw_", "hold=", "key="]
        .iter()
        .any(|p| command.starts_with(p))
    {
        let _ = details(&tv, |n| !n.commands.is_empty()).await;
    }

    // Close also after a failed command.
    let result = run(&tv, command).await;
    let closed = tv.close().await;
    result?;
    closed?;
    Ok(())
}

/// Runs one command.
async fn run(tv: &AppleTv, command: &str) -> Result<(), Box<dyn std::error::Error>> {
    if let Some((from, to)) = command.strip_prefix("swipe_").and_then(swipe_points) {
        tv.swipe(from, to, Duration::from_millis(200)).await?;
        return Ok(());
    }
    let key = key(command);
    match (key, command) {
        (Some(k), _) => tv.press(k).await?,
        (None, "play") => tv.play().await?,
        (None, "pause") => tv.pause().await?,
        (None, "toggle") => {
            println!("power state before: {:?}", tv.last_power_state());
            tv.play_pause().await?;
        }
        (None, "power") => println!(
            "power state: last {:?}, fetched {:?}",
            tv.last_power_state(),
            tv.power_state().await?
        ),
        (None, "next") => tv.next().await?,
        (None, "previous") => tv.previous().await?,
        (None, "stop") => tv.stop().await?,
        (None, "accounts") => {
            for a in tv.accounts().await? {
                println!("{}\t{}", a.id, a.name);
            }
        }
        (None, "like") => tv.set_liked(true).await?,
        (None, "unlike") => tv.set_liked(false).await?,
        (None, "dislike") => tv.set_disliked(true).await?,
        (None, "undislike") => tv.set_disliked(false).await?,
        (None, "shuffle") => tv.cycle_shuffle().await?,
        (None, "repeat") => tv.cycle_repeat().await?,
        (None, "info") => info(tv).await?,
        (None, "device_info") => println!(
            "{:#?}",
            tv.mrp()
                .ok_or(ratv::Error::NotConnected(ratv::Protocol::Mrp))?
                .device_info()
        ),
        (None, "languages") => print_languages(tv).await?,
        (None, "subtitles_off") => subtitles_off(tv).await?,
        (None, "queue") => print_queue(tv).await?,
        (None, "chapters") => {
            for c in details(tv, |n| !n.chapters.is_empty()).await?.chapters {
                println!("{:?}\t{:?}\t{:?}", c.start, c.duration, c.title);
            }
        }
        (None, "next_chapter") => {
            // Chapters arrive shortly after connect.
            details(tv, |n| !n.chapters.is_empty()).await?;
            tv.next_chapter().await?;
        }
        (None, "previous_chapter") => {
            details(tv, |n| !n.chapters.is_empty()).await?;
            tv.previous_chapter().await?;
        }
        (None, "app_switcher") => tv.app_switcher().await?,
        (None, "context_menu") => tv.context_menu().await?,
        (None, "control_center") => tv.control_center().await?,
        (None, "on") => tv.turn_on().await?,
        (None, "off") => tv.turn_off().await?,
        (None, "watch") => watch(tv).await?,
        (None, "progress") => progress(tv).await?,
        (None, "volume") => print_volume(tv, false).await?,
        (None, "watch_volume") => print_volume(tv, true).await?,
        (None, "mute") => tv.set_muted(true).await?,
        (None, "captions") => tv.toggle_captions().await?,
        (None, "unmute") => tv.set_muted(false).await?,
        (None, "text") => println!("{:?}", tv.text().await?),
        (None, "text_field") => match tv.text_field().await? {
            Some(field) => println!(
                "before {:?}, after {:?}, title {:?}, secure {:?}",
                field.text_before, field.text_after, field.title, field.secure
            ),
            None => println!("None"),
        },
        (None, "clear_text") => tv.clear_text().await?,
        (None, _) => run_value(tv, command).await?,
    }
    Ok(())
}

/// Keeps the connection open while Siri answers. Closing it earlier can
/// stop the answer on tvOS 27.2.1.
async fn wait_for_answer() {
    println!("done, waiting 20 s for the answer");
    tokio::time::sleep(Duration::from_secs(20)).await;
}

/// Sends a CAF file to Siri, one packet every 20 ms.
async fn ask_siri(tv: &AppleTv, path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let file = tokio::fs::read(path).await?;
    let packets = caf::packets(&file)?;
    let mut siri = tv.start_siri().await?;
    println!("pressed, sending {} packets", packets.len());
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    for packet in packets {
        tick.tick().await;
        siri.send(packet).await?;
    }
    siri.finish().await?;
    wait_for_answer().await;
    Ok(())
}

/// Sends a WAV file to Siri as PCM, 100 ms every 100 ms. With `mrp`, over MRP.
#[cfg(feature = "opus")]
async fn ask_siri_pcm(
    tv: &AppleTv,
    path: &str,
    mrp: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let file = tokio::fs::read(path).await?;
    let samples: Vec<i16> = wav::pcm(&file)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b))
        .collect();
    let mut siri = if mrp {
        let client = tv
            .mrp()
            .ok_or(ratv::Error::NotConnected(ratv::Protocol::Mrp))?;
        ratv::Siri::Mrp(client.start_siri().await?)
    } else {
        tv.start_siri().await?
    };
    let protocol = match siri {
        ratv::Siri::Companion(_) => "Companion",
        ratv::Siri::Mrp(_) => "MRP",
        _ => "unknown",
    };
    println!("pressed ({protocol}), sending {} samples", samples.len());
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    for chunk in samples.chunks(1600) {
        tick.tick().await;
        siri.push_pcm(chunk).await?;
    }
    siri.finish().await?;
    wait_for_answer().await;
    Ok(())
}

/// Runs a `name=value` command.
async fn run_value(tv: &AppleTv, command: &str) -> Result<(), Box<dyn std::error::Error>> {
    let value = |prefix: &str| command.strip_prefix(prefix);
    if let Some(v) = value("seek=") {
        tv.seek(v.parse()?).await?;
    } else if let Some(v) = value("skip=") {
        tv.skip(v.parse()?).await?;
    } else if let Some(v) = value("volume=") {
        tv.set_volume(v.parse()?).await?;
    } else if let Some(v) = value("account=") {
        tv.switch_account(v).await?;
    } else if let Some(v) = value("speed=") {
        tv.set_playback_rate(v.parse()?).await?;
    } else if let Some(v) = value("rate=") {
        tv.set_rating(v.parse()?).await?;
    } else if let Some(v) = value("ff=") {
        let time = seconds(v)?;
        scrub(tv, true, time).await?;
    } else if let Some(v) = value("rw=") {
        let time = seconds(v)?;
        scrub(tv, false, time).await?;
    } else if let Some(v) = value("shuffle=") {
        tv.set_shuffle(ShuffleMode::from_str_name(&capitalize(v)).ok_or("bad mode")?)
            .await?;
    } else if let Some(v) = value("repeat=") {
        tv.set_repeat(RepeatMode::from_str_name(&capitalize(v)).ok_or("bad mode")?)
            .await?;
    } else if let Some(v) = value("play_item=") {
        play_item(tv, v.parse()?).await?;
    } else if let Some(v) = value("music=") {
        play_music(tv, v).await?;
    } else if let Some(v) = value("audio=") {
        enable_language(tv, false, v).await?;
    } else if let Some(v) = value("subtitles=") {
        enable_language(tv, true, v).await?;
    } else if let Some(v) = value("outputs=") {
        set_outputs(tv, v).await?;
    } else if let Some(v) = value("swipe=") {
        swipe(tv, v).await?;
    } else {
        return run_input_value(tv, command).await;
    }
    Ok(())
}

/// Runs the other `name=value` commands: keys, scrubs over one protocol,
/// touch, text, apps, artwork and Siri.
async fn run_input_value(tv: &AppleTv, command: &str) -> Result<(), Box<dyn std::error::Error>> {
    let value = |prefix: &str| command.strip_prefix(prefix);
    if let Some(v) = value("hold=") {
        let (k, s) = v.split_once(',').ok_or("expected hold=<key>,<s>")?;
        let k = key(k).ok_or("unknown key")?;
        let time = seconds(s)?;
        tv.hold(k, time).await?;
    } else if let Some(v) = value("key=") {
        let (k, s) = v.split_once(',').ok_or("expected key=<key>,<s>")?;
        let k = key(k).ok_or("unknown key")?;
        let wait = seconds(s)?;
        if let Err(err) = tv.key(k, true).await {
            // The device may have the key down anyway.
            let _ = tv.key(k, false).await;
            return Err(err.into());
        }
        tokio::time::sleep(wait).await;
        tv.key(k, false).await?;
    } else if let Some(v) = value("ff_companion=") {
        let time = seconds(v)?;
        scrub_companion(tv, true, time).await?;
    } else if let Some(v) = value("rw_companion=") {
        let time = seconds(v)?;
        scrub_companion(tv, false, time).await?;
    } else if let Some(v) = value("ff_mrp=") {
        let time = seconds(v)?;
        scrub_mrp(tv, true, time).await?;
    } else if let Some(v) = value("rw_mrp=") {
        let time = seconds(v)?;
        scrub_mrp(tv, false, time).await?;
    } else if let Some(v) = value("double_tap=") {
        tv.double_tap(key(v).ok_or("unknown key")?).await?;
    } else if command == "tap" {
        tv.tap().await?;
    } else if let Some(v) = value("swipe_dir=") {
        swipe_direction(tv, v).await?;
    } else if let Some(v) = value("touch=") {
        touch(tv, v).await?;
    } else if let Some(v) = value("text=") {
        tv.set_text(v).await?;
    } else if let Some(v) = value("append=") {
        tv.append_text(v).await?;
    } else if let Some(v) = value("delete=") {
        tv.delete_text(v.parse()?).await?;
    } else if let Some(v) = value("launch=") {
        tv.launch_app(v).await?;
    } else if let Some(path) = value("artwork=") {
        save_artwork(tv, path).await?;
    } else if let Some(path) = value("siri=") {
        ask_siri(tv, path).await?;
    } else if let Some((path, mrp)) = value("siri_pcm=")
        .map(|p| (p, false))
        .or_else(|| value("siri_mrp_pcm=").map(|p| (p, true)))
    {
        #[cfg(feature = "opus")]
        ask_siri_pcm(tv, path, mrp).await?;
        #[cfg(not(feature = "opus"))]
        return Err(format!("siri_pcm needs feature opus, not {path} {mrp}").into());
    } else {
        return Err(format!("unknown command {command}").into());
    }
    Ok(())
}

/// Plays Apple Music songs. `list` is `<start>,<album id>,<song id>,...`;
/// the album id 0 means no album. Prints the time and the result of the
/// call, and the title after 3 s.
async fn play_music(tv: &AppleTv, list: &str) -> Result<(), Box<dyn std::error::Error>> {
    let numbers = list
        .split(',')
        .map(str::parse)
        .collect::<Result<Vec<u64>, _>>()?;
    let [start, album, ids @ ..] = &numbers[..] else {
        return Err("expected <start>,<album id>,<song id>,...".into());
    };
    let mut songs = mrp::AppleMusicSongs::new(ids);
    songs.album = (*album != 0).then_some(*album);
    songs.start = usize::try_from(*start)?;
    let at = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?;
    let begin = std::time::Instant::now();
    let result = tv.play_apple_music_songs(&songs).await;
    println!(
        "play_apple_music_songs at {:.3}: {} songs, start {start}, {:.1} s, {result:?}",
        at.as_secs_f64(),
        ids.len(),
        begin.elapsed().as_secs_f64()
    );
    result?;
    tokio::time::sleep(Duration::from_secs(3)).await;
    println!("after:  {:?}", details(tv, |_| true).await?.title);
    Ok(())
}

/// Plays up next item `index` and prints the title before and after.
async fn play_item(tv: &AppleTv, index: usize) -> Result<(), Box<dyn std::error::Error>> {
    let np = details(tv, |n| !n.up_next.is_empty()).await?;
    println!("before: {:?}", np.title);
    let next = np.up_next.get(index).ok_or("no such item")?;
    println!("expect: {:?}", next.title);
    tv.play_queue_item(index).await?;
    tokio::time::sleep(Duration::from_secs(3)).await;
    println!("after:  {:?}", details(tv, |_| true).await?.title);
    Ok(())
}

/// Enables the audio or subtitle language with tag `tag`.
async fn enable_language(
    tv: &AppleTv,
    subtitles: bool,
    tag: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let np = details(tv, |n| !n.audio_languages.is_empty()).await?;
    let list = if subtitles {
        &np.subtitle_languages
    } else {
        &np.audio_languages
    };
    let option = list
        .iter()
        .find(|o| o.language_tag() == tag)
        .ok_or("no such language")?;
    print_languages_now(tv, "before").await?;
    println!(
        "enable: {} ({})",
        option.display_name(),
        option.language_tag()
    );
    tv.enable_language(option).await?;
    tokio::time::sleep(Duration::from_secs(3)).await;
    print_languages_now(tv, "after").await?;
    Ok(())
}

/// A time in seconds as a `Duration`. Fails if it is negative, not a number
/// or too large.
fn seconds(s: &str) -> Result<Duration, Box<dyn std::error::Error>> {
    Ok(Duration::try_from_secs_f64(s.parse()?)?)
}

/// Fast forwards, or rewinds, for `time`.
async fn scrub(tv: &AppleTv, forward: bool, time: Duration) -> Result<(), ratv::Error> {
    if forward {
        tv.begin_fast_forward().await?;
    } else {
        tv.begin_rewind().await?;
    }
    tokio::time::sleep(time).await;
    if forward {
        tv.end_fast_forward().await
    } else {
        tv.end_rewind().await
    }
}

/// Fast forward or rewind for `time` with MRP commands.
async fn scrub_mrp(tv: &AppleTv, forward: bool, time: Duration) -> Result<(), ratv::Error> {
    let m = tv
        .mrp()
        .ok_or(ratv::Error::NotConnected(ratv::Protocol::Mrp))?;
    let (begin, end) = if forward {
        (mrp::Command::BeginFastForward, mrp::Command::EndFastForward)
    } else {
        (mrp::Command::BeginRewind, mrp::Command::EndRewind)
    };
    m.command(begin).await?;
    tokio::time::sleep(time).await;
    m.command(end).await
}

/// Fast forward or rewind for `time` with Companion media controls.
async fn scrub_companion(tv: &AppleTv, forward: bool, time: Duration) -> Result<(), ratv::Error> {
    let c = tv
        .companion()
        .ok_or(ratv::Error::NotConnected(ratv::Protocol::Companion))?;
    let (begin, end) = if forward {
        (MediaControl::FastForwardBegin, MediaControl::FastForwardEnd)
    } else {
        (MediaControl::RewindBegin, MediaControl::RewindEnd)
    };
    c.media(begin).await?;
    tokio::time::sleep(time).await;
    c.media(end).await
}

/// `off` to `Off`.
fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map_or_default(|f| f.to_uppercase().chain(c).collect())
}

/// Prints audio and subtitle languages with their tags.
async fn print_languages(tv: &AppleTv) -> Result<(), Box<dyn std::error::Error>> {
    let np = details(tv, |n| !n.audio_languages.is_empty()).await?;
    let name = |o: &mrp::LanguageOption| format!("{} ({})", o.display_name(), o.language_tag());
    for (i, o) in np.audio_languages.iter().enumerate() {
        println!("a{i}\t{}", name(o));
    }
    for (i, o) in np.subtitle_languages.iter().enumerate() {
        println!("s{i}\t{}", name(o));
    }
    println!("current audio {:?}", np.audio_language.as_ref().map(name));
    println!(
        "current subtitles {:?}",
        np.subtitle_language.as_ref().map(name)
    );
    Ok(())
}

/// Turns off the current subtitles.
async fn subtitles_off(tv: &AppleTv) -> Result<(), Box<dyn std::error::Error>> {
    details(tv, |n| !n.audio_languages.is_empty()).await?;
    print_languages_now(tv, "before").await?;
    tv.disable_subtitles().await?;
    tokio::time::sleep(Duration::from_secs(3)).await;
    print_languages_now(tv, "after").await?;
    Ok(())
}

/// Prints the current audio and subtitle language as the device reports them.
async fn print_languages_now(tv: &AppleTv, label: &str) -> Result<(), Box<dyn std::error::Error>> {
    let np = details(tv, |_| true).await?;
    let name = |o: &mrp::LanguageOption| format!("{} ({})", o.display_name(), o.language_tag());
    println!(
        "{label}: audio {:?}, subtitles {:?}",
        np.audio_language.as_ref().map(name),
        np.subtitle_language.as_ref().map(name)
    );
    Ok(())
}

/// Prints the items after the current one.
async fn print_queue(tv: &AppleTv) -> Result<(), Box<dyn std::error::Error>> {
    let np = details(tv, |n| !n.up_next.is_empty()).await?;
    for (i, item) in np.up_next.iter().enumerate() {
        println!(
            "{i}\t{}\t{}",
            item.title.as_deref().unwrap_or("-"),
            item.artist.as_deref().unwrap_or("-")
        );
    }
    Ok(())
}

/// Now playing once `ready` is true, or after 3 s.
async fn details(
    tv: &AppleTv,
    ready: impl Fn(&mrp::NowPlaying) -> bool,
) -> Result<mrp::NowPlaying, Box<dyn std::error::Error>> {
    let mut np = tv.now_playing();
    let _ = tokio::time::timeout(Duration::from_secs(3), np.wait_for(ready)).await;
    Ok(np.borrow().clone())
}

/// Prints all now playing fields once the device has sent them.
async fn info(tv: &AppleTv) -> Result<(), Box<dyn std::error::Error>> {
    let mut np = tv.now_playing();
    let _ = tokio::time::timeout(Duration::from_secs(3), np.wait_for(|n| n.title.is_some())).await;
    println!("{:#?}", *np.borrow());
    Ok(())
}

async fn save_artwork(tv: &AppleTv, path: &str) -> Result<(), Box<dyn std::error::Error>> {
    // The device sends the image only after it has sent the now playing state.
    let mut rx = tv.now_playing();
    let wait = rx.wait_for(|np| np.artwork_id.is_some());
    if let Ok(np) = tokio::time::timeout(Duration::from_secs(3), wait).await {
        println!("url: {}", opt(np?.artwork_url_sized(600, 600)));
    }
    match tv.artwork(512, 0).await? {
        Some(art) => {
            tokio::fs::write(path, &art.data).await?;
            println!(
                "{} bytes, {}, {}x{}",
                art.data.len(),
                art.mime_type.as_deref().unwrap_or("unknown type"),
                opt(art.width),
                opt(art.height),
            );
        }
        None => println!("no artwork"),
    }
    Ok(())
}

async fn watch(tv: &AppleTv) -> Result<(), Box<dyn std::error::Error>> {
    let mut rx = tv.now_playing();
    // Print the current state first, then every change.
    rx.mark_changed();
    while rx.changed().await.is_ok() {
        let np = rx.borrow_and_update();
        println!(
            "{} | {} | {} | {}/{} s | artwork {} | rates {:?} liked {} rating {:?}",
            np.state.map_or("-", |s| s.as_str_name()),
            np.title.as_deref().unwrap_or("-"),
            np.artist.as_deref().unwrap_or("-"),
            opt(np.position_at(SystemTime::now()).map(f64::round)),
            opt(np.duration.map(f64::round)),
            np.artwork_id.as_deref().unwrap_or("-"),
            np.supported_rates,
            opt(np.liked),
            np.rating_range,
        );
    }
    println!("disconnected");
    Ok(())
}

/// The device with this name or IP, else the first Apple TV found.
async fn find_device(wanted: Option<&str>) -> Result<Device, Box<dyn std::error::Error>> {
    let mut options = ScanOptions::default();
    let target = wanted.and_then(host::mdns_addr);
    if let Some(addr) = target {
        // An IPv6 target needs an IPv6 socket.
        if addr.is_ipv6() {
            options.bind = (std::net::Ipv6Addr::UNSPECIFIED, 0).into();
        }
        options.targets = vec![addr];
    }
    // Device IPv4 addresses are plain IPv4, so IPv4-mapped input matches
    // after `to_canonical`.
    let wanted_ip = target.map(|a| a.ip().to_canonical());
    let devices = scan(&options).await?;
    let device = devices
        .into_iter()
        .find(|d| {
            wanted.map_or_else(
                || d.model().is_some_and(|m| m.starts_with("AppleTV")),
                |w| d.name() == w || d.addresses.iter().any(|a| Some(a.ip) == wanted_ip),
            )
        })
        .ok_or("device not found")?;
    Ok(device)
}

async fn progress(tv: &AppleTv) -> Result<(), Box<dyn std::error::Error>> {
    let mut rx = tv.now_playing();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        // `*` marks a state update from the device; other lines are computed locally.
        let mark = tokio::select! {
            _ = tick.tick() => ' ',
            r = rx.changed() => {
                if r.is_err() {
                    println!("disconnected");
                    return Ok(());
                }
                '*'
            }
        };
        let np = rx.borrow_and_update();
        println!(
            "{mark} {} {:.1}/{} s rate {}",
            np.state.map_or("-", |s| s.as_str_name()),
            np.position_at(SystemTime::now()).unwrap_or(f64::NAN),
            opt(np.duration.map(f64::round)),
            opt(np.rate),
        );
    }
}

async fn swipe(tv: &AppleTv, v: &str) -> Result<(), Box<dyn std::error::Error>> {
    let n: Vec<f64> = v.split(',').map(str::parse).collect::<Result<_, _>>()?;
    let [x1, y1, x2, y2, ms] = n[..] else {
        return Err("expected swipe=<x1>,<y1>,<x2>,<y2>,<ms>".into());
    };
    let time = Duration::try_from_secs_f64(ms / 1000.0)?;
    tv.swipe((x1, y1), (x2, y2), time).await?;
    Ok(())
}

async fn swipe_direction(tv: &AppleTv, v: &str) -> Result<(), Box<dyn std::error::Error>> {
    let expected = "expected swipe_dir=<direction>,<distance>,<ms>";
    let mut parts = v.split(',');
    let direction = match parts.next() {
        Some("up") => SwipeDirection::Up,
        Some("down") => SwipeDirection::Down,
        Some("left") => SwipeDirection::Left,
        Some("right") => SwipeDirection::Right,
        _ => return Err(expected.into()),
    };
    let n: Vec<f64> = parts.map(str::parse).collect::<Result<_, _>>()?;
    let [distance, ms] = n[..] else {
        return Err(expected.into());
    };
    let time = Duration::try_from_secs_f64(ms / 1000.0)?;
    tv.swipe_direction(direction, distance, time).await?;
    Ok(())
}

/// Sends one touch event over Companion.
async fn touch(tv: &AppleTv, v: &str) -> Result<(), Box<dyn std::error::Error>> {
    let expected = "expected touch=<x>,<y>,<phase>";
    let mut parts = v.splitn(3, ',');
    let (Some(x), Some(y), Some(phase)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(expected.into());
    };
    let phase = match phase {
        "began" => TouchPhase::Began,
        "moved" => TouchPhase::Moved,
        "stationary" => TouchPhase::Stationary,
        "ended" => TouchPhase::Ended,
        "canceled" => TouchPhase::Canceled,
        _ => return Err(expected.into()),
    };
    let client = tv.companion().ok_or("needs Companion")?;
    client.touch(x.parse()?, y.parse()?, phase).await?;
    Ok(())
}

async fn set_outputs(tv: &AppleTv, uids: &str) -> Result<(), Box<dyn std::error::Error>> {
    let uids: Vec<&str> = uids.split(',').collect();
    tv.mrp()
        .ok_or(ratv::Error::NotConnected(ratv::Protocol::Mrp))?
        .set_outputs(&uids)
        .await?;
    // The new group arrives in a device info update.
    tokio::time::sleep(Duration::from_secs(3)).await;
    print_volume(tv, false).await
}

/// Prints the volume once, or every change with `watch`.
async fn print_volume(tv: &AppleTv, watch: bool) -> Result<(), Box<dyn std::error::Error>> {
    let mut rx = tv
        .volume()
        .ok_or(ratv::Error::NotConnected(ratv::Protocol::Mrp))?;
    // The initial values arrive shortly after connect. Availability comes last.
    let wait = rx.wait_for(|v| v.available.is_some());
    let _ = tokio::time::timeout(Duration::from_secs(2), wait).await;
    loop {
        let v = rx.borrow_and_update().clone();
        println!(
            "level {} muted {} available {} capabilities {}",
            opt(v.level),
            opt(v.muted),
            opt(v.available),
            opt(v.capabilities.map(|c| c.0)),
        );
        for o in &v.outputs {
            println!(
                "  output {} ({}): volume {} muted {}",
                o.name,
                o.uid,
                opt(o.volume),
                opt(o.muted)
            );
        }
        if !watch || rx.changed().await.is_err() {
            return Ok(());
        }
    }
}

/// Key for a command name.
fn key(command: &str) -> Option<Key> {
    match command {
        "up" => Some(Key::Up),
        "down" => Some(Key::Down),
        "left" => Some(Key::Left),
        "right" => Some(Key::Right),
        "select" => Some(Key::Select),
        "menu" => Some(Key::Menu),
        "home" => Some(Key::Home),
        "top_menu" => Some(Key::TopMenu),
        "guide" => Some(Key::Guide),
        "page_up" => Some(Key::PageUp),
        "page_down" => Some(Key::PageDown),
        "mute_key" => Some(Key::Mute),
        "power_key" => Some(Key::Power),
        "screensaver" => Some(Key::Screensaver),
        "siri" => Some(Key::Siri),
        _ => None,
    }
}

/// Formats a value, or `-` if missing.
fn opt<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map_or_else(|| "-".to_owned(), |v| v.to_string())
}

/// Start and end of a swipe in a direction, in 0.0 to 1.0 coordinates.
fn swipe_points(direction: &str) -> Option<((f64, f64), (f64, f64))> {
    Some(match direction {
        "up" => ((0.5, 0.7), (0.5, 0.3)),
        "down" => ((0.5, 0.3), (0.5, 0.7)),
        "left" => ((0.7, 0.5), (0.3, 0.5)),
        "right" => ((0.3, 0.5), (0.7, 0.5)),
        _ => return None,
    })
}
