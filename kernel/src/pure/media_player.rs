// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Minimizable YouTube video/audio player state model.
//! Pure `no_std` + `alloc` model with checked arithmetic, no floats, and zero `unsafe`.

#[cfg(test)]
extern crate alloc;

use alloc::{string::String, vec::Vec};

/// Default prebaked YouTube playlist URL.
pub const DEFAULT_YT_PLAYLIST_URL: &str =
    "https://www.youtube.com/watch?v=rC9_okNzUNk&list=PLxN-dGpDW0gMFQOShdWhMV78aFy4UeT64&pp=8AUB0gcJCXgDOCosWNinsAgC";

/// Maximum player volume percentage (`0..=100`).
pub const MAX_VOLUME: u8 = 100;

/// Default player volume percentage.
pub const DEFAULT_VOLUME: u8 = 80;

/// Playback transport state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayState {
    Stopped,
    Playing,
    Paused,
}

/// Player window visibility state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowMode {
    Visible,
    MinimizedToTray,
}

/// Playlist loop behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopMode {
    Off,
    Playlist,
    Track,
}

/// Single playlist entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistItem {
    pub id: String,
    pub title: String,
    pub url: String,
}

/// Minimizable YouTube video/audio player controller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YouTubePlayer {
    playlist_url: String,
    items: Vec<PlaylistItem>,
    current_index: usize,
    state: PlayState,
    window_mode: WindowMode,
    audio_active: bool,
    video_active: bool,
    volume: u8,
    muted: bool,
    loop_mode: LoopMode,
    shuffle: bool,
    shuffle_state: u64,
}

impl YouTubePlayer {
    /// Create a player bound to `playlist_url`.
    pub fn new(playlist_url: &str) -> Self {
        Self {
            playlist_url: String::from(playlist_url),
            items: Vec::new(),
            current_index: 0,
            state: PlayState::Stopped,
            window_mode: WindowMode::Visible,
            audio_active: false,
            video_active: false,
            volume: DEFAULT_VOLUME,
            muted: false,
            loop_mode: LoopMode::Off,
            shuffle: false,
            shuffle_state: 0x9E37_79B9_7F4A_7C15,
        }
    }

    /// Create a player initialized with [`DEFAULT_YT_PLAYLIST_URL`].
    pub fn with_default_playlist() -> Self {
        let mut player = Self::new(DEFAULT_YT_PLAYLIST_URL);
        player.add_track("rC9_okNzUNk", "Default Playlist Track 1", DEFAULT_YT_PLAYLIST_URL);
        player
    }

    pub fn add_track(&mut self, id: &str, title: &str, url: &str) {
        self.items.push(PlaylistItem {
            id: String::from(id),
            title: String::from(title),
            url: String::from(url),
        });
    }

    /// Start or resume playback. Returns `false` if the playlist is empty.
    pub fn play(&mut self) -> bool {
        if self.items.is_empty() {
            return false;
        }
        self.state = PlayState::Playing;
        self.audio_active = true;
        self.video_active = self.window_mode == WindowMode::Visible;
        true
    }

    pub fn pause(&mut self) {
        if self.state == PlayState::Playing {
            self.state = PlayState::Paused;
            self.audio_active = false;
            self.video_active = false;
        }
    }

    pub fn stop(&mut self) {
        self.state = PlayState::Stopped;
        self.audio_active = false;
        self.video_active = false;
    }

    /// Minimize the player window to the system tray while keeping audio playing in the background.
    pub fn minimize_to_tray(&mut self) {
        self.window_mode = WindowMode::MinimizedToTray;
        self.video_active = false;
        self.audio_active = self.state == PlayState::Playing;
    }

    /// Restore the player window from the system tray.
    pub fn restore_window(&mut self) {
        self.window_mode = WindowMode::Visible;
        self.video_active = self.state == PlayState::Playing;
        self.audio_active = self.state == PlayState::Playing;
    }

    /// Set volume clamped to `0..=100`.
    pub fn set_volume(&mut self, volume: u8) {
        self.volume = if volume > MAX_VOLUME { MAX_VOLUME } else { volume };
    }

    pub fn volume_up(&mut self, step: u8) {
        let next = self.volume.checked_add(step).unwrap_or(MAX_VOLUME);
        self.set_volume(next);
    }

    pub fn volume_down(&mut self, step: u8) {
        self.volume = self.volume.checked_sub(step).unwrap_or(0);
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
    }

    pub fn set_loop_mode(&mut self, mode: LoopMode) {
        self.loop_mode = mode;
    }

    pub fn set_shuffle(&mut self, enabled: bool) {
        self.shuffle = enabled;
    }

