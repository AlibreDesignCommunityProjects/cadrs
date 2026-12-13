//! The assembly's **Linear pattern**, **Circular pattern** and **Pattern driven pattern**
//! dialogs (the toolbar's pattern buttons, or a pattern feature's Edit…).
//!
//! - **Instances to pattern**: the seeds, picked in the view or the list.
//! - **Direction** (Linear), **Axis** (Circular): a straight edge, a cylindrical face, a flat
//!   face, a circular edge, a default plane or an Origin axis; **Part pattern** (pattern
//!   driven): a face of a part made by a Part Studio pattern (or by the feature it copies).
//! - Count, distance or angle, Equal spacing, Opposite direction.
//! - **Instances to skip**: a copy (or its preview) clicked while this field is active leaves its
//!   place empty; its × in the list fills it again.
//! - The copies are previewed translucent; ✓ adds the feature with its copies as one undo step
//!   ([`cadrs_core::assembly::pattern::SetPattern`]).
//!
//! Names: `asm-pattern-dialog`, `asm-pattern-seeds`, `asm-pattern-direction`,
//! `asm-pattern-skip`, `asm-pattern-count`, `asm-pattern-distance`, `asm-pattern-equal` and
//! `asm-pattern-opposite`
//! (their checkboxes `…-checkbox`).

use std::collections::HashMap;
use std::sync::Arc;

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use cadrs_core::assembly::connector::{
    self, ConnectorFrame, EntityRef, ImplicitPoint, MateConnector, SurfaceKind,
};
use cadrs_core::assembly::mate::{MateFeature, MateId, MateKind, next_name};
use cadrs_core::assembly::pattern::{
    self, AssemblyPattern, PatternCopy, PatternSource, PatternType, SetPattern,
};
use cadrs_core::assembly::{Instance, InstanceId};
use cadrs_core::{ElementId, FeatureId};
use cadrs_sketch::units::Quantity;
use cadrs_ui::dialog_fields::OptionRow;
use cadrs_ui::i18n::{tr, tr_with};
use cadrs_ui::prelude::*;
use cadrs_ui::{
    CheckboxChange, FeatureDialogAccept, FeatureDialogCancel, NumberField, NumberFieldCommit,
    NumberFieldState, SelectionList, SelectionListActivate, SelectionListRemove,
    SelectionListState,
};

use crate::parts::PartCache;
use crate::viewport::{Pick, Selection, ViewportArea};
use crate::{ActiveDocument, AppState};

pub struct InstancePatternPlugin;

impl Plugin for InstancePatternPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (follow_selection, sync_dialog)
                .chain()
                .after(crate::parts::PartsSet)
                .run_if(in_state(AppState::Document)),
        )
        .add_systems(OnExit(AppState::Document), |mut commands: Commands| {
            commands.remove_resource::<PatternSession>()
        })
        .add_observer(on_accept)
        .add_observer(on_cancel)
        .add_observer(on_check)
        .add_observer(on_number)
        .add_observer(on_field)
        .add_observer(on_remove);
    }
}

/// The toolbar button that opens a pattern of type `t`.
pub fn toolbar_type(name: &str) -> Option<PatternType> {
    match name {
        "assembly-pattern" => Some(PatternType::Linear),
        "assembly-circular-pattern" => Some(PatternType::Circular),
        "assembly-driven-pattern" => Some(PatternType::Feature),
        _ => None,
    }
}

/// The list's and the toolbar's icon for a pattern of type `t`.
pub fn icon(t: PatternType) -> &'static str {
    match t {
        PatternType::Linear => "linear-pattern",
        PatternType::Circular => "circular-pattern",
        PatternType::Feature => "sketch-pattern",
    }
}

/// Which field takes the view's picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Seeds,
    Direction,
    Skip,
}

/// The open dialog.
#[derive(Resource, Debug, Clone)]
pub struct PatternSession {
    pub element: ElementId,
    pub id: MateId,
    pub name: String,
    pub editing: bool,
    pub pattern_type: PatternType,
    pub seeds: Vec<InstanceId>,
    /// The direction or axis; for a pattern-driven pattern, the patterned part's instance.
    pub direction: Option<MateConnector>,
    /// What the direction field shows.
    pub direction_label: String,
    /// A pattern-driven pattern's Part Studio pattern.
    pub feature: Option<FeatureId>,
    pub count: u32,
    /// mm (Linear) or degrees (Circular).
    pub distance: f64,
    pub equal_spacing: bool,
    pub opposite: bool,
    /// The copies kept from the feature edited.
    pub kept: Vec<PatternCopy>,
    /// The places left empty, by seed and step.
    pub skipped: Vec<(InstanceId, u32)>,
    pub field: Field,
}

