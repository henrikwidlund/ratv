//! Now playing from MRP, made faster with Companion.
//!
//! MRP has the most data. Companion reports state changes about 0.5 s
//! earlier, and sends the artwork and whether subtitles are on.

use std::borrow::Cow;
use std::time::{Duration, SystemTime};

use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::companion;
use crate::mrp::{NowPlaying, PlaybackState, cocoa_time, position};

/// Which protocol changed a group of fields last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Source {
    #[default]
    Mrp,
    Companion,
}

/// Combines MRP and Companion now playing. Keeps the last values of each
/// side, so the side that changed last wins.
#[derive(Debug, Default)]
pub(crate) struct Merger {
    mrp_state: (Option<PlaybackState>, Option<f32>),
    mrp_app: Option<String>,
    companion_state: (Option<companion::PlaybackState>, Option<f32>),
    companion_title: Option<String>,
    mrp_position: (Option<f64>, Option<f64>),
    companion_position: (Option<f64>, Option<f64>),
    state_from: Source,
    position_from: Source,
    /// Which side changed last: the Companion state or title, or the MRP app.
    /// A Companion rate change alone does not count.
    app_from: Source,
    /// Companion has sent a state or a title.
    companion_seen: bool,
    /// The Companion value at the start is known, but MRP had no app yet.
    /// A first MRP app before this time is then older than the Companion
    /// value.
    first_mrp_app_old: Option<Instant>,
    /// Last merged (elapsed, timestamp, rate).
    last: (Option<f64>, Option<f64>, Option<f32>),
    /// Position fixed at a rate change that came without a new position.
    held: Option<(f64, f64)>,
    /// The last [`fields`](Self::fields) call set [`Fields::nothing_plays`].
    was_empty: bool,
    /// The last [`fields`](Self::fields) call had MRP data as the base.
    mrp_base: bool,
}

impl Merger {
    /// At the start, the Companion value is data from the device. It counts
    /// as newer than `mrp_app`, so an empty Companion value makes the merged
    /// value empty after Home.
    /// If MRP has no app yet, this also holds for the first MRP app, if it
    /// comes within [`FIRST_MRP_APP_WINDOW`].
    fn companion_known(&mut self, mrp_app: Option<&str>) {
        self.companion_known_late();
        self.mrp_app = mrp_app.map(str::to_owned);
        self.first_mrp_app_old = mrp_app
            .is_none()
            .then(|| Instant::now() + FIRST_MRP_APP_WINDOW);
    }

    /// Like [`companion_known`](Self::companion_known), for a first Companion
    /// value that comes later. Does not set the MRP app or start
    /// [`FIRST_MRP_APP_WINDOW`], so an MRP app that the merge has not handled
    /// yet is newer.
    const fn companion_known_late(&mut self) {
        self.companion_seen = true;
        self.app_from = Source::Companion;
    }

    /// Call when MRP closes. State and position then come from Companion, and
    /// a position held from MRP is dropped.
    const fn mrp_closed(&mut self) {
        self.state_from = Source::Companion;
        self.position_from = Source::Companion;
        self.held = None;
        self.last = (None, None, None);
        self.mrp_base = false;
    }
}

/// How long after the start the first MRP app counts as older than the
/// Companion value. MRP sends the app soon after connect.
const FIRST_MRP_APP_WINDOW: Duration = Duration::from_secs(2);

/// Fields that the merge sets on top of the MRP data. Small, so a
/// Companion change does not copy the whole [`NowPlaying`], except after an
/// empty value.
#[derive(Debug)]
pub(crate) struct Fields {
    state: Option<PlaybackState>,
    rate: Option<f32>,
    elapsed: Option<f64>,
    elapsed_timestamp: Option<f64>,
    duration: Option<f64>,
    artwork_data: Option<bytes::Bytes>,
    captions_enabled: Option<bool>,
    /// After Home, MRP may name an older app that plays nothing. When set,
    /// the merged value is empty and the other fields are not used.
    nothing_plays: bool,
    /// The merged value before this one was empty. The merged value then
    /// needs a copy of the base.
    after_empty: bool,
}

impl Fields {
    /// Sets the fields on `np`, which holds the data of the base. Returns
    /// true if something changed. Not for an empty merged value, see
    /// [`nothing_plays`](Self::nothing_plays).
    fn apply(&self, np: &mut NowPlaying) -> bool {
        let mut changed = false;
        changed |= set(&mut np.state, self.state);
        changed |= set(&mut np.rate, self.rate);
        changed |= set(&mut np.elapsed, self.elapsed);
        changed |= set(&mut np.elapsed_timestamp, self.elapsed_timestamp);
        changed |= set(&mut np.duration, self.duration);
        changed |= set(&mut np.captions_enabled, self.captions_enabled);
        if !same_image(np.artwork_data.as_ref(), self.artwork_data.as_ref()) {
            np.artwork_data.clone_from(&self.artwork_data);
            changed = true;
        }
        changed
    }
}

fn set<T: PartialEq>(field: &mut T, value: T) -> bool {
    if *field == value {
        return false;
    }
    *field = value;
    true
}

/// The image is usually the same buffer, so compare the address first.
fn same_image(a: Option<&bytes::Bytes>, b: Option<&bytes::Bytes>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => std::ptr::eq(&raw const a[..], &raw const b[..]) || a == b,
        (a, b) => a.is_none() && b.is_none(),
    }
}

impl Merger {
    /// MRP data, with state and position from Companion when Companion
    /// changed them last for the same item. Empty when nothing plays after
    /// Home. `now` is MRP time.
    #[cfg(test)]
    pub(crate) fn merge(
        &mut self,
        mrp: Option<&NowPlaying>,
        comp: &companion::NowPlaying,
        now: f64,
    ) -> NowPlaying {
        let mut np = mrp.cloned().unwrap_or_else(|| from_companion(comp));
        let fields = self.fields(&np, mrp.is_some(), comp, now);
        if fields.nothing_plays {
            return NowPlaying::default();
        }
        fields.apply(&mut np);
        np
    }

    /// The fields to set on `base`, the MRP data. Without an MRP value
    /// (`has_mrp` false), `base` is the Companion data. `now` is MRP time.
    pub(crate) fn fields(
        &mut self,
        base: &NowPlaying,
        has_mrp: bool,
        comp: &companion::NowPlaying,
        now: f64,
    ) -> Fields {
        // The base changes from Companion to MRP: a position from the
        // Companion base is not held on the MRP data.
        if has_mrp && !self.mrp_base {
            self.mrp_base = true;
            self.held = None;
            self.last = (None, None, None);
        }
        let old_position = (self.companion_position, self.mrp_position);
        let mut f = self.combine(base, has_mrp, comp);
        // Companion sends the new state about 0.4 s before the new rate.
        match f.state {
            Some(PlaybackState::Paused | PlaybackState::Stopped)
                if f.rate.is_some_and(|r| r != 0.0) =>
            {
                f.rate = Some(0.0);
            }
            Some(PlaybackState::Playing)
                if self.state_from == Source::Companion && f.rate == Some(0.0) =>
            {
                f.rate = Some(1.0);
            }
            _ => {}
        }
        // MRP shows playing at a fast forward or rewind speed as seeking.
        if f.state == Some(PlaybackState::Playing)
            && f.rate
                .is_some_and(|r| r != 0.0 && !base.is_playback_speed(r))
        {
            f.state = Some(PlaybackState::Seeking);
        }
        // A rate can change without a new position. The old position is then
        // wrong, so keep the position that was shown at the change.
        if old_position != (self.companion_position, self.mrp_position) {
            self.held = None;
        } else if f.rate != self.last.2
            && let (elapsed @ Some(_), ts @ Some(_), rate @ Some(_)) = self.last
        {
            // Bad but finite input can overflow. Then no position is held.
            self.held = position(elapsed, ts, rate, base.duration, now).map(|at| (at, now));
        }
        if let Some((elapsed, ts)) = self.held {
            f.elapsed = Some(elapsed);
            f.elapsed_timestamp = Some(ts);
        }
        // Nothing plays: no position to hold at a later rate change.
        if f.nothing_plays {
            self.held = None;
            self.last = (None, None, None);
        } else {
            self.last = (f.elapsed, f.elapsed_timestamp, f.rate);
        }
        f.after_empty = std::mem::replace(&mut self.was_empty, f.nothing_plays);
        f
    }

