//! Patterns and Mirror (P3.8, PS22–PS26): the **Linear**, **Circular** and **Curve** patterns
//! and **Mirror**, each of **parts**, **features** or **faces** (Onshape's Pattern type and
//! Mirror type). Their rebuild is in `rebuild/kernel_ops/pattern.rs`.
//!
//! - **Part pattern / mirror**: copies of the parts, New (separate parts that keep the seed's
//!   appearance and material, PS9.6) or Add/Remove/Intersect with the merge scope, as an
//!   extrude's result.
//! - **Feature pattern / mirror**: the features' effect copied. With **Reapply features**
//!   (PS22.3; rigid patterns, and mirrors since P3I.8) each instance is regenerated with its
//!   sketches moved (a mirror's sketches mirrored: the plane's frame reflected and kept
//!   right-handed, the geometry flipped in it), so "Up to" ends stop at their own targets
//!   (PS27.5); without it, the material the features removed and added is copied.
//! - **Face pattern / mirror**: the pocket or boss the faces bound (their free edges capped,
//!   `Kernel::face_tool`) copied and cut or added.
//! - Instances are numbered on a grid `(i, j)`: `i` along the first direction (or round the
//!   axis, or along the path), `j` along the second; `(0, 0)` is the seed. **Skip instances**
//!   (PS22.5) lists the ones left out.

use cadrs_sketch::{FaceName, FaceOrigin, OpId, Vec3};
use serde::{Deserialize, Serialize};

use crate::advanced::PathRef;
use crate::document::{AxisRef, BooleanOp, DirectionRef, FaceRef};
use crate::ids::{FeatureId, PartId};
use crate::mate::ConnectorRef;

/// Which pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PatternKind {
    #[default]
    Linear,
    Circular,
    Curve,
    /// Copies where the seed is, scaled ([`PatternFeature::scale`]): FreeCAD's Scaled
    /// transformation on its own.
    Scale,
}

impl PatternKind {
    pub fn label(self) -> &'static str {
        match self {
            PatternKind::Linear => "Linear pattern",
            PatternKind::Circular => "Circular pattern",
            PatternKind::Curve => "Curve pattern",
            PatternKind::Scale => "Scale pattern",
        }
    }
}

/// A pattern's instances scaled, each about its own centre of mass (FreeCAD's Scaled
/// transformation): the instances, the seed first in grid order (the first direction counting
/// fastest), fall in `runs` runs of as many each; the seed's run keeps its size, the last is
/// `factor` times it, the runs between step evenly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PatternScale {
    /// The last run's factor, above zero.
    pub factor: f64,
    pub expr: String,
    /// How many runs; 0: each instance a run of its own.
    #[serde(default)]
    pub runs: u32,
    /// What each instance is scaled about.
    #[serde(default, skip_serializing_if = "ScaleAbout::is_own_centre")]
    pub about: ScaleAbout,
}

/// What a scaled instance is scaled about.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum ScaleAbout {
    /// Each of its solids about its own centre of mass.
    #[default]
    OwnCentre,
    /// A point of the model (mm), carried with the instance (FreeCAD scales a whole body about
    /// its Body's origin).
    Point([f64; 3]),
}

impl ScaleAbout {
    pub fn is_own_centre(&self) -> bool {
        *self == ScaleAbout::OwnCentre
    }
}

impl Default for PatternScale {
    fn default() -> Self {
        Self {
            factor: 2.0,
            expr: "2".into(),
            runs: 0,
            about: ScaleAbout::OwnCentre,
        }
    }
}

impl PatternScale {
    /// The factor of the instance at `position` (the seed 0) of `total`.
    pub fn factor_of(&self, position: u32, total: u32) -> f64 {
        let total = total.max(1);
        let runs = if self.runs == 0 { total } else { self.runs };
        if runs <= 1 {
            return 1.0;
        }
        let per = (total / runs).max(1);
        let run = (position / per).min(runs - 1);
        1.0 + (self.factor - 1.0) * f64::from(run) / f64::from(runs - 1)
    }
}

/// Feature pattern without Reapply: what a copy of a cut does where the seed's tool lay on
/// its part's boundary (a slot open at an edge), as Fusion's pattern computing has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum OpenEnds {
    /// The copy ends where the seed's did (Fusion's Adjust).
    #[default]
    AsSeed,
    /// The copy runs on to the part's boundary (Fusion's Optimized).
    Extend,
    /// A copy that would have to run on is left out (Fusion's Identical).
    Skip,
}