#[derive(Component)]
struct PatternDialog;

#[derive(Component, Debug, Clone, PartialEq)]
struct DialogKey(String);

/// Ids of the previewed copies (not in the document).
const GHOST: u128 = 0x9a77_9057_0000_0000_0000_0000_0000_0000;

fn close_others(world: &mut World) {
    world.remove_resource::<super::relation_dialog::RelationSession>();
    super::mate_dialog::cancel(world);
    world.remove_resource::<super::group_dialog::GroupSession>();
    world.remove_resource::<super::replicate_dialog::ReplicateSession>();
    super::connector_tool::cancel(world);
    super::animate::stop(world);
}

/// The toolbar's pattern button: the selected part instances are the seeds.
pub fn open(world: &mut World, t: PatternType) {
    let Some(element) = super::begin_assembling(world) else {
        return;
    };
    let Some(model) = world
        .get_resource::<ActiveDocument>()
        .and_then(|d| super::active_model(d).cloned())
    else {
        return;
    };
    // (Read before the other dialogs close: closing the mate dialog clears the selection.)
    let seeds: Vec<InstanceId> = super::selected_instances(world.resource::<Selection>())
        .into_iter()
        .filter(|i| is_seed(&model, *i))
        .collect();
    close_others(world);
    world.resource_mut::<Selection>().0.clear();
    let (count, distance) = match t {
        PatternType::Linear => (2, 25.0),
        PatternType::Circular => (4, 360.0),
        PatternType::Feature => (0, 0.0),
    };
    world.insert_resource(PatternSession {
        element,
        id: MateId::new(),
        name: next_name(&model.mates, t.label()),
        editing: false,
        pattern_type: t,
        field: if seeds.is_empty() {
            Field::Seeds
        } else {
            Field::Direction
        },
        seeds,
        direction: None,
        direction_label: String::new(),
        feature: None,
        count,
        distance,
        equal_spacing: t == PatternType::Circular,
        opposite: false,
        kept: Vec::new(),
        skipped: Vec::new(),
    });
}

/// Edit… on a pattern feature.
pub fn edit(world: &mut World, id: MateId) {
    let Some(doc) = world.get_resource::<ActiveDocument>() else {
        return;
    };
    let Some(element) = super::active_assembly(doc) else {
        return;
    };
    let Some(f) = super::active_model(doc).and_then(|m| m.mate(id).cloned()) else {
        return;
    };
    let MateKind::Pattern(p) = f.kind else {
        return;
    };
    close_others(world);
    world.resource_mut::<Selection>().0.clear();
    let direction_label = match p.pattern_type {
        PatternType::Feature => source_label(world, &p),
        _ => direction_label(world, &p.direction),
    };
    let distance = match p.pattern_type {
        PatternType::Circular => p.distance.to_degrees(),
        _ => p.distance,
    };
    world.insert_resource(PatternSession {
        element,
        id,
        name: f.name,
        editing: true,
        pattern_type: p.pattern_type,
        seeds: p.seeds.clone(),
        direction: Some(p.direction),
        direction_label,
        feature: p.source.as_ref().map(|s| s.feature),
        count: p.count,
        distance,
        equal_spacing: p.equal_spacing,
        opposite: p.opposite,
        kept: p.copies.clone(),
        skipped: p.skipped.clone(),
        field: Field::Direction,
    });
}

/// A part instance (not a pattern's or Replicate's copy) can be a seed.
fn is_seed(model: &cadrs_core::assembly::Assembly, i: InstanceId) -> bool {
    model
        .instance(i)
        .is_some_and(|x| !x.source.is_composite() && !x.own && x.replicate.is_none())
}

fn instance_label(world: &World, i: InstanceId) -> String {
    world
        .resource::<PartCache>()
        .part_name(super::occurrence_part(i))
        .map(str::to_string)
        .unwrap_or_else(|| tr("asm-instance"))
}

/// "Edge of Flange <1>", "Origin Z axis", …
fn direction_label(world: &World, c: &MateConnector) -> String {
    if c.is_origin() {
        let z = c.frame.z;
        let axis = ["X", "Y", "Z"]
            .into_iter()
            .zip(0..3)
            .max_by(|a, b| z[a.1].abs().total_cmp(&z[b.1].abs()))
            .map(|a| a.0)
            .unwrap_or("Z");
        return tr_with("asm-pattern-origin-axis", &[("axis", axis)]);
    }
    let what = match (c.anchor, c.surface_kind()) {
        (_, Some(SurfaceKind::Line)) => tr("asm-pattern-edge"),
        (_, Some(SurfaceKind::Cylinder { .. })) => tr("asm-pattern-axis"),
        (_, Some(SurfaceKind::Plane)) => tr("asm-pattern-face-normal"),
        _ => tr("asm-pattern-axis"),
    };
    format!("{what} – {}", instance_label(world, c.instance))
}

