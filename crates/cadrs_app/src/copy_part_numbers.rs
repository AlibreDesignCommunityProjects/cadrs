//! A copy's part numbers: copying documents or a folder on the documents page, or duplicating or
//! pasting a Part Studio or Assembly tab, whose parts or assemblies have part numbers asks whether to
//! give the copies new numbers (**Generate next part number**, [`crate::part_numbering`]) or
//! keep them, with a warning that the numbers will then be duplicated.
//!
//! **Generate next part number** on a part or assembly that has a number asks first
//! ([`ask_overwrite`]).
//!
//! UI names: radio group `copy-part-numbers` (options `copy-part-numbers-new`,
//! `copy-part-numbers-keep`), its warning `copy-part-numbers-warning`; the Duplicate tab dialog
//! `duplicate-tab-dialog` and the tab Paste's `paste-tab-dialog`, with buttons `<dialog>-ok`,
//! `<dialog>-cancel`; the overwrite
//! question `overwrite-part-number-dialog` with `overwrite-part-number-ok`,
//! `overwrite-part-number-cancel`.

use bevy::prelude::*;
use bevy::text::FontWeight;
use cadrs_core::command::{Batch, Scope};
use cadrs_core::commands::DuplicateElement;
use cadrs_core::properties::{PropertyOwner, RenumberParts, numbered_owners};
use cadrs_core::{Document, DocumentId, ElementId};
use cadrs_ui::i18n::{tr, tr_with};
use cadrs_ui::prelude::*;
use cadrs_ui::{Button, RadioChange, RadioGroup, RadioGroupState};

use crate::{ActiveDocument, AppState};

const GROUP: &str = "copy-part-numbers";
const WARNING: &str = "copy-part-numbers-warning";

pub(crate) fn plugin(app: &mut App) {
    app.add_observer(on_choice);
}