impl OpenEnds {
    pub const ALL: [OpenEnds; 3] = [OpenEnds::AsSeed, OpenEnds::Extend, OpenEnds::Skip];

    fn is_default(&self) -> bool {
        *self == OpenEnds::AsSeed
    }
}

/// What a pattern or mirror copies (PS22.2, PS26.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PatternType {
    #[default]
    Part,
    Feature,
    Face,
}

impl PatternType {
    pub const ALL: [PatternType; 3] = [PatternType::Part, PatternType::Feature, PatternType::Face];

    pub fn label(self) -> &'static str {
        match self {
            PatternType::Part => "Part pattern",
            PatternType::Feature => "Feature pattern",
            PatternType::Face => "Face pattern",
        }
    }

    pub fn mirror_label(self) -> &'static str {
        match self {
            PatternType::Part => "Part mirror",
            PatternType::Feature => "Feature mirror",
            PatternType::Face => "Face mirror",
        }
    }
}

/// One direction of a linear pattern: where, how far apart and how many (with the seed).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinearDirection {
    /// An edge, a sketch line, a face's or plane's normal, or a mate connector's Z axis
    /// (PS23.1).
    pub direction: Option<DirectionRef>,
    /// mm between instances.
    pub distance: f64,
    pub distance_expr: String,
    pub count: u32,
    /// The count as typed when it names a variable (P3F.4, `#bolts`); empty for a plain count.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub count_expr: String,
    #[serde(default)]
    pub flip: bool,
    /// Spread about the seed (PS23.2).
    #[serde(default)]
    pub centered: bool,
    /// What fixes the instances along the direction (#815); `distance` and `count` as typed
    /// are what [`Spacing::CountAndDistance`] uses.
    #[serde(default, skip_serializing_if = "Spacing::is_default")]
    pub spacing: Spacing,
}

/// Where a curve pattern's seed sits along its path (#815).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum CurveStart {
    /// mm from the path's start.
    Length(f64),
    /// A fraction (0 to 1) of the path's length, kept when the path changes.
    Fraction(f64),
}

impl CurveStart {
    /// mm along a path `total` long.
    pub fn at(self, total: f64) -> f64 {
        match self {
            CurveStart::Length(l) => l,
            CurveStart::Fraction(f) => f * total,
        }
    }
}

/// How a linear direction's instances are spread (#815).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)]
pub enum Spacing {
    /// `count` instances `distance` apart.
    #[default]
    CountAndDistance,
    /// `count` instances over `extent` (mm, first to last; Centered: the whole width).
    CountAndExtent { extent: f64 },
    /// As many `distance` apart as fit in `extent`; `copy_at_end` adds one exactly at its end
    /// when the distance doesn't divide it (at each end, Centered).
    DistanceAndExtent { extent: f64, copy_at_end: bool },
    /// `count` instances with these gaps (mm) in turn, repeated from the first.
    CountAndList { gaps: Vec<f64> },
    /// `count` instances, the last `offset` (mm) short of `reference` (a straight edge, a flat
    /// face, a plane or a mate connector), measured back toward the seed.
    UpTo {
        /// None until one is picked.
        reference: Option<DirectionRef>,
        #[serde(default)]
        offset: f64,
    },
}

impl Spacing {
    pub fn is_default(&self) -> bool {
        *self == Spacing::CountAndDistance
    }
}

impl LinearDirection {
    /// How many instances it makes, the seed included.
    pub fn instance_count(&self) -> u32 {
        match &self.spacing {
            Spacing::DistanceAndExtent {
                extent,
                copy_at_end,
            } => {
                let half = if self.centered { extent / 2.0 } else { *extent };
                let d = self.distance.abs();
                if !(d > 1e-9 && half.is_finite() && half >= 0.0) {
                    return 1;
                }
                let m = ((half + 1e-9) / d).floor().min(10_000.0) as u32;
                let short = *copy_at_end && (half - f64::from(m) * d) > 1e-6;
                let side = m + u32::from(short);
                if self.centered {
                    2 * side + 1
                } else {
                    side + 1
                }
            }
            _ => self.count.max(1),
        }
    }