/// "Circular pattern 1 – Flange <1>": the Part Studio pattern and the part it is on.
fn source_label(world: &World, p: &AssemblyPattern) -> String {
    let Some(s) = &p.source else {
        return String::new();
    };
    let feature = world
        .get_resource::<ActiveDocument>()
        .and_then(|d| {
            let model = super::active_model(d)?;
            let e = model
                .instance(p.direction.instance)
                .map(|i| i.source.element())?;
            Some(d.doc.element(e)?.feature(s.feature)?.name.clone())
        })
        .unwrap_or_else(|| tr("asm-pattern-part-pattern"));
    format!(
        "{feature} – {}",
        instance_label(world, p.direction.instance)
    )
}

/// The direction a pick gives (its connector and what the field shows).
fn direction_of(world: &mut World, pick: &Pick) -> Option<(MateConnector, String)> {
    let origin = |z: [f64; 3]| {
        let c = MateConnector::at(
            InstanceId::ORIGIN,
            ConnectorFrame::new([0.0; 3], z, [1.0, 0.0, 0.0]),
        );
        Some((c, String::new()))
    };
    let got = match pick {
        Pick::OriginAxis(a) => origin(a.dir()),
        Pick::Plane(k) => {
            let n = k.normal();
            origin([n.x as f64, n.y as f64, n.z as f64])
        }
        _ => {
            let (inst, entity) = super::connectors::entity_of(pick)?;
            let solid = solid_of(world, inst)?;
            if let Some((frame, kind)) = connector::surface_of(&solid, &entity)
                && matches!(
                    kind,
                    SurfaceKind::Line | SurfaceKind::Cylinder { .. } | SurfaceKind::Plane
                )
            {
                Some((
                    MateConnector::surface(inst, entity, frame, kind),
                    String::new(),
                ))
            } else if let EntityRef::Edge(e) = entity {
                connector::implicit_points(&solid, &entity)
                    .into_iter()
                    .find(|p| p.point == ImplicitPoint::CircleCenter(e))
                    .map(|p| (MateConnector::implicit(inst, &p), String::new()))
            } else {
                None
            }
        }
    };
    got.map(|(c, _)| {
        let l = direction_label(world, &c);
        (c, l)
    })
}

/// The source part of an occurrence of the active assembly.
fn solid_of(world: &mut World, inst: InstanceId) -> Option<Arc<cadrs_core::Solid>> {
    world.resource_scope(|world, mut parts: Mut<super::AssemblyParts>| {
        let doc = world.resource::<ActiveDocument>();
        let (_, element, part) = super::occurrence_source(doc, &parts, inst)?;
        let b = parts.build(&doc.doc, element)?;
        Some(b.part(part)?.solid.arc())
    })
}

/// The Part Studio pattern a pick on a part names: the pattern that made the picked face, else
/// one that copies the feature that made it, else the part's studio's first pattern.
fn source_of(world: &mut World, pick: &Pick) -> Option<(InstanceId, FeatureId, String)> {
    let (inst, entity) = super::connectors::entity_of(pick)?;
    let op = match entity {
        EntityRef::Face(f) => Some(f.op),
        EntityRef::Edge(e) => e.faces.first().map(|f| f.op),
        EntityRef::Vertex(_) => None,
    };
    let found = world.resource_scope(|world, mut parts: Mut<super::AssemblyParts>| {
        let doc = world.resource::<ActiveDocument>();
        let (_, element, _) = super::occurrence_source(doc, &parts, inst)?;
        let b = parts.build(&doc.doc, element)?;
        let el = doc.doc.element(element)?;
        let patterns: Vec<(FeatureId, &cadrs_core::pattern::PatternFeature)> = el
            .features()
            .iter()
            .filter(|f| b.dots.contains_key(&f.id))
            .filter_map(|f| match &f.kind {
                cadrs_core::document::FeatureKind::Pattern(p) => Some((f.id, p)),
                _ => None,
            })
            .collect();
        let made = |id: &FeatureId| op.is_some_and(|o| id.0 == o);
        let f = patterns
            .iter()
            .find(|(id, _)| made(id))
            .or_else(|| {
                patterns
                    .iter()
                    .find(|(_, p)| p.feature_seeds().iter().any(made))
            })
            .or(patterns.first())
            .map(|(id, _)| *id)?;
        Some((f, el.feature(f)?.name.clone()))
    })?;
    Some((inst, found.0, found.1))
}