    pub fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
    }

    /// Advance to the next track according to `loop_mode` and `shuffle`.
    pub fn next_track(&mut self) -> Option<&PlaylistItem> {
        let len = self.items.len();
        if len == 0 {
            return None;
        }
        if self.loop_mode == LoopMode::Track {
            return self.items.get(self.current_index);
        }
        if self.shuffle && len > 1 {
            let next = self.next_shuffle_index(len);
            self.current_index = next;
            return self.items.get(self.current_index);
        }
        let next = self.current_index.checked_add(1).unwrap_or(len);
        if next < len {
            self.current_index = next;
            self.items.get(self.current_index)
        } else if self.loop_mode == LoopMode::Playlist {
            self.current_index = 0;
            self.items.get(self.current_index)
        } else {
            self.stop();
            None
        }
    }

    /// Move to the previous track according to `loop_mode`.
    pub fn prev_track(&mut self) -> Option<&PlaylistItem> {
        let len = self.items.len();
        if len == 0 {
            return None;
        }
        if self.loop_mode == LoopMode::Track {
            return self.items.get(self.current_index);
        }
        if let Some(prev) = self.current_index.checked_sub(1) {
            self.current_index = prev;
        } else if self.loop_mode == LoopMode::Playlist {
            self.current_index = len.checked_sub(1).unwrap_or(0);
        } else {
            self.current_index = 0;
        }
        self.items.get(self.current_index)
    }

    fn next_shuffle_index(&mut self, len: usize) -> usize {
        // Deterministic integer xorshift64 step (no floats, no unsafe).
        let mut x = self.shuffle_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.shuffle_state = if x == 0 { 1 } else { x };
        let candidate = (self.shuffle_state as usize) % len;
        if candidate == self.current_index {
            candidate.checked_add(1).map(|v| v % len).unwrap_or(0)
        } else {
            candidate
        }
    }

    pub fn playlist_url(&self) -> &str {
        &self.playlist_url
    }

    pub const fn state(&self) -> PlayState {
        self.state
    }

    pub const fn window_mode(&self) -> WindowMode {
        self.window_mode
    }

    pub const fn is_audio_playing(&self) -> bool {
        self.audio_active
    }

    pub const fn is_video_playing(&self) -> bool {
        self.video_active
    }

    pub const fn volume(&self) -> u8 {
        self.volume
    }

    pub const fn effective_volume(&self) -> u8 {
        if self.muted { 0 } else { self.volume }
    }

    pub const fn is_muted(&self) -> bool {
        self.muted
    }

    pub const fn loop_mode(&self) -> LoopMode {
        self.loop_mode
    }

    pub const fn is_shuffle(&self) -> bool {
        self.shuffle
    }

    pub const fn current_index(&self) -> usize {
        self.current_index
    }

    pub fn current_track(&self) -> Option<&PlaylistItem> {
        self.items.get(self.current_index)
    }

    pub fn track_count(&self) -> usize {
        self.items.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    #[test]
    fn default_playlist_and_transport_minimize_restore() {
        let mut p = YouTubePlayer::with_default_playlist();
        assert_eq!(p.playlist_url(), DEFAULT_YT_PLAYLIST_URL);
        assert_eq!(p.state(), PlayState::Stopped);
        assert!(!p.is_audio_playing() && !p.is_video_playing());

        assert!(p.play());
        assert_eq!(p.state(), PlayState::Playing);
        assert!(p.is_audio_playing() && p.is_video_playing());

        // Minimizing to tray keeps audio playing in background while pausing video.
        p.minimize_to_tray();
        assert_eq!(p.window_mode(), WindowMode::MinimizedToTray);
        assert_eq!(p.state(), PlayState::Playing);
        assert!(p.is_audio_playing());
        assert!(!p.is_video_playing());

        // Restoring window resumes video alongside audio.
        p.restore_window();
        assert_eq!(p.window_mode(), WindowMode::Visible);
        assert!(p.is_audio_playing() && p.is_video_playing());

        p.pause();
        assert_eq!(p.state(), PlayState::Paused);
        assert!(!p.is_audio_playing() && !p.is_video_playing());

        p.stop();
        assert_eq!(p.state(), PlayState::Stopped);
    }

    #[test]
    fn volume_bounds_and_mute() {
        let mut p = YouTubePlayer::with_default_playlist();
        assert_eq!(p.volume(), DEFAULT_VOLUME);
        p.set_volume(150);
        assert_eq!(p.volume(), MAX_VOLUME);
        p.volume_up(50);
        assert_eq!(p.volume(), MAX_VOLUME);
        p.volume_down(120);
        assert_eq!(p.volume(), 0);
        p.set_volume(45);
        assert_eq!(p.effective_volume(), 45);
        p.toggle_mute();
        assert!(p.is_muted());
        assert_eq!(p.effective_volume(), 0);
        p.toggle_mute();
        assert_eq!(p.effective_volume(), 45);
    }

    #[test]
    fn next_prev_loop_and_shuffle() {
        let mut p = YouTubePlayer::new(DEFAULT_YT_PLAYLIST_URL);
        assert!(!p.play());
        p.add_track("t1", "Track 1", "https://www.youtube.com/watch?v=1");
        p.add_track("t2", "Track 2", "https://www.youtube.com/watch?v=2");
        p.add_track("t3", "Track 3", "https://www.youtube.com/watch?v=3");
        assert!(p.play());

        assert_eq!(p.next_track().unwrap().id, "t2");
        assert_eq!(p.next_track().unwrap().id, "t3");
        assert!(p.next_track().is_none());
        assert_eq!(p.state(), PlayState::Stopped);

        p.set_loop_mode(LoopMode::Playlist);
        assert!(p.play());
        assert_eq!(p.next_track().unwrap().id, "t1");
        assert_eq!(p.prev_track().unwrap().id, "t3");

        p.set_loop_mode(LoopMode::Track);
        assert_eq!(p.next_track().unwrap().id, "t3");
        assert_eq!(p.prev_track().unwrap().id, "t3");

        p.set_loop_mode(LoopMode::Playlist);
        p.toggle_shuffle();
        assert!(p.is_shuffle());
        let before = p.current_index();
        let after = p.next_track().unwrap().id.clone();
        assert_ne!(after, format!("t{}", before + 1));
    }
}