    /// The instances' positions along the direction (mm, the seed at 0), in grid order: `i`
    /// counts from the first instance, so Centered puts the seed in the middle. `up_to` is the
    /// distance from the seed to [`Spacing::UpTo`]'s reference along the direction.
    pub fn positions(&self, up_to: Option<f64>) -> Vec<f64> {
        let n = self.instance_count();
        let gap = |k: u32| -> f64 {
            match &self.spacing {
                Spacing::CountAndDistance => self.distance * f64::from(k),
                Spacing::CountAndExtent { extent } => {
                    if n > 1 {
                        extent / f64::from(n - 1) * f64::from(k)
                    } else {
                        0.0
                    }
                }
                Spacing::DistanceAndExtent { extent, .. } => {
                    let half = if self.centered { extent / 2.0 } else { *extent };
                    (self.distance.abs() * f64::from(k)).min(half)
                }
                Spacing::CountAndList { gaps } => {
                    if gaps.is_empty() {
                        return self.distance * f64::from(k);
                    }
                    (0..k as usize).map(|i| gaps[i % gaps.len()]).sum()
                }
                Spacing::UpTo { offset, .. } => {
                    let l = up_to.unwrap_or(0.0);
                    // The last instance `offset` back toward the seed.
                    let last = l - offset * l.signum();
                    if n > 1 {
                        last / f64::from(n - 1) * f64::from(k)
                    } else {
                        0.0
                    }
                }
            }
        };
        let centered = self.centered && !matches!(self.spacing, Spacing::UpTo { .. });
        let shift = if centered { (n - 1) / 2 } else { 0 };
        (0..n)
            .map(|i| {
                if i >= shift {
                    gap(i - shift)
                } else {
                    -gap(shift - i)
                }
            })
            .collect()
    }
}

impl Default for LinearDirection {
    fn default() -> Self {
        Self {
            direction: None,
            distance: 25.0,
            distance_expr: "25 mm".into(),
            count: 2,
            count_expr: String::new(),
            flip: false,
            centered: false,
            spacing: Spacing::CountAndDistance,
        }
    }
}

/// A Linear, Circular or Curve pattern (P3.8; the dialogs in `ex5-step5.png`, `ex5-step9.png`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PatternFeature {
    pub kind: PatternKind,
    #[serde(default)]
    pub pattern_type: PatternType,
    /// "Entities to pattern": parts...
    #[serde(default)]
    pub parts: Vec<PartId>,
    /// ...features...
    #[serde(default)]
    pub features: Vec<FeatureId>,
    /// ...or faces.
    #[serde(default)]
    pub faces: Vec<FaceRef>,
    /// Linear: the first direction.
    #[serde(default)]
    pub first: LinearDirection,
    /// Linear: the second direction (PS23.3), when on.
    #[serde(default)]
    pub second_on: bool,
    #[serde(default)]
    pub second: LinearDirection,
    /// Circular: the axis (a circular edge, a cylindrical face, a sketch circle or line, or a
    /// mate connector's Z axis, PS24.1), the angle (degrees); the count, flip and Centered are
    /// `first`'s.
    #[serde(default)]
    pub axis: Option<AxisRef>,
    #[serde(default = "full_turn")]
    pub angle: f64,
    #[serde(default = "full_turn_expr")]
    pub angle_expr: String,
    /// Curve: the path (PS25.1) and the orientation (Tangent to curve, PS25.3).
    #[serde(default)]
    pub path: Vec<PathRef>,
    #[serde(default = "yes")]
    pub tangent_to_curve: bool,
    /// Curve: how far along the path the seed sits (#815); the path's start when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve_start: Option<CurveStart>,
    /// Curve: the length along the path from the first instance to the last (#815), over the
    /// distance or Equal spacing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve_total: Option<f64>,
    /// Circular and Curve: the instances fill the angle or the path evenly (PS24.2, PS25.2).
    #[serde(default = "yes")]
    pub equal_spacing: bool,
    /// Feature pattern: regenerate each instance (PS22.3).
    #[serde(default)]
    pub reapply: bool,
    /// Feature pattern without Reapply: the copies' open ends.
    #[serde(default, skip_serializing_if = "OpenEnds::is_default")]
    pub open_ends: OpenEnds,
    /// Skip instances (PS22.5): on, and the instances left out, by grid index.
    #[serde(default)]
    pub skip_on: bool,
    #[serde(default)]
    pub skipped: Vec<[u32; 2]>,
    /// Skip instances: single openings of a copied multi-hole feature left out (#815).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped_members: Vec<SkippedMember>,
    /// Part pattern: New, Add, Remove, Intersect, and the merge scope (PS22.6). The parts are
    /// used along with their copies: Add joins both to the merge scope's parts they touch;
    /// Remove and Intersect use both as tools on them, and the parts are gone afterwards (as a
    /// Boolean's tools).
    #[serde(default)]
    pub op: BooleanOp,
    #[serde(default)]
    pub merge_all: bool,
    #[serde(default)]
    pub merge_scope: Vec<PartId>,
    /// Feature or part pattern: the instances scaled, each about its own centre of mass
    /// (FreeCAD's Scaled transformation); none for copies of the seed's size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<PatternScale>,
}

