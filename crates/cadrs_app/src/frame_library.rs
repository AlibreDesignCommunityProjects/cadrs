//! **Save to profile library…** (a sketch's menu, and the Frame dialog's Custom profile): a small
//! dialog names the family and the size, and the sketch's closed regions are saved to the
//! person's profile library ([`cadrs_core::frame_library`]), where the Frame dialog lists them
//! as it lists the standard families and sizes. The family's select fills its field with a
//! family the library has.

use std::sync::Mutex;

use bevy::prelude::*;
use bevy::text::{FontWeight, Justify, LineBreak};
use bevy::ui_widgets::{Activate, observe};
use cadrs_core::FeatureId;
use cadrs_core::frame_library;
use cadrs_kernel::Region;
use cadrs_ui::i18n::{tr, tr_with};
use cadrs_ui::input::{TextInputField, set_field_text};
use cadrs_ui::prelude::*;
use cadrs_ui::{Button, DialogClose, Notification, Select, SelectChange, SelectState};

use crate::{ActiveDocument, AppState};

/// The family last saved to, offered first next time.
static LAST_FAMILY: Mutex<String> = Mutex::new(String::new());

/// The dialog's root: the sketch it saves.
#[derive(Component)]
struct SaveProfileDialog {
    sketch: FeatureId,
}

/// The sketch's closed regions, in its own coordinates.
pub fn sketch_regions(world: &World, sketch: FeatureId) -> Vec<Region> {
    let Some(el) = world
        .get_resource::<ActiveDocument>()
        .and_then(|d| d.active_element())
    else {
        return Vec::new();
    };
    let (groups, _) = cadrs_core::rebuild::sweep_groups(
        el.features(),
        &[],
        &[sketch],
        cadrs_core::BodyType::Solid,
    );
    groups
        .iter()
        .flat_map(|g| cadrs_core::brep::profile(g).regions)
        .collect()
}