fn follow_selection(
    selection: Res<Selection>,
    mut commands: Commands,
    session: Option<Res<PatternSession>>,
) {
    if session.is_none() || !selection.is_changed() || selection.0.is_empty() {
        return;
    }
    let picks = selection.0.clone();
    commands.queue(move |world: &mut World| {
        let Some(mut s) = world.get_resource::<PatternSession>().cloned() else {
            return;
        };
        let Some(model) = world
            .get_resource::<ActiveDocument>()
            .and_then(|d| super::active_model(d).cloned())
        else {
            return;
        };
        match s.field {
            Field::Seeds => {
                // Each pick toggles its instance.
                for i in picks.iter().filter_map(super::instance_of) {
                    if !is_seed(&model, i) {
                        continue;
                    }
                    match s.seeds.iter().position(|x| *x == i) {
                        Some(k) => {
                            s.seeds.remove(k);
                        }
                        None => s.seeds.push(i),
                    }
                }
            }
            Field::Skip => {
                // Each copy picked (made, or previewed) toggles its place.
                let planned: Vec<PatternCopy> = preview(world, &s)
                    .and_then(|(f, _)| f.pattern().map(|p| p.copies.clone()))
                    .unwrap_or_default();
                for i in picks.iter().filter_map(super::instance_of) {
                    let Some(c) = s
                        .kept
                        .iter()
                        .chain(planned.iter())
                        .find(|c| c.instance == i)
                    else {
                        continue;
                    };
                    let place = (c.seed, c.step);
                    match s.skipped.iter().position(|x| *x == place) {
                        Some(k) => {
                            s.skipped.remove(k);
                        }
                        None => s.skipped.push(place),
                    }
                }
            }
            Field::Direction if s.pattern_type == PatternType::Feature => {
                let Some((inst, f, name)) = picks.iter().find_map(|p| source_of(world, p)) else {
                    return;
                };
                s.direction = Some(MateConnector::at(inst, ConnectorFrame::default()));
                s.direction_label = format!("{name} – {}", instance_label(world, inst));
                s.feature = Some(f);
            }
            Field::Direction => {
                let Some((c, label)) = picks.iter().find_map(|p| direction_of(world, p)) else {
                    return;
                };
                s.direction = Some(c);
                s.direction_label = label;
            }
        }
        world.resource_mut::<Selection>().0.clear();
        world.insert_resource(s);
    });
}

fn on_field(
    ev: On<SelectionListActivate>,
    q: Query<&Name>,
    session: Option<ResMut<PatternSession>>,
) {
    let Some(mut s) = session else { return };
    let f = match q.get(ev.entity).map(|n| n.as_str()) {
        Ok("asm-pattern-seeds") => Field::Seeds,
        Ok("asm-pattern-direction") => Field::Direction,
        Ok("asm-pattern-skip") => Field::Skip,
        _ => return,
    };
    if s.field != f {
        s.field = f;
    }
}

/// An item's ×: a seed taken out, or a skipped place filled again.
fn on_remove(ev: On<SelectionListRemove>, q: Query<&Name>, mut commands: Commands) {
    let skip = match q.get(ev.entity).map(|n| n.as_str()) {
        Ok("asm-pattern-skip") => true,
        Ok("asm-pattern-seeds") => false,
        _ => return,
    };
    let i = ev.index;
    commands.queue(move |world: &mut World| {
        let Some(mut s) = world.get_resource_mut::<PatternSession>() else {
            return;
        };
        if skip && i < s.skipped.len() {
            s.skipped.remove(i);
        } else if !skip && i < s.seeds.len() {
            s.seeds.remove(i);
        }
    });
}

fn on_check(ev: On<CheckboxChange>, q: Query<&Name>, mut commands: Commands) {
    let name = q.get(ev.entity).map(|n| n.to_string()).unwrap_or_default();
    let on = ev.checked;
    commands.queue(move |world: &mut World| {
        let Some(mut s) = world.get_resource_mut::<PatternSession>() else {
            return;
        };
        match name.as_str() {
            "asm-pattern-equal-checkbox" => s.equal_spacing = on,
            "asm-pattern-opposite-checkbox" => s.opposite = on,
            _ => {}
        }
    });
}