fn full_turn() -> f64 {
    360.0
}

fn full_turn_expr() -> String {
    "360 deg".into()
}

fn yes() -> bool {
    true
}

impl Default for PatternFeature {
    fn default() -> Self {
        Self {
            kind: PatternKind::Linear,
            pattern_type: PatternType::Part,
            parts: Vec::new(),
            features: Vec::new(),
            faces: Vec::new(),
            first: LinearDirection::default(),
            second_on: false,
            second: LinearDirection::default(),
            axis: None,
            angle: 360.0,
            angle_expr: full_turn_expr(),
            path: Vec::new(),
            tangent_to_curve: true,
            curve_start: None,
            curve_total: None,
            equal_spacing: true,
            reapply: false,
            open_ends: OpenEnds::AsSeed,
            skip_on: false,
            skipped: Vec::new(),
            skipped_members: Vec::new(),
            op: BooleanOp::New,
            merge_all: false,
            merge_scope: Vec::new(),
            scale: None,
        }
    }
}

impl PatternFeature {
    /// A new pattern of `kind` (Onshape's defaults: 2 instances 25 mm apart; 4 round 360°).
    pub fn new(kind: PatternKind) -> Self {
        let mut p = Self {
            kind,
            ..Self::default()
        };
        if kind == PatternKind::Circular {
            p.first.count = 4;
        }
        if kind == PatternKind::Curve {
            p.first.count = 4;
        }
        if kind == PatternKind::Scale {
            p.pattern_type = PatternType::Feature;
            p.scale = Some(PatternScale::default());
        }
        p
    }

    /// Nothing to pattern yet.
    pub fn seeds_empty(&self) -> bool {
        match self.pattern_type {
            PatternType::Part => self.parts.is_empty(),
            PatternType::Feature => self.features.is_empty(),
            PatternType::Face => self.faces.is_empty(),
        }
    }

