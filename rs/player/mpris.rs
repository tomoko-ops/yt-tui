use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use tokio::sync::mpsc;
use zbus::connection::Builder;
use zbus::interface;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, Value};

#[derive(Debug, Clone)]
pub enum MprisCommand {
    Play,
    Pause,
    PlayPause,
    Next,
    Previous,
    Stop,
    SeekOffset(f64),
    SetPositionSecs(f64),
    SetVolume(f64),
    Raise,
    Quit,
}

#[derive(Debug, Clone, Default)]
pub struct MprisSnapshot {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track_id: String,
    pub art_url: Option<String>,
    pub length_secs: f64,
    pub position_secs: f64,
    pub volume: f64,
    pub is_playing: bool,
    pub is_paused: bool,
    pub shuffle: bool,
    pub loop_status: String,
}

impl MprisSnapshot {
    fn playback_status(&self) -> &'static str {
        if !self.is_playing {
            "Stopped"
        } else if self.is_paused {
            "Paused"
        } else {
            "Playing"
        }
    }

    fn metadata_map(&self) -> HashMap<&'static str, Value<'static>> {
        let mut map = HashMap::new();
        let obj_id = if self.track_id.is_empty() {
            "/org/mpris/MediaPlayer2/TrackList/NoTrack".to_string()
        } else {
            let safe: String = self
                .track_id
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            format!("/org/yt_tui/track/{safe}")
        };
        if let Ok(p) = ObjectPath::try_from(obj_id) {
            map.insert("mpris:trackid", Value::from(p));
        }
        if self.length_secs > 0.0 {
            map.insert(
                "mpris:length",
                Value::from((self.length_secs * 1_000_000.0) as i64),
            );
        }
        if !self.title.is_empty() {
            map.insert("xesam:title", Value::from(self.title.clone()));
        }
        if !self.artist.is_empty() {
            map.insert("xesam:artist", Value::from(vec![self.artist.clone()]));
        }
        if !self.album.is_empty() {
            map.insert("xesam:album", Value::from(self.album.clone()));
        }
        if let Some(art) = &self.art_url {
            if !art.is_empty() {
                map.insert("mpris:artUrl", Value::from(art.clone()));
            }
        }
        map
    }
}

struct MprisRoot {
    tx: mpsc::UnboundedSender<MprisCommand>,
}

#[interface(name = "org.mpris.MediaPlayer2")]
impl MprisRoot {
    fn raise(&self) {
        let _ = self.tx.send(MprisCommand::Raise);
    }
    fn quit(&self) {
        let _ = self.tx.send(MprisCommand::Quit);
    }
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn identity(&self) -> &str {
        "yt-tui"
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        "yt-tui"
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec!["https".into(), "http".into()]
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        vec!["audio/ogg".into(), "audio/mpeg".into(), "video/webm".into()]
    }
}

struct MprisPlayer {
    tx: mpsc::UnboundedSender<MprisCommand>,
    state: Arc<RwLock<MprisSnapshot>>,
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl MprisPlayer {
    fn next(&self) {
        let _ = self.tx.send(MprisCommand::Next);
    }
    fn previous(&self) {
        let _ = self.tx.send(MprisCommand::Previous);
    }
    fn pause(&self) {
        let _ = self.tx.send(MprisCommand::Pause);
    }
    fn play_pause(&self) {
        let _ = self.tx.send(MprisCommand::PlayPause);
    }
    fn stop(&self) {
        let _ = self.tx.send(MprisCommand::Stop);
    }
    fn play(&self) {
        let _ = self.tx.send(MprisCommand::Play);
    }
    fn seek(&self, offset_us: i64) {
        let _ = self
            .tx
            .send(MprisCommand::SeekOffset(offset_us as f64 / 1_000_000.0));
    }
    fn set_position(&self, _track_id: ObjectPath<'_>, position_us: i64) {
        let _ = self
            .tx
            .send(MprisCommand::SetPositionSecs(position_us as f64 / 1_000_000.0));
    }
    fn open_uri(&self, _uri: &str) {}

    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.state
            .read()
            .map(|s| s.playback_status().to_string())
            .unwrap_or_else(|_| "Stopped".to_string())
    }
    #[zbus(property)]
    fn loop_status(&self) -> String {
        self.state
            .read()
            .map(|s| s.loop_status.clone())
            .unwrap_or_else(|_| "None".to_string())
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn shuffle(&self) -> bool {
        self.state.read().map(|s| s.shuffle).unwrap_or(false)
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<&'static str, Value<'static>> {
        self.state
            .read()
            .map(|s| s.metadata_map())
            .unwrap_or_default()
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.state
            .read()
            .map(|s| (s.volume / 100.0).clamp(0.0, 1.0))
            .unwrap_or(0.75)
    }
    #[zbus(property)]
    fn set_volume(&self, vol: f64) {
        let _ = self
            .tx
            .send(MprisCommand::SetVolume((vol * 100.0).clamp(0.0, 100.0)));
    }
    #[zbus(property)]
    fn position(&self) -> i64 {
        self.state
            .read()
            .map(|s| (s.position_secs * 1_000_000.0) as i64)
            .unwrap_or(0)
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

#[derive(Clone)]
pub struct MprisHandle {
    state: Arc<RwLock<MprisSnapshot>>,
    notify_tx: mpsc::UnboundedSender<()>,
}

impl MprisHandle {
    pub async fn start(cmd_tx: mpsc::UnboundedSender<MprisCommand>) -> Option<Self> {
        let state = Arc::new(RwLock::new(MprisSnapshot {
            loop_status: "Playlist".to_string(),
            volume: 75.0,
            ..Default::default()
        }));
        let (notify_tx, mut notify_rx) = mpsc::unbounded_channel();

        let root = MprisRoot { tx: cmd_tx.clone() };
        let player = MprisPlayer {
            tx: cmd_tx,
            state: Arc::clone(&state),
        };

        let conn = Builder::session()
            .ok()?
            .name("org.mpris.MediaPlayer2.yt_tui")
            .ok()?
            .serve_at("/org/mpris/MediaPlayer2", root)
            .ok()?
            .serve_at("/org/mpris/MediaPlayer2", player)
            .ok()?
            .build()
            .await
            .ok()?;

        tokio::spawn(async move {
            let obj_server = conn.object_server();
            while notify_rx.recv().await.is_some() {
                // Drain coalesced notifications
                while notify_rx.try_recv().is_ok() {}
                if let Ok(iface_ref) = obj_server
                    .interface::<_, MprisPlayer>("/org/mpris/MediaPlayer2")
                    .await
                {
                    let emitter = SignalEmitter::new(&conn, "/org/mpris/MediaPlayer2")
                        .ok();
                    if let Some(em) = emitter {
                        let iface = iface_ref.get().await;
                        let _ = iface.playback_status_changed(&em).await;
                        let _ = iface.metadata_changed(&em).await;
                        let _ = iface.volume_changed(&em).await;
                        let _ = iface.loop_status_changed(&em).await;
                        let _ = iface.shuffle_changed(&em).await;
                    }
                }
            }
        });

        Some(Self { state, notify_tx })
    }

    pub fn update(&self, snap: MprisSnapshot) {
        if let Ok(mut guard) = self.state.write() {
            *guard = snap;
        }
        let _ = self.notify_tx.send(());
    }
}