fn on_number(
    ev: On<NumberFieldCommit>,
    q: Query<&Name>,
    mut q_state: Query<&mut NumberFieldState>,
    units: Res<crate::WorkspaceUnits>,
    session: Option<Res<PatternSession>>,
    mut commands: Commands,
) {
    let Some(t) = session.map(|s| s.pattern_type) else {
        return;
    };
    let name = q.get(ev.entity).map(|n| n.to_string()).unwrap_or_default();
    let quantity = match name.as_str() {
        "asm-pattern-count" => Quantity::Count,
        "asm-pattern-distance" if t == PatternType::Circular => Quantity::Angle,
        "asm-pattern-distance" => Quantity::Length,
        _ => return,
    };
    let text = ev.text.trim().to_string();
    let ok = |v: f64| {
        v.is_finite()
            && match quantity {
                Quantity::Count => (2.0..=pattern::MAX_COUNT as f64).contains(&v.round()),
                _ => v.abs() > 1e-9,
            }
    };
    let v = match units.0.eval(&text, quantity) {
        Ok(v) if ok(v) => v,
        _ => {
            if let Ok(mut st) = q_state.get_mut(ev.entity) {
                st.text = text;
                st.error = true;
            }
            return;
        }
    };
    if let Ok(mut st) = q_state.get_mut(ev.entity) {
        st.error = false;
    }
    let enter = ev.enter;
    commands.queue(move |world: &mut World| {
        let Some(mut s) = world.get_resource_mut::<PatternSession>() else {
            return;
        };
        match quantity {
            Quantity::Count => s.count = v.round() as u32,
            _ => s.distance = v,
        }
        if enter {
            world.resource_mut::<InputFocus>().clear();
        }
    });
}

/// The feature and its copies as ✓ would make them (the copies kept from an edit keep their
/// ids; new ones get `ids`).
fn plan(
    world: &mut World,
    s: &PatternSession,
    mut ids: impl FnMut() -> InstanceId,
) -> Option<(MateFeature, Vec<Instance>)> {
    let direction = s.direction?;
    let source = match (s.pattern_type, s.feature) {
        (PatternType::Feature, Some(f)) => {
            let read = world.resource_scope(|world, mut parts: Mut<super::AssemblyParts>| {
                let doc = world.resource::<ActiveDocument>();
                let (_, element, _) = super::occurrence_source(doc, &parts, direction.instance)?;
                let b = parts.build(&doc.doc, element)?;
                PatternSource::read(&b, f)
            });
            Some(read?)
        }
        (PatternType::Feature, None) => return None,
        _ => None,
    };
    let count = match &source {
        Some(src) => src.motions.len() as u32 + 1,
        None => s.count,
    };
    let distance = match s.pattern_type {
        PatternType::Circular => s.distance.to_radians(),
        _ => s.distance,
    };
    let p = AssemblyPattern {
        pattern_type: s.pattern_type,
        seeds: s.seeds.clone(),
        direction,
        opposite: s.opposite,
        count,
        distance: if s.pattern_type == PatternType::Feature {
            1.0
        } else {
            distance
        },
        equal_spacing: s.equal_spacing,
        copies: Vec::new(),
        skipped: s.skipped.clone(),
        source,
    };
    let (flat, solids): (
        cadrs_core::assembly::Assembly,
        HashMap<InstanceId, Arc<cadrs_core::Solid>>,
    ) = super::mate_dialog::model_and_solids(world)?;
    let model = world
        .get_resource::<ActiveDocument>()
        .and_then(|d| super::active_model(d).cloned())?;
    let (p, instances) =
        pattern::plan(&model, &flat, &solids, p, &s.kept, |_, _| ids(), s.id).ok()?;
    let mut f = MateFeature::new(s.id, s.name.clone(), MateKind::Pattern(p));
    if let Some(old) = model.mate(s.id) {
        f.suppressed = old.suppressed;
    }
    Some((f, instances))
}

fn accept(world: &mut World) {
    let Some(s) = world.get_resource::<PatternSession>().cloned() else {
        return;
    };
    let Some((feature, instances)) = plan(world, &s, InstanceId::new) else {
        return;
    };
    world.resource_mut::<super::AssemblyParts>().ghosts.clear();
    if super::run(
        world,
        &SetPattern {
            element: s.element,
            feature,
            instances,
        },
    ) {
        world.remove_resource::<PatternSession>();
        world.resource_mut::<Selection>().0.clear();
    }
}

fn on_accept(
    ev: On<FeatureDialogAccept>,
    q: Query<(), With<PatternDialog>>,
    mut commands: Commands,
) {
    if q.contains(ev.entity) {
        commands.queue(accept);
    }
}

fn on_cancel(
    ev: On<FeatureDialogCancel>,
    q: Query<(), With<PatternDialog>>,
    mut commands: Commands,
) {
    if q.contains(ev.entity) {
        commands.queue(|world: &mut World| {
            world.remove_resource::<PatternSession>();
            world.resource_mut::<super::AssemblyParts>().ghosts.clear();
            world.resource_mut::<Selection>().0.clear();
        });
    }
}

/// [`plan`] with the previewed copies' ids (the same on every call).
fn preview(world: &mut World, s: &PatternSession) -> Option<(MateFeature, Vec<Instance>)> {
    let mut n = 0;
    plan(world, s, || {
        n += 1;
        InstanceId::from_u128(GHOST + n)
    })
}