    pub fn problem(&self) -> Option<&'static str> {
        if self.seeds_empty() {
            return Some(match self.pattern_type {
                PatternType::Part => "Select parts to pattern",
                PatternType::Feature => "Select features to pattern",
                PatternType::Face => "Select faces to pattern",
            });
        }
        match self.kind {
            PatternKind::Linear => {
                if self.first.direction.is_none() {
                    return Some("Select a direction");
                }
                if self.second_on && self.second.direction.is_none() {
                    return Some("Select a second direction");
                }
                let no_up_to = |d: &LinearDirection| {
                    matches!(
                        d.spacing,
                        Spacing::UpTo {
                            reference: None,
                            ..
                        }
                    )
                };
                if no_up_to(&self.first) || (self.second_on && no_up_to(&self.second)) {
                    return Some("Select the Up to reference");
                }
            }
            PatternKind::Circular => {
                if self.axis.is_none() {
                    return Some("Select an axis of pattern");
                }
                if self.second_on && self.second.direction.is_none() {
                    return Some("Select a second direction");
                }
            }
            PatternKind::Curve => {
                if self.path.is_empty() {
                    return Some("Select a path to pattern along");
                }
            }
            PatternKind::Scale => {
                if self.scale.is_none() {
                    return Some("Give the scale of the last instance");
                }
            }
        }
        if let Some(k) = &self.scale {
            if self.pattern_type == PatternType::Face {
                return Some("A face pattern doesn't scale its instances");
            }
            if !(k.factor > 0.0 && k.factor.is_finite()) {
                return Some("The scale must be greater than zero");
            }
        }
        if self.first.count < 1 || (self.second_on && self.second.count < 1) {
            return Some("The instance count must be at least 1");
        }
        None
    }

    /// Whether the opening `member` of the seed feature `feature` is left out of instance
    /// `index`.
    pub fn is_member_skipped(&self, index: [u32; 2], feature: FeatureId, member: u64) -> bool {
        self.skip_on
            && self
                .skipped_members
                .iter()
                .any(|m| m.index == index && m.feature == feature && m.member == member)
    }

    /// The openings left out of instance `index`'s copy of `feature`.
    pub fn members_skipped(&self, index: [u32; 2], feature: FeatureId) -> Vec<u64> {
        if !self.skip_on {
            return Vec::new();
        }
        self.skipped_members
            .iter()
            .filter(|m| m.index == index && m.feature == feature)
            .map(|m| m.member)
            .collect()
    }

    /// Whether instance `(i, j)` is left out.
    pub fn is_skipped(&self, i: u32, j: u32) -> bool {
        self.skip_on && self.skipped.contains(&[i, j])
    }

    /// The instances' grid indices and their offsets along the first and second directions (in
    /// units of the distance or angle step), the seed `(0, 0)` first. Centered spreads them
    /// about the seed: `i` still counts from the first instance, so the seed is in the middle.
    pub fn grid(&self) -> Vec<([u32; 2], [f64; 2])> {
        // Centered: the seed in the middle (with an even count, one more on the far side).
        let axis_offsets = |d: &LinearDirection| -> Vec<f64> {
            let n = if self.kind == PatternKind::Linear {
                d.instance_count()
            } else {
                d.count.max(1)
            };
            let centered = d.centered && !matches!(d.spacing, Spacing::UpTo { .. });
            let shift = if centered { (n - 1) / 2 } else { 0 };
            (0..n).map(|i| f64::from(i) - f64::from(shift)).collect()
        };
        let a = axis_offsets(&self.first);
        let b =
            if matches!(self.kind, PatternKind::Linear | PatternKind::Circular) && self.second_on {
                axis_offsets(&self.second)
            } else {
                vec![0.0]
            };
        let mut seed = Vec::new();
        let mut out = Vec::new();
        for (j, y) in b.iter().enumerate() {
            for (i, x) in a.iter().enumerate() {
                let item = ([i as u32, j as u32], [*x, *y]);
                if *x == 0.0 && *y == 0.0 {
                    seed.push(item)
                } else {
                    out.push(item)
                }
            }
        }
        seed.extend(out);
        seed
    }

    /// The scale of each instance of [`Self::grid`] (in its order), 1 when it isn't scaled.
    pub fn scales(&self) -> Vec<f64> {
        let grid = self.grid();
        let Some(k) = &self.scale else {
            return vec![1.0; grid.len()];
        };
        let width = self.first_count();
        let total = grid.len() as u32;
        grid.iter()
            .map(|([i, j], _)| k.factor_of(j * width + i, total))
            .collect()
    }

    /// The instances along the first direction (or round the axis, or along the path).
    pub fn first_count(&self) -> u32 {
        if self.kind == PatternKind::Linear {
            self.first.instance_count()
        } else {
            self.first.count.max(1)
        }
    }

    /// The step of a circular pattern (degrees): with Equal spacing the angle is shared out
    /// (a full turn by the count, else by the gaps between them), otherwise it is the step.
    pub fn angle_step(&self) -> f64 {
        let n = f64::from(self.first.count.max(1));
        let a = if self.first.flip {
            -self.angle
        } else {
            self.angle
        };
        if !self.equal_spacing {
            return a;
        }
        if (self.angle.abs() - 360.0).abs() < 1e-9 {
            a / n
        } else if n > 1.0 {
            a / (n - 1.0)
        } else {
            0.0
        }
    }

    /// The feature ids it copies (Feature pattern).
    pub fn feature_seeds(&self) -> &[FeatureId] {
        if self.pattern_type == PatternType::Feature {
            &self.features
        } else {
            &[]
        }
    }
}

/// The plane a mirror reflects in (PS26.1): a default plane or a Plane feature, a planar face,
/// or a mate connector's XY plane.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum MirrorPlane {
    Plane(cadrs_sketch::PlaneRef),
    Face(FaceRef),
    Connector(ConnectorRef),
}