    fn combine(&mut self, mrp: &NowPlaying, has_mrp: bool, comp: &companion::NowPlaying) -> Fields {
        let comp_state = (comp.state, comp.rate);
        if comp_state != self.companion_state {
            if comp.state != self.companion_state.0 {
                self.app_from = Source::Companion;
            }
            self.companion_state = comp_state;
            self.state_from = Source::Companion;
        }
        if comp.title != self.companion_title {
            self.companion_title.clone_from(&comp.title);
            self.app_from = Source::Companion;
        }
        self.companion_seen |= comp.state.is_some() || comp.title.is_some();
        let comp_position = (comp.elapsed, comp.elapsed_timestamp);
        if comp_position != self.companion_position {
            self.companion_position = comp_position;
            self.position_from = Source::Companion;
        }
        // Without an MRP value, `mrp` is the Companion data and must not
        // count as an MRP change.
        if has_mrp {
            self.note_mrp(mrp);
        }

        let mut f = Fields {
            state: mrp.state,
            rate: mrp.rate,
            elapsed: mrp.elapsed,
            elapsed_timestamp: mrp.elapsed_timestamp,
            duration: mrp.duration,
            artwork_data: mrp.artwork_data.clone(),
            captions_enabled: mrp.captions_enabled,
            nothing_plays: false,
            after_empty: false,
        };
        if comp.title.is_some() && comp.title == mrp.title {
            f.artwork_data.clone_from(&comp.artwork);
            f.captions_enabled = comp.captions_enabled;
            if self.state_from == Source::Companion {
                if let Some(state) = comp.state {
                    f.state = state_of(state);
                }
                if comp.rate.is_some() {
                    f.rate = comp.rate;
                }
            }
            if self.position_from == Source::Companion && comp.elapsed.is_some() {
                f.elapsed = comp.elapsed;
                f.elapsed_timestamp = comp.elapsed_timestamp;
            }
        } else if has_mrp && mrp.title.is_none() {
            // After Home, MRP keeps an app that plays nothing, or names an
            // older app, and may keep parts of its last item. Nothing plays
            // when Companion stops, or when Companion, after it sent real
            // data, has no state and no title (idle on Home). Not when MRP
            // names a new app after that and this app plays.
            let mrp_plays = matches!(
                mrp.state,
                Some(PlaybackState::Playing | PlaybackState::Seeking)
            );
            let nothing_new = self.app_from == Source::Companion || !mrp_plays;
            f.nothing_plays = match comp.state {
                Some(companion::PlaybackState::Stopped) => nothing_new,
                None => self.companion_seen && comp.title.is_none() && nothing_new,
                Some(_) => false,
            };
        }
        f
    }

    /// Records which MRP values changed and makes MRP their source. A first
    /// app inside `first_mrp_app_old` does not change `app_from`.
    fn note_mrp(&mut self, mrp: &NowPlaying) {
        let mrp_state = (mrp.state, mrp.rate);
        if mrp_state != self.mrp_state {
            self.mrp_state = mrp_state;
            self.state_from = Source::Mrp;
        }
        // Another app is newer, also if its state is the same.
        if mrp.app != self.mrp_app {
            self.mrp_app.clone_from(&mrp.app);
            self.state_from = Source::Mrp;
            let old = self
                .first_mrp_app_old
                .take()
                .is_some_and(|until| Instant::now() < until);
            if !old {
                self.app_from = Source::Mrp;
            }
        }
        let mrp_position = (mrp.elapsed, mrp.elapsed_timestamp);
        if mrp_position != self.mrp_position {
            self.mrp_position = mrp_position;
            self.position_from = Source::Mrp;
        }
    }
}

fn from_companion(comp: &companion::NowPlaying) -> NowPlaying {
    let mut np = NowPlaying::default();
    np.app.clone_from(&comp.app);
    np.title.clone_from(&comp.title);
    np.state = comp.state.and_then(state_of);
    np.rate = comp.rate;
    np.duration = comp.duration;
    np.elapsed = comp.elapsed;
    np.elapsed_timestamp = comp.elapsed_timestamp;
    np.artwork_data.clone_from(&comp.artwork);
    np.captions_enabled = comp.captions_enabled;
    np
}

fn state_of(state: companion::PlaybackState) -> Option<PlaybackState> {
    PlaybackState::try_from(state.code()).ok()
}

/// Handle of the merge task: holds its known flag and stops the task when the
/// last [`AppleTv`](crate::AppleTv) clone is dropped.
#[derive(Debug)]
pub(crate) struct MergeTask {
    task: JoinHandle<()>,
    /// True while the merged value holds data from the device, see
    /// [`Known::is_known`]. Set after the merged value is sent. False after
    /// the task returns.
    known: watch::Receiver<bool>,
}

impl MergeTask {
    /// True while the merged value holds data from the device.
    pub(crate) fn is_known(&self) -> bool {
        *self.known.borrow()
    }

    /// Receiver for [`is_known`](Self::is_known). Closes when the task returns.
    pub(crate) fn known(&self) -> watch::Receiver<bool> {
        self.known.clone()
    }
}

impl Drop for MergeTask {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Starts a task that sends the merged now playing on each change.
/// `comp_known`: the Companion value is data from the device, see
/// [`Merger::companion_known`]. If not, the first Companion change is the
/// first data from the device, see [`Known::check`].
pub(crate) fn spawn(
    mut mrp: Option<watch::Receiver<NowPlaying>>,
    mut comp: watch::Receiver<companion::NowPlaying>,
    comp_known: bool,
) -> (watch::Receiver<NowPlaying>, MergeTask) {
    let mut merger = Merger::default();
    if comp_known && let Some(m) = &mrp {
        merger.companion_known(m.borrow().app.as_deref());
    }
    let mut known = Known {
        companion: comp_known,
        late: false,
        mrp: false,
    };
    let (tx, rx) = watch::channel(NowPlaying::default());
    let (known_tx, known_rx) = watch::channel(false);
    // Data of a closed client does not count. The task sees the close later.
    let comp_open = comp.has_changed().is_ok();
    // A first value that is not empty counts as a change.
    update(
        &mut merger,
        &tx,
        mrp.as_mut(),
        &mut comp,
        true,
        false,
        &mut known,
    );
    set_known(
        &known_tx,
        known.mrp || (known.companion && comp_open && !mrp_open(mrp.as_ref())),
    );
    known.late = true;
    let task = tokio::spawn(async move {
        loop {
            let mrp_changed = async {
                match &mut mrp {
                    Some(m) => m.changed().await.is_ok(),
                    None => std::future::pending().await,
                }
            };
            // A new MRP value is copied, unless nothing plays, also when the
            // Companion change comes first (see `update`). Else a Companion
            // change sets the merged fields in place, sends an empty value
            // when nothing plays, or copies the MRP data after an empty value.
            let (base_changed, comp_changed) = tokio::select! {
                ok = mrp_changed => {
                    // `changed` marked the value as seen, so `update` cannot
                    // tell that MRP sent it.
                    known.mrp = ok;
                    if !ok {
                        mrp = None;
                        merger.mrp_closed();
                    }
                    (true, false)
                },
                ok = comp.changed() => {
                    if ok.is_err() {
                        break;
                    }
                    // `update` copies the Companion data when it is the base.
                    (false, true)
                },
            };
            update(
                &mut merger,
                &tx,
                mrp.as_mut(),
                &mut comp,
                base_changed,
                comp_changed,
                &mut known,
            );
            set_known(&known_tx, known.is_known(mrp_open(mrp.as_ref())));
        }
        // Companion closed: MRP data only, also the current value.
        if let Some(m) = &mut mrp {
            let (np, sent) = borrow_mrp(m);
            known.mrp |= sent;
            let np = np.clone();
            publish(&tx, np);
        }
        set_known(&known_tx, known.mrp && mrp.is_some());
        while let Some(m) = &mut mrp
            && m.changed().await.is_ok()
        {
            let np = m.borrow().clone();
            publish(&tx, np);
            set_known(&known_tx, true);
        }
        set_known(&known_tx, false);
    });
    (
        rx,
        MergeTask {
            task,
            known: known_rx,
        },
    )
}

/// Borrows the MRP value and marks it as seen. The flag is true if MRP sent
/// the value since the last borrow and is still open. A value marked as seen
/// by `changed` does not count. The open check comes first, so a value sent
/// between the check and the borrow counts.
fn borrow_mrp(m: &mut watch::Receiver<NowPlaying>) -> (watch::Ref<'_, NowPlaying>, bool) {
    let open = m.has_changed().is_ok();
    let np = m.borrow_and_update();
    let sent = open && np.has_changed();
    (np, sent)
}

/// True if the MRP client is open. A closed client sends no first value.
fn mrp_open(mrp: Option<&watch::Receiver<NowPlaying>>) -> bool {
    mrp.is_some_and(|m| m.has_changed().is_ok())
}

/// Sets the known flag. Called after the merged value was sent, so who sees
/// the flag also sees the value.
fn set_known(tx: &watch::Sender<bool>, known: bool) {
    tx.send_if_modified(|k| std::mem::replace(k, known) != known);
}

/// Which values are known as data from the device.
struct Known {
    /// The Companion value is data from the device.
    companion: bool,
    /// After the start: use [`Merger::companion_known_late`].
    late: bool,
    /// MRP sent a value since it connected and is still open.
    mrp: bool,
}

impl Known {
    /// True if the merged value holds data from the device: MRP sent a
    /// value and is still open, or Companion data is known and no MRP value
    /// is still to come (`mrp_open` false).
    const fn is_known(&self, mrp_open: bool) -> bool {
        self.mrp || (self.companion && !mrp_open)
    }