/// Opens the dialog for `sketch`, its name as the size.
pub fn open(world: &mut World, sketch: FeatureId) {
    let Some(name) = world
        .get_resource::<ActiveDocument>()
        .and_then(|d| d.active_element())
        .and_then(|el| el.feature(sketch))
        .map(|f| f.name.clone())
    else {
        return;
    };
    let families: Vec<String> = frame_library::families()
        .into_iter()
        .map(|f| f.name)
        .collect();
    let family = LAST_FAMILY
        .lock()
        .ok()
        .map(|f| f.clone())
        .filter(|f| !f.is_empty())
        .or_else(|| families.first().cloned())
        .unwrap_or_default();
    let folder = frame_library::dir()
        .map(|d| d.display().to_string())
        .unwrap_or_default();
    let theme = world.resource::<Theme>().clone();
    let (tb, tf) = (theme.clone(), theme.clone());
    world.commands().spawn((
        Dialog::new("frame-profile-dialog")
            .title(tr("model-frame-save-profile-title"))
            .width(440.0)
            .body(move |b| {
                let t = &tb;
                label(b, t, "model-frame-save-profile-family");
                b.spawn(Node {
                    column_gap: Val::Px(4.0),
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|r| {
                    r.spawn(
                        TextInput::new("frame-profile-family")
                            .placeholder(tr("model-frame-save-profile-family-placeholder"))
                            .value(family)
                            .width(Val::Px(330.0))
                            .build(t),
                    );
                    if !families.is_empty() {
                        let mut s = Select::new("frame-profile-family-pick").option("▾", true);
                        for f in &families {
                            s = s.option(f.clone(), true);
                        }
                        r.spawn(Node {
                            width: Val::Px(44.0),
                            flex_shrink: 0.0,
                            ..default()
                        })
                        .with_child((
                            s.selected(0).build(t),
                            cadrs_ui::Tooltip::new(tr("model-frame-save-profile-pick")),
                            observe(on_pick_family),
                        ));
                    }
                });
                label(b, t, "model-frame-save-profile-size");
                b.spawn(
                    TextInput::new("frame-profile-size")
                        .value(name)
                        .select_all_on_focus()
                        .autofocus()
                        .width(Val::Px(330.0))
                        .build(t),
                );
                // The folder path has no spaces to break at, so words may break mid-word.
                b.spawn((
                    Name::new("frame-profile-note"),
                    t.paragraph(
                        tr_with("model-frame-save-profile-note", &[("folder", &folder)]),
                        t.font_sm,
                        t.muted_foreground,
                    ),
                ))
                .insert((
                    TextLayout::new(Justify::Left, LineBreak::WordOrCharacter),
                    Node {
                        max_width: Val::Percent(100.0),
                        margin: UiRect::top(Val::Px(8.0)),
                        ..default()
                    },
                ));
            })
            .footer(move |f| {
                let t = &tf;
                f.spawn((
                    Button::new("frame-profile-save")
                        .label(tr("common-save"))
                        .primary()
                        .build(t),
                    observe(|_: On<Activate>, mut commands: Commands| {
                        commands.queue(accept);
                    }),
                ));
                f.spawn((
                    Button::new("frame-profile-cancel")
                        .label(tr("common-cancel"))
                        .build(t),
                    observe(
                        |_: On<Activate>,
                         q: Query<Entity, With<SaveProfileDialog>>,
                         mut commands: Commands| {
                            for e in &q {
                                commands.trigger(DialogClose { entity: e });
                            }
                        },
                    ),
                ));
            })
            .build(&theme),
        SaveProfileDialog { sketch },
        DespawnOnExit(AppState::Document),
    ));
    world.flush();
}

fn label(b: &mut ChildSpawner, t: &Theme, key: &str) {
    b.spawn((
        t.text(tr(key), t.font_sm, FontWeight::NORMAL, t.muted_foreground),
        Node {
            margin: UiRect::new(Val::ZERO, Val::ZERO, Val::Px(6.0), Val::Px(2.0)),
            ..default()
        },
    ));
}

/// A family picked from the select goes into the family's field.
fn on_pick_family(ev: On<SelectChange>, mut q: Query<&mut SelectState>, mut commands: Commands) {
    let Ok(mut state) = q.get_mut(ev.entity) else {
        return;
    };
    if ev.index == 0 {
        return;
    }
    let Some(family) = state.options.get(ev.index).map(|o| o.0.clone()) else {
        return;
    };
    state.selected = 0;
    commands.queue(move |w: &mut World| set_field_text(w, "frame-profile-family-field", &family));
}

fn field_value(world: &mut World, field: &str) -> String {
    let mut q = world.query_filtered::<(&Name, &bevy::text::EditableText), With<TextInputField>>();
    q.iter(world)
        .find(|(n, _)| n.as_str() == field)
        .map(|(_, t)| t.value().to_string())
        .unwrap_or_default()
}

fn notify(world: &mut World, n: Notification) {
    let theme = world.resource::<Theme>().clone();
    let mut commands = world.commands();
    cadrs_ui::show_notification(&mut commands, &theme, n);
    world.flush();
}

/// Save: the sketch's regions as the family's size (replacing one of that name).
fn accept(world: &mut World) {
    let mut q = world.query::<(Entity, &SaveProfileDialog)>();
    let Some((dialog, sketch)) = q.iter(world).next().map(|(e, d)| (e, d.sketch)) else {
        return;
    };
    let family = field_value(world, "frame-profile-family-field");
    let size = field_value(world, "frame-profile-size-field");
    let (Some(family), Some(size)) = (
        frame_library::valid_name(&family).map(str::to_string),
        frame_library::valid_name(&size).map(str::to_string),
    ) else {
        notify(
            world,
            Notification::error(tr("model-frame-save-profile-bad-name")),
        );
        return;
    };
    let regions = sketch_regions(world, sketch);
    if regions.is_empty() {
        notify(
            world,
            Notification::error(tr("model-frame-save-profile-no-regions")),
        );
        return;
    }
    let replaced = frame_library::exists(&family, &size);
    match frame_library::save(&family, &size, regions) {
        Ok(_) => {
            if let Ok(mut f) = LAST_FAMILY.lock() {
                *f = family.clone();
            }
            let key = if replaced {
                "model-frame-save-profile-replaced"
            } else {
                "model-frame-save-profile-saved"
            };
            let message = tr_with(key, &[("family", &family), ("size", &size)]);
            notify(world, Notification::info(message));
            world.trigger(DialogClose { entity: dialog });
        }
        Err(e) => notify(world, Notification::error(e)),
    }
}