/// Whether a part of the view is a previewed copy.
fn is_ghost_part(p: &cadrs_core::PartId) -> bool {
    (p.feature.0.as_u128() >> 64) == (GHOST >> 64)
}

fn sync_dialog(
    world: &mut World,
    q_open: &mut QueryState<Entity, With<PatternDialog>>,
    mut dimmed: Local<Vec<cadrs_core::PartId>>,
) {
    let Some(s) = world.get_resource::<PatternSession>().cloned() else {
        let old: Vec<Entity> = q_open.iter(world).collect();
        for e in old {
            world.entity_mut(e).despawn();
        }
        let mut cache = world.resource_mut::<PartCache>();
        if cache
            .transparent
            .iter()
            .any(|p| is_ghost_part(p) || dimmed.contains(p))
        {
            cache
                .transparent
                .retain(|p| !is_ghost_part(p) && !dimmed.contains(p));
        }
        dimmed.clear();
        return;
    };
    // Editing: the copies whose places are skipped are drawn translucent until ✓.
    {
        let out: Vec<cadrs_core::PartId> = s
            .kept
            .iter()
            .filter(|c| s.skipped.contains(&(c.seed, c.step)))
            .map(|c| c.instance.part_id())
            .collect();
        if *dimmed != out {
            let mut cache = world.resource_mut::<PartCache>();
            let back: Vec<cadrs_core::PartId> = dimmed
                .iter()
                .filter(|p| !out.contains(p))
                .copied()
                .collect();
            cache.set_transparent(&back, false);
            cache.set_transparent(&out, true);
            *dimmed = out;
        }
    }
    // "Instance 3", with its seed's name when there are several seeds.
    let skip_items: Vec<String> = s
        .skipped
        .iter()
        .map(|(seed, step)| {
            let n = (step + 1).to_string();
            if s.seeds.len() > 1 {
                tr_with(
                    "asm-pattern-skipped-of",
                    &[("number", &n), ("seed", &instance_label(world, *seed))],
                )
            } else {
                tr_with("asm-pattern-skipped", &[("number", &n)])
            }
        })
        .collect();
    let seed_items: Vec<String> = s.seeds.iter().map(|i| instance_label(world, *i)).collect();
    let direction_items: Vec<String> = if s.direction.is_some() {
        vec![s.direction_label.clone()]
    } else {
        Vec::new()
    };
    // The preview, which is also what tells ✓ it can go.
    let planned = preview(world, &s);
    let valid = planned.is_some();
    let ghosts: Vec<Instance> = planned
        .map(|(_, i)| {
            i.into_iter()
                .filter(|x| s.kept.iter().all(|k| k.instance != x.id))
                .collect()
        })
        .unwrap_or_default();
    {
        let mut parts = world.resource_mut::<super::AssemblyParts>();
        if parts
            .ghosts
            .iter()
            .map(|g| (g.id, g.pose))
            .ne(ghosts.iter().map(|g| (g.id, g.pose)))
        {
            parts.ghosts = ghosts.clone();
        }
    }
    {
        let want: Vec<cadrs_core::PartId> = ghosts.iter().map(|g| g.id.part_id()).collect();
        let mut cache = world.resource_mut::<PartCache>();
        let stale = cache
            .transparent
            .iter()
            .any(|p| is_ghost_part(p) && !want.contains(p));
        let missing = want.iter().any(|p| !cache.transparent.contains(p));
        if stale || missing {
            cache.transparent.retain(|p| !is_ghost_part(p));
            cache.transparent.extend(want);
        }
    }
    let units = world.resource::<crate::WorkspaceUnits>().0;
    let t = s.pattern_type;
    let distance_text = match t {
        PatternType::Circular => units.with_unit(s.distance, Quantity::Angle),
        _ => units.with_unit(s.distance, Quantity::Length),
    };
    let key = DialogKey(format!(
        "{} {:?} {:?} {:?} {:?} {} {} {} {} {:?}",
        s.name,
        seed_items,
        direction_items,
        skip_items,
        t,
        s.count,
        distance_text,
        s.equal_spacing,
        s.opposite,
        valid
    ));
    let mut q = world.query_filtered::<(Entity, &DialogKey), With<PatternDialog>>();
    let old: Vec<(Entity, DialogKey)> = q.iter(world).map(|(e, k)| (e, k.clone())).collect();
    if old.iter().any(|(_, k)| *k == key) {
        let mut q_list = world.query::<(&Name, &mut SelectionListState)>();
        for (n, mut l) in q_list.iter_mut(world) {
            let active = match n.as_str() {
                "asm-pattern-seeds" => s.field == Field::Seeds,
                "asm-pattern-direction" => s.field == Field::Direction,
                "asm-pattern-skip" => s.field == Field::Skip,
                _ => continue,
            };
            if l.active != active {
                l.active = active;
            }
        }
        return;
    }
    for (e, _) in old {
        world.entity_mut(e).despawn();
    }
    let mut q_area = world.query_filtered::<Entity, With<ViewportArea>>();
    let Some(area) = q_area.iter(world).next() else {
        return;
    };
    let th = world.resource::<Theme>().clone();
    let tb = th.clone();
    let s2 = s.clone();
    let d = world
        .spawn((
            PatternDialog,
            super::AssemblyDialog,
            key,
            DespawnOnExit(AppState::Document),
            FeatureDialog::new("asm-pattern-dialog")
                .title(s.name.clone())
                .valid(valid)
                .width(240.0)
                .body(move |b| {
                    let s = s2;
                    let label = 92.0;
                    b.spawn(
                        SelectionList::new("asm-pattern-seeds")
                            .placeholder(tr("asm-pattern-seeds-placeholder"))
                            .items(seed_items)
                            .active(s.field == Field::Seeds)
                            .build(&tb),
                    );
                    let placeholder = match t {
                        PatternType::Linear => tr("asm-pattern-direction-placeholder"),
                        PatternType::Circular => tr("asm-pattern-axis-placeholder"),
                        PatternType::Feature => tr("asm-pattern-source-placeholder"),
                    };
                    b.spawn(
                        SelectionList::new("asm-pattern-direction")
                            .placeholder(placeholder)
                            .items(direction_items)
                            .active(s.field == Field::Direction)
                            .build(&tb),
                    );
                    let skip = SelectionList::new("asm-pattern-skip")
                        .placeholder(tr("asm-pattern-skip-placeholder"))
                        .items(skip_items)
                        .active(s.field == Field::Skip)
                        .build(&tb);
                    if t == PatternType::Feature {
                        b.spawn(skip);
                        return;
                    }
                    let distance_label = match (t, s.equal_spacing) {
                        (PatternType::Circular, true) => tr("asm-pattern-total-angle"),
                        (PatternType::Circular, false) => tr("common-angle"),
                        _ => tr("asm-pattern-distance"),
                    };
                    b.spawn(
                        NumberField::new("asm-pattern-distance", distance_label)
                            .text(distance_text)
                            .label_width(label)
                            .build(&tb),
                    );
                    b.spawn(
                        NumberField::new("asm-pattern-count", tr("model-pattern-instance-count"))
                            .text(s.count.to_string())
                            .label_width(label)
                            .build(&tb),
                    );
                    if t == PatternType::Circular {
                        b.spawn(
                            OptionRow::new("asm-pattern-equal", tr("asm-pattern-equal-spacing"))
                                .checked(s.equal_spacing)
                                .build(&tb),
                        );
                    }
                    b.spawn(
                        OptionRow::new("asm-pattern-opposite", tr("asm-pattern-opposite"))
                            .checked(s.opposite)
                            .build(&tb),
                    );
                    b.spawn(skip);
                })
                .build(&th),
        ))
        .id();
    world.entity_mut(area).add_child(d);
}

