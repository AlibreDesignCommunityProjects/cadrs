//! A page that stopped starts again with the feature flags off (the browser build).
//!
//! A feature flag turns on experimental work, which may panic; in a page a panic stops the app,
//! and with the flag kept on it stopped again at every load. So [`begin`], as the page starts,
//! leaves [`MARKER`] in the documents' folder, the panic hook leaves it too, and the app takes it
//! away once it has run [`SETTLED_FRAMES`] frames. Found at the next start (the last run
//! panicked, or stopped before it got going), the preferences' flags are turned off and the bell
//! says so.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use cadrs_core::preferences::{FeatureFlags, Preferences};
use cadrs_ui::i18n::tr;

use crate::notifications::{Notice, Notifications};

/// Left in the documents' folder while a run isn't known to have gone well.
pub const MARKER: &str = ".starting";

/// Frames run before a start counts as gone well.
pub const SETTLED_FRAMES: u32 = 120;

/// The start's state, for [`SafeStartPlugin`].
#[derive(Resource, Debug, Clone)]
pub struct SafeStart {
    root: PathBuf,
    /// The flags turned off at this start, because the last run didn't end well.
    pub turned_off: Option<FeatureFlags>,
    frames: u32,
}

/// As the page starts: turns the feature flags off if the last run didn't end well, leaves
/// [`MARKER`], and installs a panic hook that leaves it again.
pub fn begin(root: &Path) -> SafeStart {
    let turned_off = recover(root);
    leave_marker(root);
    let hook_root = root.to_path_buf();
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        leave_marker(&hook_root);
        hook(info);
    }));
    SafeStart {
        root: root.to_path_buf(),
        turned_off,
        frames: 0,
    }
}

/// When [`MARKER`] is there: takes it away and turns the preferences' feature flags off. The
/// flags that were on, if any.
pub fn recover(root: &Path) -> Option<FeatureFlags> {
    let marker = root.join(MARKER);
    if !cadrs_fs::exists(&marker) {
        return None;
    }
    let _ = cadrs_fs::remove_file(&marker);
    let mut prefs = Preferences::load(root);
    let was = prefs.feature_flags;
    if was == FeatureFlags::default() {
        return None;
    }
    prefs.feature_flags = FeatureFlags::default();
    if let Err(e) = prefs.save(root) {
        error!("cannot turn the feature flags off: {e}");
        return None;
    }
    warn!("the last run didn't end well: the feature flags {was:?} are off");
    Some(was)
}

fn leave_marker(root: &Path) {
    let _ = cadrs_fs::write(root.join(MARKER), b"");
}

/// Takes [`MARKER`] away once the app has run a while, and tells of flags turned off.
pub struct SafeStartPlugin(pub SafeStart);

impl Plugin for SafeStartPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.0.clone())
            .add_systems(Update, settle);
    }
}

fn settle(mut start: ResMut<SafeStart>, notes: Option<ResMut<Notifications>>) {
    if start.frames > SETTLED_FRAMES {
        return;
    }
    start.frames += 1;
    if start.frames == 1
        && start.turned_off.is_some()
        && let Some(mut notes) = notes
    {
        notes.push(Notice {
            id: "feature-flags-off".into(),
            icon: "warning",
            title: tr("shell-notice-flags-off-title"),
            body: tr("shell-notice-flags-off-body"),
            unread: true,
        });
    }
    if start.frames == SETTLED_FRAMES {
        let _ = cadrs_fs::remove_file(start.root.join(MARKER));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cadrs-safe-start-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_run_that_did_not_end_well_turns_the_flags_off() {
        let root = root("flags");
        let mut prefs = Preferences::default();
        prefs.feature_flags.social = true;
        prefs.save(&root).unwrap();
        // No marker: the last run went well, the flags stay.
        assert_eq!(recover(&root), None);
        assert!(Preferences::load(&root).feature_flags.social);
        leave_marker(&root);
        let was = recover(&root).unwrap();
        assert!(was.social);
        assert_eq!(
            Preferences::load(&root).feature_flags,
            FeatureFlags::default()
        );
        assert!(!root.join(MARKER).exists());
        // With no flags on, a marker is just taken away.
        leave_marker(&root);
        assert_eq!(recover(&root), None);
        assert!(!root.join(MARKER).exists());
    }

    #[test]
    fn the_marker_goes_once_the_app_has_run_a_while() {
        let root = root("settle");
        leave_marker(&root);
        let mut app = App::new();
        app.init_resource::<Notifications>();
        app.add_plugins(SafeStartPlugin(SafeStart {
            root: root.clone(),
            turned_off: Some(FeatureFlags {
                social: true,
                ..default()
            }),
            frames: 0,
        }));
        app.update();
        assert!(app.world().resource::<Notifications>().unread());
        assert!(root.join(MARKER).exists());
        for _ in 0..SETTLED_FRAMES {
            app.update();
        }
        assert!(!root.join(MARKER).exists());
    }
}