/// The choice, in a dialog's body, for `count` numbered parts and assemblies: new numbers
/// chosen.
pub fn spawn_choice(b: &mut ChildSpawner, t: &Theme, count: usize) {
    let n = count.to_string();
    b.spawn((
        Text::new(tr_with("shell-copy-part-numbers", &[("count", n.as_str())])),
        t.font(t.font_base, FontWeight::EXTRA_BOLD),
        TextColor(t.foreground),
        Node {
            margin: UiRect::top(Val::Px(8.0)),
            ..default()
        },
    ));
    b.spawn(
        RadioGroup::new(GROUP)
            .option("copy-part-numbers-new", tr("shell-copy-part-numbers-new"))
            .option("copy-part-numbers-keep", tr("shell-copy-part-numbers-keep"))
            .selected(Some(0))
            .build(t),
    );
    b.spawn((
        Name::new(WARNING),
        Node {
            display: Display::None,
            padding: UiRect::axes(Val::Px(8.0), Val::Px(6.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(t.radius)),
            max_width: Val::Percent(100.0),
            ..default()
        },
        BackgroundColor(t.warning_banner_background),
        BorderColor::all(t.warning_banner_border),
        children![(
            Text::new(tr_with(
                "shell-copy-part-numbers-warning",
                &[("count", n.as_str())]
            )),
            t.font(t.font_base, FontWeight::NORMAL),
            TextColor(t.foreground),
        )],
    ));
}

/// The warning shows while Keep is chosen.
fn on_choice(ev: On<RadioChange>, names: Query<&Name>, mut nodes: Query<(&Name, &mut Node)>) {
    if names.get(ev.entity).map(|n| n.as_str()) != Ok(GROUP) {
        return;
    }
    for (name, mut node) in &mut nodes {
        if name.as_str() == WARNING {
            node.display = if ev.index == 1 {
                Display::Flex
            } else {
                Display::None
            };
        }
    }
}

/// Whether the open dialog asks for new numbers (yes when it shows no choice).
pub fn renumber_chosen(world: &mut World) -> bool {
    let mut q = world.query::<(&Name, &RadioGroupState)>();
    q.iter(world)
        .find(|(n, _)| n.as_str() == GROUP)
        .is_none_or(|(_, s)| s.selected != Some(1))
}

/// The numbered parts and assemblies of every tab of `doc`.
pub fn numbered_in(doc: &Document) -> Vec<PropertyOwner> {
    let tabs: Vec<ElementId> = doc.elements.iter().map(|e| e.id).collect();
    numbered_owners(doc, &tabs)
}

/// Gives the parts and assemblies of the stored document `id` (a fresh copy) new numbers and
/// moves the scheme on.
pub fn renumber_stored(world: &mut World, store: &cadrs_core::Store, id: DocumentId) {
    let Ok(mut file) = store.load(id) else {
        return;
    };
    let owners = numbered_in(&file.document);
    if owners.is_empty() {
        return;
    }
    let cmd = RenumberParts {
        owners,
        scheme: world
            .get_resource::<crate::part_numbering::PartNumbering>()
            .map(|n| n.0.clone())
            .unwrap_or_default(),
    };
    let next = cmd.next(&file.document);
    if let Err(e) = cadrs_core::Command::apply(&cmd, &mut file.document) {
        warn!("cannot renumber the copy: {e}");
        return;
    }
    if let Err(e) = store.save(&file.document, &file.meta) {
        error!("cannot save the copy's part numbers: {e}");
        return;
    }
    crate::part_numbering::given_up_to(world, next);
}

#[derive(Component, Clone)]
struct OverwriteDialog(std::sync::Arc<dyn Fn(&mut World) + Send + Sync>);

/// Asks whether to replace `current` with the next part number; `then` runs on Overwrite.
pub fn ask_overwrite(
    world: &mut World,
    current: &str,
    then: impl Fn(&mut World) + Send + Sync + 'static,
) {
    let theme = world.resource::<Theme>().clone();
    let (tb, tf) = (theme.clone(), theme.clone());
    let question = tr_with(
        "shell-overwrite-part-number-question",
        &[("number", current)],
    );
    world.spawn((
        Dialog::new("overwrite-part-number-dialog")
            .title(tr("shell-overwrite-part-number"))
            .width(420.0)
            .body(move |b| {
                b.spawn((
                    Text::new(question),
                    tb.font(tb.font_base, FontWeight::NORMAL),
                    TextColor(tb.foreground),
                ));
            })
            .footer(move |f| {
                let t = &tf;
                f.spawn((
                    Button::new("overwrite-part-number-ok")
                        .label(tr("shell-overwrite-part-number-ok"))
                        .primary()
                        .build(t),
                    observe(|_: On<Activate>, mut commands: Commands| {
                        commands.queue(overwrite);
                    }),
                ));
                f.spawn((
                    Button::new("overwrite-part-number-cancel")
                        .label(tr("common-cancel"))
                        .build(t),
                    observe(
                        |_: On<Activate>,
                         q: Query<Entity, With<OverwriteDialog>>,
                         mut commands: Commands| {
                            for e in &q {
                                commands.trigger(DialogClose { entity: e });
                            }
                        },
                    ),
                ));
            })
            .build(&theme),
        OverwriteDialog(std::sync::Arc::new(then)),
        DespawnOnExit(AppState::Document),
    ));
}

fn overwrite(world: &mut World) {
    let mut q = world.query::<(Entity, &OverwriteDialog)>();
    let Some((dialog, d)) = q.iter(world).next().map(|(e, d)| (e, d.clone())) else {
        return;
    };
    world.trigger(DialogClose { entity: dialog });
    (d.0)(world);
}

/// The dialog asking about a tab copy's part numbers; the closure adds the copy, with new
/// numbers when given true.
#[derive(Component, Clone)]
struct CopyTabsDialog(std::sync::Arc<dyn Fn(&mut World, bool) + Send + Sync>);

/// The tab menu's **Duplicate**: at once when the tab has no part numbers, else after asking.
pub fn duplicate_tab(world: &mut World, source: ElementId) {
    let id = ElementId::new();
    add_tabs(
        world,
        "duplicate-tab",
        tr("shell-doc-duplicate-tab"),
        tr("shell-doc-duplicate"),
        DuplicateElement { source, id },
        vec![id],
        id,
    );
}

/// Runs `cmd`, which adds the tabs `tabs`, and opens `open`: at once when the new tabs have no
/// part numbers, else after asking (dialog `<name>-dialog`, buttons `<name>-ok`, `<name>-cancel`)
/// whether to give them new ones, done in the same undo step.
pub fn add_tabs<C: cadrs_core::Command + Clone + Send + Sync + 'static>(
    world: &mut World,
    name: &'static str,
    title: String,
    ok: String,
    cmd: C,
    tabs: Vec<ElementId>,
    open: ElementId,
) {
    // A read-only document refuses the command itself, without asking first.
    let count = world
        .get_resource::<ActiveDocument>()
        .filter(|d| d.read_only.is_none())
        .map(|d| {
            let mut probe = d.doc.clone();
            match cadrs_core::Command::apply(&cmd, &mut probe) {
                Ok(()) => numbered_owners(&probe, &tabs).len(),
                Err(_) => 0,
            }
        })
        .unwrap_or(0);
    let run =
        move |w: &mut World, renumber: bool| run_adding(w, cmd.clone(), &tabs, open, renumber);
    if count == 0 {
        run(world, false);
        return;
    }
    let theme = world.resource::<Theme>().clone();
    let (tb, tf) = (theme.clone(), theme.clone());
    world.spawn((
        Dialog::new(format!("{name}-dialog"))
            .title(title)
            .width(420.0)
            .body(move |b| spawn_choice(b, &tb, count))
            .footer(move |f| {
                let t = &tf;
                f.spawn((
                    Button::new(format!("{name}-ok"))
                        .label(ok)
                        .primary()
                        .build(t),
                    observe(|_: On<Activate>, mut commands: Commands| {
                        commands.queue(confirm);
                    }),
                ));
                f.spawn((
                    Button::new(format!("{name}-cancel"))
                        .label(tr("common-cancel"))
                        .build(t),
                    observe(
                        |_: On<Activate>,
                         q: Query<Entity, With<CopyTabsDialog>>,
                         mut commands: Commands| {
                            for e in &q {
                                commands.trigger(DialogClose { entity: e });
                            }
                        },
                    ),
                ));
            })
            .build(&theme),
        CopyTabsDialog(std::sync::Arc::new(run)),
        DespawnOnExit(AppState::Document),
    ));
}