/// A pattern's copies for the feature list's tooltip ("6 instances").
pub fn describe(p: &AssemblyPattern) -> String {
    let n = p.copies.len();
    if n == 1 {
        tr("asm-instance-count-one")
    } else {
        tr_with("asm-instance-count", &[("count", &n.to_string())])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadrs_core::assembly::Pose;
    use cadrs_core::samples::flange as fl;

    fn world() -> World {
        let mut active = ActiveDocument::new(fl::document().unwrap());
        active.active = Some(fl::ASSEMBLY);
        let mut w = World::new();
        w.insert_resource(active);
        // The flange's and the screw's studios built at once (the app builds them in the
        // background).
        let mut parts = super::super::AssemblyParts::default();
        for e in [fl::FLANGE_STUDIO, fl::SCREW_STUDIO] {
            let f = w
                .resource::<ActiveDocument>()
                .doc
                .element(e)
                .unwrap()
                .assembly_features()
                .to_vec();
            let b = cadrs_core::rebuild::build(&f);
            parts.builds.insert(e, (f, b));
        }
        w.insert_resource(parts);
        w.insert_resource(Selection::default());
        w.insert_resource(PartCache::default());
        w.insert_resource(crate::WorkspaceUnits::default());
        w.insert_resource(super::super::mate_display::MateSelection::default());
        w
    }

    fn model(w: &World) -> cadrs_core::assembly::Assembly {
        super::super::active_model(w.resource::<ActiveDocument>())
            .unwrap()
            .clone()
    }

    #[test]
    fn the_toolbar_s_linear_pattern_copies_the_selected_screw_along_an_origin_axis() {
        let mut w = world();
        w.resource_mut::<Selection>().0 = vec![Pick::Part(fl::SCREW.part_id())];
        open(&mut w, PatternType::Linear);
        let s = w.resource::<PatternSession>().clone();
        assert_eq!(s.seeds, vec![fl::SCREW]);
        assert_eq!(s.field, Field::Direction);
        assert_eq!(s.name, "Linear pattern 1");
        let (c, label) = direction_of(
            &mut w,
            &Pick::OriginAxis(cadrs_core::document::OriginAxis::X),
        )
        .unwrap();
        assert_eq!(label, "Origin X axis");
        {
            let mut s = w.resource_mut::<PatternSession>();
            s.direction = Some(c);
            s.count = 3;
            s.distance = 40.0;
        }
        accept(&mut w);
        assert!(!w.contains_resource::<PatternSession>());
        let m = model(&w);
        let p = m.mates.iter().find_map(|f| f.pattern()).unwrap();
        assert_eq!(p.copies.len(), 2);
        let x: Vec<f64> = p
            .copies
            .iter()
            .map(|c| m.instance(c.instance).unwrap().pose.translation[0])
            .collect();
        assert!(
            (x[0] - 40.0).abs() < 1e-9 && (x[1] - 80.0).abs() < 1e-9,
            "{x:?}"
        );
    }

    #[test]
    fn a_circular_pattern_about_the_flange_s_rim_and_its_edit() {
        let mut w = world();
        // The screw moved onto the bolt circle first, its mate gone.
        let r = fl::BOLT_R * 25.4;
        {
            let mut d = w.resource_mut::<ActiveDocument>();
            d.execute(&cadrs_core::assembly::commands::DeleteMateFeatures {
                element: fl::ASSEMBLY,
                mates: vec![fl::FASTENED_1],
            })
            .unwrap();
            d.execute(&cadrs_core::assembly::commands::MoveInstances {
                element: fl::ASSEMBLY,
                poses: vec![(fl::SCREW, Pose::translation([r, 0.0, 6.35]))],
                label: "Move".into(),
            })
            .unwrap();
        }
        w.resource_mut::<Selection>().0 = vec![Pick::Part(fl::SCREW.part_id())];
        open(&mut w, PatternType::Circular);
        // The flange's outer rim: its circle's axis is the flange's.
        let solid = solid_of(&mut w, fl::FLANGE).unwrap();
        let rim = solid
            .edges
            .iter()
            .find(|e| e.circle.is_some_and(|c| c.radius > 40.0))
            .unwrap()
            .name;
        let (c, _) = direction_of(&mut w, &Pick::Edge(fl::FLANGE.part_id(), rim)).unwrap();
        w.resource_mut::<PatternSession>().direction = Some(c);
        accept(&mut w);
        let m = model(&w);
        let f = m
            .mates
            .iter()
            .find(|f| f.pattern().is_some())
            .unwrap()
            .clone();
        let p = f.pattern().unwrap();
        assert_eq!(p.copies.len(), 3, "4 in all, 90 deg apart");
        let q = m.instance(p.copies[1].instance).unwrap().pose.translation;
        assert!((q[0] + r).abs() < 1e-6 && q[1].abs() < 1e-6, "{q:?}");
        // Edit: six; the first three copies keep their ids.
        edit(&mut w, f.id);
        assert_eq!(w.resource::<PatternSession>().distance, 360.0);
        w.resource_mut::<PatternSession>().count = 6;
        // The copy at step 2 clicked in Instances to skip: its place is left empty.
        w.resource_mut::<PatternSession>().field = Field::Skip;
        w.resource_mut::<Selection>().0 = vec![Pick::Part(p.copies[1].instance.part_id())];
        let mut sys = IntoSystem::into_system(follow_selection);
        sys.initialize(&mut w);
        sys.run((), &mut w).unwrap();
        sys.apply_deferred(&mut w);
        assert_eq!(w.resource::<PatternSession>().skipped, vec![(fl::SCREW, 2)]);
        accept(&mut w);
        let m = model(&w);
        let p2 = m.mate(f.id).unwrap().pattern().unwrap();
        assert_eq!(p2.copies.len(), 4);
        assert_eq!(p2.skipped, vec![(fl::SCREW, 2)]);
        assert!(
            m.instance(p.copies[1].instance).is_none(),
            "the skipped copy is gone"
        );
        assert_eq!(p2.copies[0], p.copies[0]);
        assert_eq!(p2.copies[1], p.copies[2]);
    }
}
