//! Equal-distance chamfers along edges whose faces curve across them and that aren't rims: the
//! mouth of a hole drilled square into a rod. Each contact lies the chamfer's distance from the
//! edge in a straight line, in the plane square to it, as a rim's does; it used to lie where a
//! ball sized on the faces' tangent planes touched them (2 mm landed up to 2.45 mm away).
//!
//! Expected volumes are worked out apart from the kernel: the contacts solved on the two
//! cylinders at 1440 places round the mouth, and the solid between the faces and the straight
//! cut summed as tetrahedra.

use cadrs_kernel::native::*;
use cadrs_kernel::*;
use nalgebra::{Point3, Unit, Vector3};
use std::f64::consts::FRAC_PI_2;

/// A cylinder from `base` along `axis`, its seam turned a quarter about it `quarters` times.
fn cylinder(
    k: &mut NativeKernel,
    base: Point3<f64>,
    axis: Vector3<f64>,
    (radius, height): (f64, f64),
    quarters: f64,
) -> BodyId {
    let body = k
        .primitive(&Primitive::Cylinder {
            base,
            axis: Unit::new_normalize(axis),
            radius,
            height,
        })
        .unwrap()
        .bodies[0];
    let turn = Transform::rotation(axis * (quarters * FRAC_PI_2));
    k.transform(body, &turn).unwrap().bodies[0]
}

/// A rod of radius `rod` with a hole of radius `hole` drilled down to its axis, the mouth's
/// edges (one, or two with the hole's seam turned `seam` quarters the other way) chamfered `d`:
/// sound, and `want` mm³ lighter.
fn chamfered_mouth(rod: f64, hole: f64, d: f64, want: f64, (seam, edges): (f64, usize)) {
    let mut k = NativeKernel::new();
    let start = Point3::new(0.0, -2.0 * rod, 0.0);
    let bar = cylinder(&mut k, start, Vector3::y(), (rod, 4.0 * rod), 1.0);
    let drill = cylinder(
        &mut k,
        Point3::origin(),
        Vector3::z(),
        (hole, 2.0 * rod),
        seam,
    );
    let body = k.boolean(BoolOp::Subtract, bar, &[drill]).unwrap().bodies[0];
    let mouth: Vec<EdgeId> = k
        .edges(body)
        .unwrap()
        .iter()
        .filter(|e| {
            let on = |a: f64, b: f64, r: f64| (a.hypot(b) - r).abs() < 1e-6;
            on(e.mid.x, e.mid.y, hole) && on(e.mid.x, e.mid.z, rod)
        })
        .map(|e| e.id)
        .collect();
    assert_eq!(mouth.len(), edges, "the mouth's edges");
    let before = k.mass_properties(body).unwrap().volume;
    let opts = ChamferOpts::new(ChamferSpec::EqualDistance(d));
    let out = k.chamfer_with(body, &mouth, &opts).unwrap().bodies[0];
    let case = format!("rod {rod}, hole {hole}, chamfer {d}, mouth in {edges}");
    let problems = k.get(out).unwrap().check();
    assert!(problems.is_empty(), "{case}: {problems:?}");
    let off = before - k.mass_properties(out).unwrap().volume;
    assert!(
        (off - want).abs() < 2e-4 * want,
        "{case}: {off} mm³ off, want {want}"
    );
}

const CASES: [(f64, f64, f64, f64); 5] = [
    (10.0, 5.0, 1.0, 16.14),
    (10.0, 5.0, 2.0, 68.22),
    (10.0, 7.0, 2.0, 87.97),
    (20.0, 14.0, 4.0, 703.72),
    (20.0, 4.0, 2.0, 58.55),
];

#[test]
fn a_holes_mouth_in_a_rod_is_cut_the_distance_from_its_edge() {
    for (rod, hole, d, want) in CASES {
        chamfered_mouth(rod, hole, d, want, (-1.0, 2));
    }
}

/// The mouth one closed edge: the wider chamfers' strip stopped a hair short of closing (its
/// last section dropped for a kink beside it), and its face covered the hole over.
#[test]
fn a_chamfer_round_a_closed_edge_leaves_the_hole_open() {
    for (rod, hole, d, want) in CASES {
        chamfered_mouth(rod, hole, d, want, (1.0, 1));
    }
}