fn confirm(world: &mut World) {
    let mut q = world.query::<(Entity, &CopyTabsDialog)>();
    let Some((dialog, d)) = q.iter(world).next().map(|(e, d)| (e, d.clone())) else {
        return;
    };
    let renumber = renumber_chosen(world);
    world.trigger(DialogClose { entity: dialog });
    (d.0)(world, renumber);
}

/// Runs `cmd` (adding `tabs`), their part numbers new ones when `renumber`; one undo step.
fn run_adding<C: cadrs_core::Command + Send + Sync + 'static>(
    world: &mut World,
    cmd: C,
    tabs: &[ElementId],
    open: ElementId,
    renumber: bool,
) {
    let scheme = world
        .get_resource::<crate::part_numbering::PartNumbering>()
        .map(|n| n.0.clone())
        .unwrap_or_default();
    let Some(mut doc) = world.get_resource_mut::<ActiveDocument>() else {
        return;
    };
    let (result, next) = if renumber {
        // The numbers are planned on the document with the copy in it.
        let mut probe = doc.doc.clone();
        match cadrs_core::Command::apply(&cmd, &mut probe) {
            Ok(()) => {
                let renumber = RenumberParts {
                    owners: numbered_owners(&probe, tabs),
                    scheme,
                };
                let next = renumber.next(&probe);
                let batch = Batch {
                    label: cadrs_core::Command::label(&cmd),
                    scope: Scope::Whole,
                    commands: vec![Box::new(cmd), Box::new(renumber)],
                };
                (doc.execute(&batch), Some(next))
            }
            Err(e) => (Err(e), None),
        }
    } else {
        (doc.execute(&cmd), None)
    };
    match result {
        Ok(()) => {
            doc.set_active(open);
            if let Some(next) = next {
                crate::part_numbering::given_up_to(world, next);
            }
        }
        // A read-only document says so itself.
        Err(_) if doc.read_only.is_some() => {}
        Err(e) => crate::linked::error_toast(world, e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadrs_core::PartProps;
    use cadrs_core::properties::{PropertyKey, text};
    use cadrs_core::{FeatureId, PartId};

    fn world_with_numbered_part() -> (World, ElementId, PartId) {
        let mut doc = Document::new("Copy");
        let ps = doc.elements[0].id;
        let part = PartId::new(FeatureId::new(), 0);
        let mut p = PartProps::new(part);
        p.properties.part_number = Some("PRT-000001".into());
        doc.element_mut(ps)
            .unwrap()
            .part_props_mut()
            .unwrap()
            .push(p);
        let mut world = World::new();
        world.insert_resource(ActiveDocument::new(doc));
        world.init_resource::<crate::part_numbering::PartNumbering>();
        (world, ps, part)
    }

    fn copy_number(world: &World, source: ElementId, part: PartId) -> String {
        let doc = &world.resource::<ActiveDocument>().doc;
        let copy = doc
            .elements
            .iter()
            .find(|e| e.id != source && !e.part_props().is_empty());
        text(
            doc,
            PropertyOwner::Part {
                element: copy.unwrap().id,
                part,
            },
            PropertyKey::PartNumber,
            None,
        )
    }

    #[test]
    fn duplicating_a_tab_can_give_its_parts_new_numbers() {
        let (mut world, ps, part) = world_with_numbered_part();
        let id = ElementId::new();
        run_adding(
            &mut world,
            DuplicateElement { source: ps, id },
            &[id],
            id,
            true,
        );
        let n = copy_number(&world, ps, part);
        assert!(!n.is_empty() && n != "PRT-000001", "{n}");
        let original = PropertyOwner::Part { element: ps, part };
        let doc = &world.resource::<ActiveDocument>().doc;
        assert_eq!(
            text(doc, original, PropertyKey::PartNumber, None),
            "PRT-000001"
        );
        assert!(
            world
                .resource::<crate::part_numbering::PartNumbering>()
                .0
                .next
                > 1
        );
    }

    #[test]
    fn duplicating_a_tab_can_keep_its_numbers() {
        let (mut world, ps, part) = world_with_numbered_part();
        let id = ElementId::new();
        run_adding(
            &mut world,
            DuplicateElement { source: ps, id },
            &[id],
            id,
            false,
        );
        assert_eq!(copy_number(&world, ps, part), "PRT-000001");
    }
}