    /// While not known, a Companion change is the first data from the device.
    /// Then calls [`Merger::companion_known`], or
    /// [`Merger::companion_known_late`] after the start. Only with MRP.
    fn check(&mut self, merger: &mut Merger, mrp: Option<&NowPlaying>, comp_changed: bool) {
        if self.companion || !comp_changed {
            return;
        }
        self.companion = true;
        match mrp {
            Some(_) if self.late => merger.companion_known_late(),
            Some(m) => merger.companion_known(m.app.as_deref()),
            None => {}
        }
    }
}

/// Merges the current values and sends the result if it changed. Sends an
/// empty value when nothing plays after Home.
/// `comp_changed`: the task woke for a Companion change.
fn update(
    merger: &mut Merger,
    tx: &watch::Sender<NowPlaying>,
    mrp: Option<&mut watch::Receiver<NowPlaying>>,
    comp: &mut watch::Receiver<companion::NowPlaying>,
    base_changed: bool,
    comp_changed: bool,
    known: &mut Known,
) {
    let now = cocoa_time(SystemTime::now());
    // Marked as seen here, so a value is not handled again in the next turn.
    let comp = comp.borrow_and_update();
    // A value MRP sent that `changed` did not mark as seen.
    let mrp = mrp.map(|m| {
        let (np, sent) = borrow_mrp(m);
        known.mrp |= sent;
        np
    });
    // From the same borrow, so a Companion change that comes during this turn
    // is not marked as seen without this check.
    known.check(merger, mrp.as_deref(), comp_changed || comp.has_changed());
    // Until MRP sent its first value, the Companion data is the base.
    let mrp = mrp.filter(|_| known.mrp);
    // A new MRP value is copied, unless nothing plays, also when the
    // Companion change came first, so the fields are not set on the old item.
    // Without an MRP value, each change is a change of the base.
    let base_changed = mrp.as_ref().is_none_or(|m| base_changed || m.has_changed());
    let base = mrp
        .as_deref()
        .map_or_else(|| Cow::Owned(from_companion(&comp)), Cow::Borrowed);
    let fields = merger.fields(&base, mrp.is_some(), &comp, now);
    if fields.nothing_plays {
        publish(tx, NowPlaying::default());
    } else if base_changed || fields.after_empty {
        // Companion data without MRP is moved: no second copy.
        let mut np = base.into_owned();
        fields.apply(&mut np);
        publish(tx, np);
    } else {
        tx.send_if_modified(|np| fields.apply(np));
    }
}

/// Sends `np` if it differs from the current value.
fn publish(tx: &watch::Sender<NowPlaying>, mut np: NowPlaying) {
    tx.send_if_modified(|old| {
        // Leave the image out of the full compare.
        let (old_art, new_art) = (old.artwork_data.take(), np.artwork_data.take());
        let changed = !same_image(old_art.as_ref(), new_art.as_ref()) || *old != np;
        np.artwork_data = new_art;
        if changed {
            *old = np;
        } else {
            old.artwork_data = old_art;
        }
        changed
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use companion::PlaybackState as C;

    /// MRP channel with a value that the client sent, as after the first
    /// state of the device.
    fn mrp_sent(np: NowPlaying) -> (watch::Sender<NowPlaying>, watch::Receiver<NowPlaying>) {
        let (tx, rx) = watch::channel(NowPlaying::default());
        tx.send_replace(np);
        (tx, rx)
    }

    /// Waits for a change, so a missing change fails the test and does not
    /// hang it.
    async fn changed(rx: &mut watch::Receiver<NowPlaying>) -> Result<(), watch::error::RecvError> {
        tokio::time::timeout(crate::WAIT_LIMIT, rx.changed())
            .await
            .expect("no change")
    }

    /// Waits until `f` is true, so a missing value fails the test and does
    /// not hang it.
    async fn wait_until<T: Send + Sync>(
        rx: &mut watch::Receiver<T>,
        f: impl FnMut(&T) -> bool + Send,
    ) -> Result<(), watch::error::RecvError> {
        tokio::time::timeout(crate::WAIT_LIMIT, rx.wait_for(f))
            .await
            .expect("no value")
            .map(drop)
    }

    fn mrp(title: &str, state: PlaybackState, rate: f32, elapsed: f64) -> NowPlaying {
        let mut np = NowPlaying::default();
        np.app = Some("com.apple.TVWatchList".into());
        np.title = Some(title.into());
        np.artist = Some("Artist".into());
        np.state = Some(state);
        np.rate = Some(rate);
        np.elapsed = Some(elapsed);
        np.elapsed_timestamp = Some(100.0);
        np
    }

    fn merge(m: &mut Merger, mrp: Option<&NowPlaying>, comp: &companion::NowPlaying) -> NowPlaying {
        m.merge(mrp, comp, 102.0)
    }

    fn comp(title: Option<&str>, state: C, rate: f32, elapsed: f64) -> companion::NowPlaying {
        let mut np = companion::NowPlaying::default();
        np.title = title.map(str::to_owned);
        np.state = Some(state);
        np.rate = Some(rate);
        np.elapsed = Some(elapsed);
        np.elapsed_timestamp = Some(101.0);
        np.artwork = Some(bytes::Bytes::from_static(b"jpeg"));
        np.captions_enabled = Some(true);
        np
    }

    #[test]
    fn companion_is_faster_for_the_same_item() {
        let mut m = Merger::default();
        let playing = mrp("Nocturne", PlaybackState::Playing, 1.0, 10.0);
        let np = merge(
            &mut m,
            Some(&playing),
            &comp(Some("Nocturne"), C::Playing, 1.0, 11.0),
        );
        // Both changed in the same call: MRP wins, extra data comes from Companion.
        assert_eq!(np.elapsed, Some(10.0));
        assert_eq!(np.artist.as_deref(), Some("Artist"));
        assert_eq!(np.artwork_data.as_deref(), Some(&b"jpeg"[..]));
        assert_eq!(np.captions_enabled, Some(true));

        // Companion reports the pause first.
        let paused = comp(Some("Nocturne"), C::Paused, 0.0, 12.0);
        let np = merge(&mut m, Some(&playing), &paused);
        assert_eq!(np.state, Some(PlaybackState::Paused));
        assert_eq!(np.rate, Some(0.0));
        assert_eq!(np.elapsed, Some(12.0));

        // MRP reports it later; nothing changes.
        let mrp_paused = mrp("Nocturne", PlaybackState::Paused, 0.0, 12.0);
        let later = merge(&mut m, Some(&mrp_paused), &paused);
        assert_eq!(later.state, Some(PlaybackState::Paused));
        assert_eq!(later.elapsed, Some(12.0));
    }

    #[test]
    fn companion_only_playing_gets_rate_one() {
        let mut m = Merger::default();
        let np = merge(&mut m, None, &comp(Some("Nocturne"), C::Paused, 0.0, 5.0));
        assert_eq!(
            (np.state, np.rate),
            (Some(PlaybackState::Paused), Some(0.0))
        );
        // Companion sends the new state before the new rate.
        let np = merge(&mut m, None, &comp(Some("Nocturne"), C::Playing, 0.0, 5.0));
        assert_eq!(
            (np.state, np.rate),
            (Some(PlaybackState::Playing), Some(1.0))
        );
        assert_eq!(np.artwork_data.as_deref(), Some(&b"jpeg"[..]));
    }

    #[test]
    fn companion_only_after_mrp_closed() {
        let mut m = Merger::default();
        let paused = mrp("Nocturne", PlaybackState::Paused, 0.0, 5.0);
        merge(
            &mut m,
            Some(&paused),
            &comp(Some("Nocturne"), C::Paused, 0.0, 5.0),
        );
        // MRP is gone.
        let np = merge(&mut m, None, &comp(Some("Nocturne"), C::Playing, 0.0, 5.0));
        assert_eq!(
            (np.state, np.rate),
            (Some(PlaybackState::Playing), Some(1.0))
        );
    }

    #[test]
    fn rate_change_without_position_keeps_the_position() {
        let mut m = Merger::default();
        let playing = mrp("Nocturne", PlaybackState::Playing, 1.0, 10.0);
        let mut np = comp(Some("Nocturne"), C::Playing, 1.0, 11.0);
        merge(&mut m, Some(&playing), &np);
        // Companion sends only the new rate. Its position is old.
        np.rate = Some(2.0);
        let faster = merge(&mut m, Some(&playing), &np);
        assert_eq!(faster.rate, Some(2.0));
        assert_eq!(faster.elapsed, Some(12.0));
        assert_eq!(faster.elapsed_timestamp, Some(102.0));
        // A new position ends the hold.
        np.elapsed = Some(12.5);
        assert_eq!(merge(&mut m, Some(&playing), &np).elapsed, Some(12.5));
    }

    #[test]
    fn held_position_with_timestamp_after_now() {
        let mut m = Merger::default();
        let playing = mrp("Nocturne", PlaybackState::Playing, 1.0, 10.0);
        let mut np = comp(Some("Nocturne"), C::Playing, 1.0, 11.0);
        merge(&mut m, Some(&playing), &np);
        // A newer Companion position. The device clock is ahead of the merge
        // time 102.
        np.elapsed_timestamp = Some(103.0);
        assert_eq!(
            merge(&mut m, Some(&playing), &np).elapsed_timestamp,
            Some(103.0)
        );
        np.rate = Some(2.0);
        let faster = merge(&mut m, Some(&playing), &np);
        assert_eq!(faster.rate, Some(2.0));
        assert_eq!(faster.elapsed, Some(11.0));
        assert_eq!(faster.elapsed_timestamp, Some(102.0));
    }

    #[test]
    fn held_position_stays_finite() {
        let mut m = Merger::default();
        let mut playing = mrp("Nocturne", PlaybackState::Playing, 2.0, 10.0);
        playing.elapsed_timestamp = Some(-1.7e308);
        let mut np = comp(Some("Nocturne"), C::Playing, 2.0, 11.0);
        np.elapsed_timestamp = Some(-1.7e308);
        let first = merge(&mut m, Some(&playing), &np);
        // The held position would be infinite.
        np.rate = Some(1.0);
        let slower = merge(&mut m, Some(&playing), &np);
        assert_eq!(slower.rate, Some(1.0));
        assert_eq!(
            (slower.elapsed, slower.elapsed_timestamp),
            (first.elapsed, first.elapsed_timestamp)
        );
    }

    #[test]
    fn held_position_is_limited() {
        let mut m = Merger::default();
        let mut playing = mrp("Nocturne", PlaybackState::Playing, -2.0, 3.0);
        playing.duration = Some(200.0);
        let mut np = comp(Some("Nocturne"), C::Playing, -2.0, 3.0);
        merge(&mut m, Some(&playing), &np);
        // At -2 for 2 s from 3 s: below 0.
        np.rate = Some(1.0);
        assert_eq!(merge(&mut m, Some(&playing), &np).elapsed, Some(0.0));

        // At 2 for 2 s from 199 s: past the end.
        let mut m = Merger::default();
        let mut playing = mrp("Nocturne", PlaybackState::Playing, 2.0, 199.0);
        playing.duration = Some(200.0);
        let mut np = comp(Some("Nocturne"), C::Playing, 2.0, 199.0);
        merge(&mut m, Some(&playing), &np);
        np.rate = Some(1.0);
        assert_eq!(merge(&mut m, Some(&playing), &np).elapsed, Some(200.0));
    }

    #[test]
    fn state_before_rate() {
        let mut m = Merger::default();
        let playing = mrp("Nocturne", PlaybackState::Playing, 1.0, 10.0);
        let mut np = comp(Some("Nocturne"), C::Playing, 1.0, 11.0);
        merge(&mut m, Some(&playing), &np);
        // Pause: the state comes first, with the old rate.
        np.state = Some(C::Paused);
        let paused = merge(&mut m, Some(&playing), &np);
        assert_eq!(paused.rate, Some(0.0));
        assert_eq!(paused.elapsed, Some(12.0));
        // Play: the state comes first, with rate 0.
        np.rate = Some(0.0);
        merge(&mut m, Some(&playing), &np);
        np.state = Some(C::Playing);
        assert_eq!(merge(&mut m, Some(&playing), &np).rate, Some(1.0));
        // MRP sends a paused item with rate 1.
        let mut m = Merger::default();
        let paused = mrp("Nocturne", PlaybackState::Paused, 1.0, 10.0);
        let np = merge(&mut m, Some(&paused), &companion::NowPlaying::default());
        assert_eq!(np.rate, Some(0.0));
    }

    #[test]
    fn other_item_keeps_mrp() {
        let mut m = Merger::default();
        let playing = mrp("Song", PlaybackState::Paused, 0.0, 5.0);
        // Companion sent nothing for a paused item.
        let np = merge(&mut m, Some(&playing), &companion::NowPlaying::default());
        assert_eq!(np, playing);
        let np = merge(
            &mut m,
            Some(&playing),
            &comp(Some("Other"), C::Playing, 1.0, 1.0),
        );
        assert_eq!(np, playing);
    }

    #[test]
    fn stopped_after_home_gives_an_empty_value() {
        let mut m = Merger::default();
        let playing = mrp("Nocturne", PlaybackState::Playing, 1.0, 10.0);
        merge(
            &mut m,
            Some(&playing),
            &comp(Some("Nocturne"), C::Playing, 1.0, 10.0),
        );
        // Order seen on the TV: Companion pauses, MRP names an older app,
        // then Companion stops.
        let paused = comp(Some("Nocturne"), C::Paused, 0.0, 10.0);
        merge(&mut m, Some(&playing), &paused);
        let mut other_app = NowPlaying::default();
        other_app.app = Some("com.teliasonera.playplus.telia".into());
        // Parts of an old item that MRP keeps.
        other_app.artist = Some("Artist".into());
        other_app.album = Some("Album".into());
        other_app.artwork_id = Some("id".into());
        other_app.artwork_url = Some("https://example.com/a.jpg".into());
        assert_eq!(merge(&mut m, Some(&other_app), &paused), other_app);
        let np = merge(
            &mut m,
            Some(&other_app),
            &comp(Some("Nocturne"), C::Stopped, 0.0, 10.0),
        );
        assert_eq!(np, NowPlaying::default());
        // Without a stop from Companion, MRP keeps its app.
        let mut m = Merger::default();
        assert_eq!(
            merge(&mut m, Some(&other_app), &companion::NowPlaying::default()),
            other_app
        );
    }

    #[test]
    fn idle_home_gives_an_empty_value() {
        let mut m = Merger::default();
        let playing = mrp("Nocturne", PlaybackState::Playing, 1.0, 10.0);
        merge(
            &mut m,
            Some(&playing),
            &comp(Some("Nocturne"), C::Playing, 1.0, 10.0),
        );
        // Home with nothing loaded: Companion sends no state and no title,
        // MRP keeps the app with no state and no title.
        let idle = companion::NowPlaying::default();
        merge(&mut m, Some(&playing), &idle);
        let mut home = NowPlaying::default();
        home.app = playing.app.clone();
        let np = merge(&mut m, Some(&home), &idle);
        assert_eq!(np, NowPlaying::default());
        // Also when MRP changes first. It plays, so only the order of the
        // changes makes it old.
        let mut m = Merger::default();
        merge(
            &mut m,
            Some(&playing),
            &comp(Some("Nocturne"), C::Playing, 1.0, 10.0),
        );
        home.state = Some(PlaybackState::Playing);
        merge(
            &mut m,
            Some(&home),
            &comp(Some("Nocturne"), C::Playing, 1.0, 10.0),
        );
        assert_eq!(merge(&mut m, Some(&home), &idle), NowPlaying::default());
        // A new app after that is shown when it plays.
        let mut other = NowPlaying::default();
        other.app = Some("com.apple.TVMusic".into());
        assert_eq!(merge(&mut m, Some(&other), &idle), NowPlaying::default());
        other.state = Some(PlaybackState::Playing);
        assert_eq!(merge(&mut m, Some(&other), &idle), other);
        assert_eq!(merge(&mut m, Some(&other), &idle), other);
    }

    #[test]
    fn mrp_state_after_stop_keeps_the_value_empty() {
        let mut m = Merger::default();
        let playing = mrp("Nocturne", PlaybackState::Playing, 1.0, 10.0);
        merge(
            &mut m,
            Some(&playing),
            &comp(Some("Nocturne"), C::Playing, 1.0, 10.0),
        );
        let stopped = comp(None, C::Stopped, 0.0, 0.0);
        let mut home = NowPlaying::default();
        home.app = playing.app.clone();
        home.state = Some(PlaybackState::Paused);
        let np = merge(&mut m, Some(&home), &stopped);
        assert_eq!(np, NowPlaying::default());
        // Only the MRP state changes, the app is the same. It plays, but the
        // app is older than the stop.
        home.state = Some(PlaybackState::Playing);
        assert_eq!(merge(&mut m, Some(&home), &stopped), NowPlaying::default());
    }

    #[test]
    fn nothing_plays_gives_an_empty_value() {
        // A paused item stays in the background while Home shows.
        // When the video opens again, Companion is idle for a short time
        // and MRP names the default player of the same app, which has a
        // paused item without a title.
        let mut m = Merger::default();
        let paused = mrp("Bad Monkey", PlaybackState::Paused, 0.0, 10.0);
        merge(
            &mut m,
            Some(&paused),
            &comp(Some("Bad Monkey"), C::Paused, 0.0, 10.0),
        );
        let idle = companion::NowPlaying::default();
        let mut default_player = paused.clone();
        default_player.title = None;
        default_player.duration = Some(3000.0);
        assert!(default_player.artist.is_some());
        let np = merge(&mut m, Some(&default_player), &idle);
        assert_eq!(np, NowPlaying::default());
        // A position held before the empty value is not shown after it.
        let mut m = Merger::default();
        let playing = mrp("Nocturne", PlaybackState::Playing, 1.0, 10.0);
        merge(
            &mut m,
            Some(&playing),
            &comp(Some("Nocturne"), C::Playing, 1.0, 10.0),
        );
        merge(&mut m, Some(&playing), &idle);
        // A rate change without a new position holds the position.
        let paused = mrp("Nocturne", PlaybackState::Paused, 0.0, 10.0);
        let np = merge(&mut m, Some(&paused), &idle);
        assert_eq!(
            (np.elapsed, np.elapsed_timestamp),
            (Some(12.0), Some(102.0))
        );
        let mut home = paused.clone();
        home.title = None;
        let np = merge(&mut m, Some(&home), &idle);
        assert_eq!(np, NowPlaying::default());
        // The same app with a title again shows its own item and position.
        assert_eq!(merge(&mut m, Some(&paused), &idle), paused);
    }

    #[test]
    fn known_empty_companion_at_start_gives_an_empty_value() {
        let mut m = Merger::default();
        let mut home = NowPlaying::default();
        home.app = Some("com.apple.TVWatchList".into());
        // It plays, so only the order of the changes makes it old.
        home.state = Some(PlaybackState::Playing);
        m.companion_known(home.app.as_deref());
        let idle = companion::NowPlaying::default();
        assert_eq!(merge(&mut m, Some(&home), &idle), NowPlaying::default());
        // A new app after that is shown when it plays.
        let mut other = NowPlaying::default();
        other.app = Some("com.apple.TVMusic".into());
        assert_eq!(merge(&mut m, Some(&other), &idle), NowPlaying::default());
        other.state = Some(PlaybackState::Playing);
        assert_eq!(merge(&mut m, Some(&other), &idle), other);
    }

    #[test]
    fn known_empty_companion_before_mrp_app_gives_an_empty_value() {
        let mut m = Merger::default();
        m.companion_known(None);
        let idle = companion::NowPlaying::default();
        // MRP has no app yet, but keeps a part of an old item.
        let mut old_item = NowPlaying::default();
        old_item.artist = Some("Artist".into());
        assert_eq!(merge(&mut m, Some(&old_item), &idle), NowPlaying::default());
        // The first MRP app comes after the start. It plays, so only the
        // window makes it old.
        let mut home = NowPlaying::default();
        home.app = Some("com.apple.TVWatchList".into());
        home.state = Some(PlaybackState::Playing);
        assert_eq!(merge(&mut m, Some(&home), &idle), NowPlaying::default());
        // A new app after that is shown when it plays.
        let mut other = NowPlaying::default();
        other.app = Some("com.apple.TVMusic".into());
        assert_eq!(merge(&mut m, Some(&other), &idle), NowPlaying::default());
        other.state = Some(PlaybackState::Playing);
        assert_eq!(merge(&mut m, Some(&other), &idle), other);
    }

    #[test]
    fn companion_title_change_is_newer_than_mrp_app() {
        // Companion sends a title without a state, then MRP names an app.
        let mut m = Merger::default();
        let mut title_only = companion::NowPlaying::default();
        title_only.title = Some("Show".into());
        let mut app = NowPlaying::default();
        app.app = Some("com.apple.TVMusic".into());
        app.state = Some(PlaybackState::Playing);
        assert_eq!(merge(&mut m, Some(&app), &title_only), app);
        // Companion goes idle after that: the value is empty.
        let idle = companion::NowPlaying::default();
        assert_eq!(merge(&mut m, Some(&app), &idle), NowPlaying::default());
        // A Companion title means that something plays, also when the MRP
        // app does not play.
        let mut m = Merger::default();
        app.state = None;
        assert_eq!(merge(&mut m, Some(&app), &title_only), app);
    }

    #[test]
    fn companion_rate_change_while_stopped_keeps_newer_app() {
        let mut m = Merger::default();
        let mut stopped = companion::NowPlaying::default();
        stopped.state = Some(C::Stopped);
        stopped.rate = Some(0.0);
        let mut app = NowPlaying::default();
        app.app = Some("com.apple.TVMusic".into());
        app.state = Some(PlaybackState::Playing);
        // The MRP app is newer than the Companion state.
        assert_eq!(merge(&mut m, Some(&app), &stopped), app);
        // A rate change alone does not make Companion newer.
        stopped.rate = None;
        assert_eq!(merge(&mut m, Some(&app), &stopped), app);
        // Companion goes idle after a state without a title: the value is
        // empty.
        assert_eq!(
            merge(&mut m, Some(&app), &companion::NowPlaying::default()),
            NowPlaying::default()
        );
    }

    #[test]
    fn mrp_closed_uses_companion_position() {
        let mut m = Merger::default();
        let playing = mrp("Nocturne", PlaybackState::Playing, 1.0, 10.0);
        let other = comp(Some("Other"), C::Paused, 0.0, 50.0);
        merge(&mut m, Some(&playing), &other);
        m.mrp_closed();
        let np = merge(&mut m, None, &other);
        assert_eq!(np.title.as_deref(), Some("Other"));
        assert_eq!(np.state, Some(PlaybackState::Paused));
        assert_eq!((np.elapsed, np.rate), (Some(50.0), Some(0.0)));
    }

    #[test]
    fn mrp_closed_uses_companion_state() {
        let mut m = Merger::default();
        let playing = mrp("Other", PlaybackState::Playing, 1.0, 10.0);
        // Companion sends the state before the rate. MRP changes last.
        let early = comp(Some("Other"), C::Playing, 0.0, 10.0);
        merge(&mut m, Some(&playing), &early);
        m.mrp_closed();
        assert_eq!(merge(&mut m, None, &early).rate, Some(1.0));
    }

    #[tokio::test(start_paused = true)]
    async fn late_first_mrp_app_is_shown() {
        let mut m = Merger::default();
        m.companion_known(None);
        let idle = companion::NowPlaying::default();
        assert_eq!(
            merge(&mut m, Some(&NowPlaying::default()), &idle),
            NowPlaying::default()
        );
        // The first MRP app comes at the end of the window. It plays, but
        // has no title yet.
        let mut loading = NowPlaying::default();
        loading.app = Some("com.apple.TVMusic".into());
        loading.state = Some(PlaybackState::Playing);
        tokio::time::advance(FIRST_MRP_APP_WINDOW).await;
        assert_eq!(merge(&mut m, Some(&loading), &idle).app, loading.app);
    }

    #[test]
    fn first_mrp_app_with_title_is_shown() {
        let mut m = Merger::default();
        m.companion_known(None);
        let idle = companion::NowPlaying::default();
        let mut playing = mrp("Nocturne", PlaybackState::Playing, 1.0, 10.0);
        playing.app = Some("com.apple.TVMusic".into());
        assert_eq!(merge(&mut m, Some(&playing), &idle), playing);
    }

    #[test]
    fn companion_empty_at_start_keeps_the_app() {
        let mut m = Merger::default();
        let mut home = NowPlaying::default();
        home.app = Some("com.apple.TVWatchList".into());
        let idle = companion::NowPlaying::default();
        assert_eq!(merge(&mut m, Some(&home), &idle), home);
        assert_eq!(merge(&mut m, Some(&home), &idle), home);
    }

    #[test]
    fn track_change_with_empty_title() {
        let mut m = Merger::default();
        let mut old = mrp("Song 1", PlaybackState::Playing, 1.0, 10.0);
        old.app = Some("com.apple.TVMusic".into());
        merge(
            &mut m,
            Some(&old),
            &comp(Some("Song 1"), C::Playing, 1.0, 10.0),
        );
        // MRP has the new title first. Companion then sends an empty title
        // with Stopped, then the new title with Playing and rate 0.
        let mut new = mrp("Song 2", PlaybackState::Playing, 1.0, 0.0);
        new.app.clone_from(&old.app);
        assert_eq!(
            merge(
                &mut m,
                Some(&new),
                &comp(Some("Song 1"), C::Playing, 1.0, 10.0)
            ),
            new
        );
        let np = merge(&mut m, Some(&new), &comp(Some(""), C::Stopped, 0.0, 0.0));
        assert_eq!(np, new);
        let np = merge(
            &mut m,
            Some(&new),
            &comp(Some("Song 2"), C::Playing, 0.0, 0.0),
        );
        assert_eq!(np.app, new.app);
        assert_eq!(
            (np.state, np.rate),
            (Some(PlaybackState::Playing), Some(1.0))
        );
    }

    #[test]
    fn other_rate_is_seeking() {
        let mut m = Merger::default();
        let playing = mrp("Nocturne", PlaybackState::Playing, 1.0, 10.0);
        merge(
            &mut m,
            Some(&playing),
            &comp(Some("Nocturne"), C::Playing, 1.0, 10.0),
        );
        let fast = merge(
            &mut m,
            Some(&playing),
            &comp(Some("Nocturne"), C::Playing, 2.0, 10.0),
        );
        assert_eq!(fast.state, Some(PlaybackState::Seeking));
        assert_eq!(fast.rate, Some(2.0));
        // A normal speed other than 1.0 is playing.
        let faster = merge(
            &mut m,
            Some(&playing),
            &comp(Some("Nocturne"), C::Playing, 1.5, 10.0),
        );
        assert_eq!(faster.state, Some(PlaybackState::Playing));
        // The app lists 2.0 as a speed.
        let mut listed = playing.clone();
        listed.supported_rates = vec![1.0, 2.0];
        let fast = merge(
            &mut m,
            Some(&listed),
            &comp(Some("Nocturne"), C::Playing, 2.0, 10.0),
        );
        assert_eq!(fast.state, Some(PlaybackState::Playing));
    }

    #[test]
    fn new_app_after_home_is_shown_when_it_plays() {
        let mut m = Merger::default();
        let mut home = NowPlaying::default();
        home.app = Some("com.teliasonera.playplus.telia".into());
        let stopped = comp(Some("Nocturne"), C::Stopped, 0.0, 10.0);
        merge(&mut m, Some(&home), &companion::NowPlaying::default());
        assert_eq!(merge(&mut m, Some(&home), &stopped), NowPlaying::default());
        // Another app that plays nothing: MRP names an older app after Home.
        let mut other = NowPlaying::default();
        other.app = Some("com.apple.TVMusic".into());
        assert_eq!(merge(&mut m, Some(&other), &stopped), NowPlaying::default());
        for state in [PlaybackState::Paused, PlaybackState::Stopped] {
            other.state = Some(state);
            assert_eq!(merge(&mut m, Some(&other), &stopped), NowPlaying::default());
        }
        // The app plays, before its title comes.
        for state in [PlaybackState::Playing, PlaybackState::Seeking] {
            other.state = Some(state);
            assert_eq!(merge(&mut m, Some(&other), &stopped), other);
        }
        // A Companion stop after that is newer than the app that plays.
        let playing = comp(Some("Nocturne"), C::Playing, 1.0, 10.0);
        assert_eq!(merge(&mut m, Some(&other), &playing), other);
        assert_eq!(merge(&mut m, Some(&other), &stopped), NowPlaying::default());
    }

    #[test]
    fn publish_compares_the_image() {
        let (tx, _rx) = watch::channel(NowPlaying::default());
        let mut np = NowPlaying::default();
        np.artwork_data = Some(bytes::Bytes::from_static(b"jpeg"));
        publish(&tx, np.clone());
        assert!(tx.borrow().artwork_data.is_some());
        // Same buffer, and a copy with the same bytes: no change.
        let mut rx = tx.subscribe();
        publish(&tx, np.clone());
        let mut copy = np.clone();
        copy.artwork_data = Some(bytes::Bytes::copy_from_slice(b"jpeg"));
        publish(&tx, copy);
        assert!(!rx.has_changed().unwrap());
        // Other bytes or no image: changed.
        let mut other = np;
        other.artwork_data = Some(bytes::Bytes::from_static(b"png"));
        publish(&tx, other);
        assert!(rx.has_changed().unwrap());
        rx.mark_unchanged();
        publish(&tx, NowPlaying::default());
        assert!(rx.has_changed().unwrap());
        assert_eq!(tx.borrow().artwork_data, None);
    }

    #[test]
    fn companion_only() {
        let mut m = Merger::default();
        let np = merge(&mut m, None, &comp(Some("Nocturne"), C::Paused, 0.0, 12.0));
        assert_eq!(np.title.as_deref(), Some("Nocturne"));
        assert_eq!(np.state, Some(PlaybackState::Paused));
        assert_eq!(np.elapsed, Some(12.0));
        assert_eq!(np.artwork_data.as_deref(), Some(&b"jpeg"[..]));
    }

    #[tokio::test]
    async fn first_value_is_a_change() {
        // Empty at the start: the first real state is a change.
        let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
        let (_comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        let (mut rx, task) = spawn(Some(mrp_rx), comp_rx, false);
        assert!(!rx.has_changed().unwrap());
        mrp_tx.send_replace(mrp("Nocturne", PlaybackState::Playing, 1.0, 1.0));
        changed(&mut rx).await.unwrap();
        assert_eq!(rx.borrow().title.as_deref(), Some("Nocturne"));
        drop(task);

        // MRP data at the start: a change, as for the MRP receiver.
        let (_mrp_tx, mrp_rx) = mrp_sent(mrp("Nocturne", PlaybackState::Playing, 1.0, 1.0));
        let (_comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        let (rx, task) = spawn(Some(mrp_rx), comp_rx, false);
        assert!(rx.has_changed().unwrap());
        drop(task);
    }

    #[tokio::test]
    async fn idle_home_at_connect_gives_an_empty_value() {
        // MRP connect returns before the device sends its app.
        let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
        let (_comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        let (mut rx, task) = spawn(Some(mrp_rx), comp_rx, true);
        let mut home = NowPlaying::default();
        home.app = Some("com.apple.TVWatchList".into());
        // It plays, so only the window makes it old.
        home.state = Some(PlaybackState::Playing);
        mrp_tx.send_replace(home);
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
        assert!(!rx.has_changed().unwrap());
        let mut playing = mrp("Nocturne", PlaybackState::Playing, 1.0, 1.0);
        playing.app = Some("com.apple.TVMusic".into());
        mrp_tx.send_replace(playing.clone());
        changed(&mut rx).await.unwrap();
        assert_eq!(*rx.borrow(), playing);
        drop(task);
    }

    #[tokio::test]
    async fn late_first_companion_event_gives_an_empty_value() {
        // The Companion now playing fetch timed out at connect. The first
        // event comes later and is empty, as on the idle Home Screen.
        let mut home = NowPlaying::default();
        home.app = Some("com.apple.TVWatchList".into());
        // It plays, so only the order of the changes makes it old.
        home.state = Some(PlaybackState::Playing);
        let (_mrp_tx, mrp_rx) = mrp_sent(home);
        let (comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        let (mut rx, task) = spawn(Some(mrp_rx), comp_rx, false);
        assert!(rx.borrow_and_update().app.is_some());
        // The client sends the first event as a change, also when it is empty.
        comp_tx.send_modify(|_| {});
        changed(&mut rx).await.unwrap();
        assert_eq!(*rx.borrow(), NowPlaying::default());
        drop(task);
    }

    #[tokio::test]
    async fn app_after_late_first_companion_event_is_shown() {
        // The first Companion event comes late and MRP has no app yet. An app
        // that plays and that MRP sends after it is newer, so an empty
        // Companion value does not make the merged value empty.
        let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
        let (comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        let (mut rx, task) = spawn(Some(mrp_rx), comp_rx, false);
        comp_tx.send_modify(|_| {});
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
        let mut app = NowPlaying::default();
        app.app = Some("com.apple.TVMusic".into());
        app.state = Some(PlaybackState::Playing);
        mrp_tx.send_replace(app.clone());
        changed(&mut rx).await.unwrap();
        assert_eq!(*rx.borrow(), app);
        drop(task);
    }

    #[tokio::test]
    async fn new_mrp_app_with_late_first_companion_event_is_shown() {
        // A new MRP app that plays and the first Companion event wait at the
        // same time. The new app is newer than the empty Companion value.
        // Repeated, as the order is random.
        for _ in 0..20 {
            let mut home = NowPlaying::default();
            home.app = Some("com.apple.TVWatchList".into());
            let (mrp_tx, mrp_rx) = mrp_sent(home);
            let (comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
            let (mut rx, task) = spawn(Some(mrp_rx), comp_rx, false);
            rx.borrow_and_update();
            let mut app = NowPlaying::default();
            app.app = Some("com.apple.TVMusic".into());
            app.state = Some(PlaybackState::Playing);
            mrp_tx.send_replace(app.clone());
            comp_tx.send_modify(|_| {});
            changed(&mut rx).await.unwrap();
            assert_eq!(*rx.borrow(), app);
            drop(task);
        }
    }

    #[tokio::test]
    async fn first_companion_event_with_mrp_change() {
        // An MRP change and the first Companion event wait at the same time.
        // The task may take either one first. Repeated, as the order is random.
        for _ in 0..20 {
            let mut home = NowPlaying::default();
            home.app = Some("com.apple.TVWatchList".into());
            // It plays, so only the order of the changes makes it old.
            home.state = Some(PlaybackState::Playing);
            let (mrp_tx, mrp_rx) = mrp_sent(home);
            let (comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
            let (mut rx, task) = spawn(Some(mrp_rx), comp_rx, false);
            assert!(rx.borrow_and_update().app.is_some());
            mrp_tx.send_modify(|_| {});
            comp_tx.send_modify(|_| {});
            changed(&mut rx).await.unwrap();
            assert_eq!(*rx.borrow(), NowPlaying::default());
            drop(task);
        }
    }

    #[tokio::test]
    async fn companion_close_sends_mrp_value() {
        let mut home = NowPlaying::default();
        home.app = Some("com.apple.TVWatchList".into());
        let (_mrp_tx, mrp_rx) = mrp_sent(home.clone());
        let (comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        let (mut rx, task) = spawn(Some(mrp_rx), comp_rx, true);
        assert_eq!(*rx.borrow_and_update(), NowPlaying::default());
        // Companion closes: the MRP value is sent without a new MRP change.
        drop(comp_tx);
        changed(&mut rx).await.unwrap();
        assert_eq!(*rx.borrow(), home);
        drop(task);
    }

    #[tokio::test]
    async fn task_sends_changes() {
        let (mrp_tx, mrp_rx) = mrp_sent(mrp("Nocturne", PlaybackState::Playing, 1.0, 1.0));
        let (comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        let (mut rx, task) = spawn(Some(mrp_rx), comp_rx, false);
        assert_eq!(rx.borrow_and_update().state, Some(PlaybackState::Playing));
        comp_tx.send_replace(comp(Some("Nocturne"), C::Paused, 0.0, 2.0));
        changed(&mut rx).await.unwrap();
        assert_eq!(rx.borrow_and_update().state, Some(PlaybackState::Paused));
        assert_eq!(rx.borrow().artist.as_deref(), Some("Artist"));
        assert!(rx.borrow().artwork_data.is_some());
        // Companion moves to another item: the MRP values come back.
        comp_tx.send_replace(comp(Some("Other"), C::Paused, 0.0, 2.0));
        changed(&mut rx).await.unwrap();
        let mut np = rx.borrow_and_update().clone();
        // The position is held at the pause, then moves on.
        assert_eq!(np.elapsed, Some(2.0));
        (np.elapsed, np.elapsed_timestamp) = (Some(1.0), Some(100.0));
        assert_eq!(np, mrp("Nocturne", PlaybackState::Playing, 1.0, 1.0));
        // Companion closes: MRP data only.
        drop(comp_tx);
        mrp_tx.send_replace(mrp("Song", PlaybackState::Playing, 1.0, 3.0));
        changed(&mut rx).await.unwrap();
        assert_eq!(rx.borrow().title.as_deref(), Some("Song"));
        drop(task);
    }

    /// Until MRP sends its first value, the merged value keeps the Companion
    /// data and is not known.
    #[tokio::test]
    async fn companion_is_the_base_until_mrp_sends() {
        let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
        let (comp_tx, comp_rx) = watch::channel(comp(Some("Nocturne"), C::Playing, 1.0, 10.0));
        let (mut rx, task) = spawn(Some(mrp_rx), comp_rx, true);
        let mut known = task.known();
        assert!(!task.is_known());
        assert_eq!(rx.borrow_and_update().title.as_deref(), Some("Nocturne"));
        assert_eq!(rx.borrow().state, Some(PlaybackState::Playing));
        assert_eq!(rx.borrow().artist, None);
        // A Companion change is copied while MRP is silent.
        comp_tx.send_replace(comp(Some("Other"), C::Paused, 0.0, 2.0));
        changed(&mut rx).await.unwrap();
        assert_eq!(rx.borrow_and_update().title.as_deref(), Some("Other"));
        assert_eq!(rx.borrow().state, Some(PlaybackState::Paused));
        assert!(!task.is_known());
        // The first MRP value becomes the base.
        mrp_tx.send_replace(mrp("Other", PlaybackState::Paused, 0.0, 2.0));
        wait_until(&mut known, |&k| k).await.unwrap();
        assert_eq!(rx.borrow().title.as_deref(), Some("Other"));
        assert_eq!(rx.borrow().artist.as_deref(), Some("Artist"));
        drop(task);
    }

    /// The first Companion event comes after the start and before the first
    /// MRP value: its data is the base and is not known.
    #[tokio::test]
    async fn late_companion_event_is_the_base_until_mrp_sends() {
        let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
        let (comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        let (mut rx, task) = spawn(Some(mrp_rx), comp_rx, false);
        let mut known = task.known();
        comp_tx.send_replace(comp(Some("Nocturne"), C::Playing, 1.0, 10.0));
        changed(&mut rx).await.unwrap();
        assert_eq!(rx.borrow_and_update().title.as_deref(), Some("Nocturne"));
        assert!(!task.is_known());
        mrp_tx.send_replace(mrp("Nocturne", PlaybackState::Playing, 1.0, 10.0));
        wait_until(&mut known, |&k| k).await.unwrap();
        assert_eq!(rx.borrow().artist.as_deref(), Some("Artist"));
        drop(task);
    }

    /// A paused item that only MRP knows: the empty merged value before the
    /// first MRP value is not known, so it does not say that nothing plays.
    #[tokio::test]
    async fn empty_value_is_not_known_before_mrp_sends() {
        let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
        let (_comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        let (mut rx, task) = spawn(Some(mrp_rx), comp_rx, true);
        let mut known = task.known();
        assert!(!task.is_known());
        assert_eq!(*rx.borrow_and_update(), NowPlaying::default());
        let paused = mrp("Nocturne", PlaybackState::Paused, 0.0, 5.0);
        mrp_tx.send_replace(paused.clone());
        changed(&mut rx).await.unwrap();
        assert_eq!(*rx.borrow(), paused);
        wait_until(&mut known, |&k| k).await.unwrap();
        drop(task);
    }

    /// The first MRP value has no position and another rate: the position
    /// of the Companion base is not held on it.
    #[tokio::test]
    async fn first_mrp_value_does_not_hold_companion_position() {
        let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
        let (_comp_tx, comp_rx) = watch::channel(comp(Some("Nocturne"), C::Paused, 0.0, 10.0));
        let (mut rx, task) = spawn(Some(mrp_rx), comp_rx, true);
        assert_eq!(rx.borrow_and_update().elapsed, Some(10.0));
        let mut home = NowPlaying::default();
        home.app = Some("com.apple.TVWatchList".into());
        home.title = Some("Other".into());
        mrp_tx.send_replace(home.clone());
        changed(&mut rx).await.unwrap();
        assert_eq!(*rx.borrow(), home);
        drop(task);
    }

    /// The first MRP value and a Companion change wait at the same time. The
    /// task may take either one first. Repeated, as the order is random.
    #[tokio::test]
    async fn first_mrp_value_with_companion_change() {
        for _ in 0..20 {
            let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
            let (comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
            let (rx, task) = spawn(Some(mrp_rx), comp_rx, true);
            let mut known = task.known();
            assert!(!task.is_known());
            mrp_tx.send_replace(mrp("Nocturne", PlaybackState::Playing, 1.0, 10.0));
            comp_tx.send_replace(comp(Some("Nocturne"), C::Playing, 1.0, 10.0));
            wait_until(&mut known, |&k| k).await.unwrap();
            assert_eq!(rx.borrow().artist.as_deref(), Some("Artist"));
            drop(task);
        }
    }

    /// A closed MRP client sends no first value, so known Companion data
    /// counts.
    #[tokio::test]
    async fn known_flag_with_closed_mrp() {
        // Companion known, MRP closed before the start: known at once.
        let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
        let (_comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        drop(mrp_tx);
        let (_rx, task) = spawn(Some(mrp_rx), comp_rx, true);
        assert!(task.is_known());
        drop(task);

        // The flag stays true when a Companion change comes before the
        // task sees the closed MRP client. Repeated, as the order is random.
        for _ in 0..20 {
            let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
            let (comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
            drop(mrp_tx);
            let (mut rx, task) = spawn(Some(mrp_rx), comp_rx, true);
            let mut known = task.known();
            assert!(*known.borrow_and_update());
            comp_tx.send_replace(comp(Some("Nocturne"), C::Playing, 1.0, 10.0));
            changed(&mut rx).await.unwrap();
            for _ in 0..10 {
                tokio::task::yield_now().await;
            }
            assert!(!known.has_changed().unwrap());
            assert!(task.is_known());
            drop(task);
        }
    }

    /// The known flag follows the data in the merged value and is set after
    /// the value is sent.
    #[tokio::test]
    async fn known_flag() {
        // Companion known, MRP open and silent: not known until MRP sends
        // its first value, also an empty one.
        let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
        let (_comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        let (rx, task) = spawn(Some(mrp_rx), comp_rx, true);
        assert!(!task.is_known());
        let mut known = task.known();
        mrp_tx.send_modify(|_| {});
        wait_until(&mut known, |&k| k).await.unwrap();
        assert_eq!(*rx.borrow(), NowPlaying::default());
        drop(task);

        // Companion known, MRP closes before it sends: known.
        let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
        let (_comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        let (_rx, task) = spawn(Some(mrp_rx), comp_rx, true);
        let mut known = task.known();
        drop(mrp_tx);
        wait_until(&mut known, |&k| k).await.unwrap();
        drop(task);

        let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
        let (comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        let (rx, task) = spawn(Some(mrp_rx), comp_rx, false);
        assert!(!task.is_known());
        let mut known = task.known();
        mrp_tx.send_replace(mrp("Nocturne", PlaybackState::Playing, 1.0, 1.0));
        wait_until(&mut known, |&k| k).await.unwrap();
        assert_eq!(rx.borrow().title.as_deref(), Some("Nocturne"));
        // MRP closes before Companion sent data: not known.
        drop(mrp_tx);
        wait_until(&mut known, |&k| !k).await.unwrap();
        // An empty first Companion value is data too.
        comp_tx.send_replace(companion::NowPlaying::default());
        wait_until(&mut known, |&k| k).await.unwrap();
        assert_eq!(rx.borrow().title, None);
        // The task ends: not known, the receiver closes.
        drop(comp_tx);
        assert!(wait_until(&mut known, |_| false).await.is_err());
        assert!(!task.is_known());

        // MRP sent before the start: known at once.
        let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
        let (_comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        mrp_tx.send_replace(mrp("Nocturne", PlaybackState::Playing, 1.0, 1.0));
        let (_rx, task) = spawn(Some(mrp_rx), comp_rx, false);
        assert!(task.is_known());
        drop(mrp_tx);
        drop(task);

        // MRP sent and closed before the start: its data does not count.
        let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
        let (_comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        mrp_tx.send_replace(mrp("Nocturne", PlaybackState::Playing, 1.0, 1.0));
        drop(mrp_tx);
        let (_rx, task) = spawn(Some(mrp_rx), comp_rx, false);
        assert!(!task.is_known());
        drop(task);

        // Companion known, MRP open and silent: Companion closes, still not
        // known.
        let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
        let (comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        let (_rx, task) = spawn(Some(mrp_rx), comp_rx, true);
        assert!(!task.is_known());
        let mut known = task.known();
        drop(comp_tx);
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
        assert!(!task.is_known());
        // The task runs on for MRP: its first value makes it known.
        mrp_tx.send_modify(|_| {});
        wait_until(&mut known, |&k| k).await.unwrap();
        drop(task);

        // Companion closed and known before the start: not known.
        let (_mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
        let (comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        drop(comp_tx);
        let (_rx, task) = spawn(Some(mrp_rx), comp_rx, true);
        assert!(!task.is_known());
        drop(task);

        // MRP sends while Companion closes: known with MRP data only.
        let (mrp_tx, mrp_rx) = watch::channel(NowPlaying::default());
        let (comp_tx, comp_rx) = watch::channel(companion::NowPlaying::default());
        let (rx, task) = spawn(Some(mrp_rx), comp_rx, false);
        let mut known = task.known();
        mrp_tx.send_replace(mrp("Nocturne", PlaybackState::Playing, 1.0, 1.0));
        drop(comp_tx);
        wait_until(&mut known, |&k| k).await.unwrap();
        assert_eq!(rx.borrow().title.as_deref(), Some("Nocturne"));
        // Later MRP values keep it known.
        mrp_tx.send_replace(mrp("Song", PlaybackState::Playing, 1.0, 2.0));
        wait_until(&mut rx.clone(), |np| np.title.as_deref() == Some("Song"))
            .await
            .unwrap();
        assert!(task.is_known());
        // MRP closes: the task returns.
        drop(mrp_tx);
        assert!(wait_until(&mut known, |_| false).await.is_err());
        assert!(!task.is_known());
    }

    #[tokio::test]
    async fn task_after_mrp_closed() {
        let (mrp_tx, mrp_rx) = mrp_sent(mrp("Nocturne", PlaybackState::Paused, 0.0, 5.0));
        let (comp_tx, comp_rx) = watch::channel(comp(Some("Nocturne"), C::Paused, 0.0, 5.0));
        let (mut rx, task) = spawn(Some(mrp_rx), comp_rx, true);
        rx.borrow_and_update();
        // MRP closes: Companion data only.
        drop(mrp_tx);
        comp_tx.send_replace(comp(Some("Nocturne"), C::Playing, 1.0, 6.0));
        loop {
            changed(&mut rx).await.unwrap();
            if rx.borrow_and_update().state == Some(PlaybackState::Playing) {
                break;
            }
        }
        assert_eq!(rx.borrow().artist, None);
        // Then Companion closes: the receiver closes.
        drop(comp_tx);
        assert!(changed(&mut rx).await.is_err());
        drop(task);
    }

    #[tokio::test]
    async fn task_gives_an_empty_value_and_shows_the_app() {
        let playing = mrp("Nocturne", PlaybackState::Playing, 1.0, 10.0);
        let (mrp_tx, mrp_rx) = mrp_sent(playing);
        let (comp_tx, comp_rx) = watch::channel(comp(Some("Nocturne"), C::Playing, 1.0, 10.0));
        let (mut rx, task) = spawn(Some(mrp_rx), comp_rx, true);
        rx.borrow_and_update();
        comp_tx.send_replace(comp(Some("Nocturne"), C::Paused, 0.0, 10.0));
        changed(&mut rx).await.unwrap();
        let mut other_app = NowPlaying::default();
        other_app.app = Some("com.teliasonera.playplus.telia".into());
        other_app.state = Some(PlaybackState::Paused);
        other_app.rate = Some(0.0);
        other_app.elapsed = Some(5.0);
        other_app.elapsed_timestamp = Some(100.0);
        other_app.duration = Some(3000.0);
        // Parts of an old item that MRP keeps.
        other_app.artist = Some("Artist".into());
        other_app.artwork_id = Some("id".into());
        mrp_tx.send_replace(other_app.clone());
        changed(&mut rx).await.unwrap();
        assert_eq!(*rx.borrow_and_update(), other_app);
        // Companion stops: the value is empty, without an MRP change.
        comp_tx.send_replace(comp(Some("Nocturne"), C::Stopped, 0.0, 10.0));
        changed(&mut rx).await.unwrap();
        assert_eq!(*rx.borrow_and_update(), NowPlaying::default());
        // Companion plays again: the MRP data is shown again, without an MRP change.
        comp_tx.send_replace(comp(Some("Other"), C::Playing, 1.0, 0.0));
        changed(&mut rx).await.unwrap();
        assert_eq!(*rx.borrow_and_update(), other_app);
        drop(task);
    }

    /// With MRP, the merge copies only when MRP changes or after an empty
    /// value. Without MRP, it copies the Companion data. The counter is per
    /// thread.
    #[test]
    fn update_allocations() {
        use allocation_counter::measure;

        let mut base = mrp("Nocturne", PlaybackState::Playing, 1.0, 10.0);
        base.app_name = Some("TV".into());
        let (mrp_tx, mut mrp_rx) = mrp_sent(base);
        let (comp_tx, mut comp_rx) = watch::channel(comp(Some("Nocturne"), C::Playing, 1.0, 10.0));
        let (tx, rx) = watch::channel(NowPlaying::default());
        let mut m = Merger::default();
        let mut known = Known {
            companion: true,
            late: true,
            mrp: false,
        };
        let mut run = |m: &mut Merger,
                       mrp_rx: Option<&mut watch::Receiver<NowPlaying>>,
                       base_changed,
                       comp_changed| {
            update(
                m,
                &tx,
                mrp_rx,
                &mut comp_rx,
                base_changed,
                comp_changed,
                &mut known,
            );
        };
        // The first send on a channel can allocate its locks, so it is not
        // measured.
        comp_tx.send_modify(|_| {});
        // The first call copies the MRP data and stores the MRP app and the
        // Companion title.
        run(&mut m, Some(&mut mrp_rx), true, false);
        assert_eq!(rx.borrow().state, Some(PlaybackState::Playing));
        assert_eq!(rx.borrow().elapsed, Some(10.0));

        let info = measure(|| {
            for i in 0..16 {
                let state = if i % 2 == 0 { C::Playing } else { C::Paused };
                comp_tx.send_modify(|c| {
                    c.state = Some(state);
                    c.elapsed = Some(f64::from(i));
                });
                run(&mut m, Some(&mut mrp_rx), false, true);
            }
        });
        assert_eq!(info.count_total, 0, "Companion change allocated {info:?}");
        assert_eq!(rx.borrow().state, Some(PlaybackState::Paused));
        assert_eq!(rx.borrow().elapsed, Some(15.0));

        let info = measure(|| {
            mrp_tx.send_modify(|np| np.elapsed = Some(20.0));
            run(&mut m, Some(&mut mrp_rx), true, false);
        });
        // The copy of the MRP data: app, app name, title and artist.
        assert!(info.count_total <= 4, "MRP change allocated {info:?}");
        assert_eq!(rx.borrow().elapsed, Some(20.0));

        // The merge does not set the artist, so only a copy brings the new one.
        mrp_tx.send_modify(|np| np.artist = Some("Other".into()));
        let info = measure(|| run(&mut m, Some(&mut mrp_rx), false, true));
        // A Companion wake that also sees an MRP change: the same copy.
        assert!(info.count_total <= 4, "Companion wake allocated {info:?}");
        assert_eq!(rx.borrow().artist.as_deref(), Some("Other"));

        // Nothing plays: the empty value needs no copy. An MRP change keeps
        // the value empty.
        mrp_tx.send_modify(|np| np.title = None);
        comp_tx.send_modify(|c| c.state = Some(C::Stopped));
        assert_ne!(*rx.borrow(), NowPlaying::default());
        let info = measure(|| run(&mut m, Some(&mut mrp_rx), false, true));
        assert_eq!(info.count_total, 0, "empty value allocated {info:?}");
        assert_eq!(*rx.borrow(), NowPlaying::default());
        mrp_tx.send_modify(|np| np.artist = Some("Third".into()));
        run(&mut m, Some(&mut mrp_rx), true, false);
        assert_eq!(*rx.borrow(), NowPlaying::default());
        // Something plays again: a Companion change copies the MRP data.
        comp_tx.send_modify(|c| c.state = Some(C::Playing));
        let info = measure(|| run(&mut m, Some(&mut mrp_rx), false, true));
        // App, app name and artist.
        assert!(info.count_total <= 3, "copy after empty allocated {info:?}");
        assert_eq!(rx.borrow().artist.as_deref(), Some("Third"));
        assert_eq!(rx.borrow().app, mrp_rx.borrow().app);
        // With a title again, a Companion change sets the fields in place.
        mrp_tx.send_modify(|np| np.title = Some("Nocturne".into()));
        run(&mut m, Some(&mut mrp_rx), true, false);
        assert_ne!(rx.borrow().elapsed, Some(40.0));
        let info = measure(|| {
            comp_tx.send_modify(|c| c.elapsed = Some(40.0));
            run(&mut m, Some(&mut mrp_rx), false, true);
        });
        assert_eq!(info.count_total, 0, "change after empty allocated {info:?}");
        assert_eq!(rx.borrow().elapsed, Some(40.0));

        m.mrp_closed();
        let info = measure(|| {
            comp_tx.send_modify(|c| c.elapsed = Some(30.0));
            run(&mut m, None, true, true);
        });
        // Without MRP: the title in the copy of the Companion data.
        assert!(info.count_total <= 1, "Companion only allocated {info:?}");
        assert_eq!(rx.borrow().elapsed, Some(30.0));
        assert_eq!(rx.borrow().app, None);
        // A Companion duration change reaches the value.
        let before = rx.borrow().duration;
        comp_tx.send_modify(|c| c.duration = Some(99.0));
        run(&mut m, None, true, true);
        assert_ne!(rx.borrow().duration, before);
        assert_eq!(rx.borrow().duration, Some(99.0));
    }
}