/// Mirror (P3.8, PS26; the dialog in `ex5-step12.png`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MirrorFeature {
    #[serde(default)]
    pub mirror_type: PatternType,
    #[serde(default)]
    pub parts: Vec<PartId>,
    #[serde(default)]
    pub features: Vec<FeatureId>,
    #[serde(default)]
    pub faces: Vec<FaceRef>,
    pub plane: Option<MirrorPlane>,
    /// Part mirror: New, Add (the usual: one symmetric part, PS26.2), Remove, Intersect (the
    /// parts and their images as tools on the merge scope's parts, the parts gone afterwards).
    #[serde(default)]
    pub op: BooleanOp,
    #[serde(default)]
    pub merge_all: bool,
    #[serde(default)]
    pub merge_scope: Vec<PartId>,
    /// Feature mirror: **Reapply features** (exercise E4 step 7): the features regenerated on
    /// the other side from their mirrored sketches, instead of their material copied.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reapply: bool,
    /// The image scaled about its own centre of mass by the scale's factor (FreeCAD's Scaled
    /// transformation after a Mirrored one; its runs unused); none for an image of the seed's
    /// size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<PatternScale>,
}

impl MirrorFeature {
    pub fn seeds_empty(&self) -> bool {
        match self.mirror_type {
            PatternType::Part => self.parts.is_empty(),
            PatternType::Feature => self.features.is_empty(),
            PatternType::Face => self.faces.is_empty(),
        }
    }

    pub fn problem(&self) -> Option<&'static str> {
        if self.seeds_empty() {
            return Some(match self.mirror_type {
                PatternType::Part => "Select parts to mirror",
                PatternType::Feature => "Select features to mirror",
                PatternType::Face => "Select faces to mirror",
            });
        }
        if let Some(k) = &self.scale {
            if self.mirror_type == PatternType::Face {
                return Some("A face mirror doesn't scale its image");
            }
            if !(k.factor > 0.0 && k.factor.is_finite()) {
                return Some("The scale must be greater than zero");
            }
            if self.reapply {
                return Some(
                    "A scaled mirror copies what the features made: turn off Reapply features",
                );
            }
        }
        self.plane.is_none().then_some("Select a mirror plane")
    }
}

/// One opening of a copied multi-hole feature left out (#815): the instance, the seed feature
/// and the opening, by its point's stable key (it follows the point when the list is
/// reordered).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedMember {
    pub index: [u32; 2],
    pub feature: FeatureId,
    pub member: u64,
}

/// Where each instance of a pattern is shown for Skip instances (PS22.5): its grid index,
/// where its dot goes, and whether it is skipped.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct InstanceDot {
    pub index: [u32; 2],
    pub at: Vec3,
    pub skipped: bool,
    /// The rigid motion from the seeds' place to this instance's (Part Studio coordinates).
    #[serde(default)]
    pub motion: crate::assembly::Pose,
    /// A dot of one opening of a copied multi-hole feature (#815): the seed feature and the
    /// opening's key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<(FeatureId, u64)>,
}

/// A skipped instance as the dialog lists it: "(2, 0)".
pub fn index_label(i: [u32; 2]) -> String {
    format!("({}, {})", i[0], i[1])
}

/// The name of the copy of face `n` in instance `k` of pattern (or mirror) `op`: renamed under
/// the pattern's id, so the copies' faces are its, and by the original's hash, so a reference
/// to a copy's face survives the original being renamed by a split.
pub fn instance_face(op: OpId, n: &FaceName, k: u32) -> FaceName {
    FaceName::new(
        op,
        FaceOrigin::Instance {
            of: n.op,
            face: cadrs_kernel::naming::face_hash(n),
            instance: k,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_and_steps() {
        let mut p = PatternFeature::new(PatternKind::Linear);
        p.first.count = 3;
        let g = p.grid();
        assert_eq!(g[0], ([0, 0], [0.0, 0.0]));
        assert_eq!(g.len(), 3);
        p.second_on = true;
        p.second.count = 2;
        assert_eq!(p.grid().len(), 6);
        p.first.centered = true;
        let g = p.grid();
        assert_eq!(g[0].0, [1, 0], "the middle instance is the seed");
        let mut c = PatternFeature::new(PatternKind::Circular);
        c.first.count = 4;
        assert_eq!(c.angle_step(), 90.0);
        c.angle = 60.0;
        c.first.count = 3;
        assert_eq!(
            c.angle_step(),
            30.0,
            "3 over 60° with equal spacing: a 30° step (PS24.2)"
        );
        c.equal_spacing = false;
        assert_eq!(c.angle_step(), 60.0, "3 × 60° spans 120°");
        assert_eq!(index_label([2, 0]), "(2, 0)");
    }
}
