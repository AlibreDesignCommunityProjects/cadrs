//! Every edge of a convex solid rounded in one call leaves what the balls inside it reach, at a
//! corner of more than three faces too, where no one ball may touch them all.

use cadrs_kernel::native::NativeKernel;
use cadrs_kernel::*;
use nalgebra::{Point3, Vector3};
use std::f64::consts::PI;

/// The pyramid on a 2`w` × 2`d` base at z = 0, its apex `h` up, with every edge rounded by `r`:
/// its volume, area and face count. Sound.
fn rounded_pyramid(w: f64, d: f64, h: f64, r: f64) -> (f64, f64, usize) {
    let mut k = NativeKernel::new();
    let pyramid = k
        .loft_with(&LoftSpec {
            body: BodyKind::Solid,
            sections: vec![
                LoftSection::Profile(Profile::with_holes(
                    Plane::xy(0.0),
                    Loop::rectangle(-w, -d, w, d),
                    vec![],
                )),
                LoftSection::Point(Point3::new(0.0, 0.0, h)),
            ],
            start: LoftEnd::default(),
            end: LoftEnd::default(),
            source: 0,
        })
        .unwrap()
        .bodies[0];
    let edges: Vec<EdgeId> = k.edges(pyramid).unwrap().iter().map(|e| e.id).collect();
    let out = k.fillet(pyramid, &edges, r).unwrap().bodies[0];
    let problems = k.get(out).unwrap().check();
    assert!(problems.is_empty(), "{problems:?}");
    let m = k.mass_properties(out).unwrap();
    (m.volume, m.surface_area, k.faces(out).unwrap().len())
}

/// Steiner's formula over the pyramid moved in by `r`, a hip roof with its ridge along x:
/// V' + S'r + M'r² + 4πr³/3 and S' + 2M'r + 4πr², M' half the sum of each edge's length times
/// its faces' turn.
fn steiner(w: f64, d: f64, h: f64, r: f64) -> (f64, f64) {
    // The sides' slopes out of the base, and how far in each is at height z, moved by r.
    let (lx, ly) = (h.hypot(w), h.hypot(d));
    let x = |z: f64| w - (z * w + r * lx) / h;
    let y = |z: f64| d - (z * d + r * ly) / h;
    // The ridge, where the y sides meet.
    let (z0, z1) = (r, h - r * ly / d);
    let (a, b, ridge) = (x(z0), y(z0), x(z1));
    assert!(ridge > 0.0);
    let t = z1 - z0;
    let volume = 4.0 * b * t * (a / 2.0 - (a - ridge) / 6.0);
    let area = 4.0 * a * b + 2.0 * (a + ridge) * b.hypot(t) + 2.0 * b * (a - ridge).hypot(t);
    let (nx, ny) = (Vector3::new(h, 0.0, w) / lx, Vector3::new(0.0, h, d) / ly);
    let hip = Vector3::new(a - ridge, b, t).norm();
    let turn = |p: Vector3<f64>, q: Vector3<f64>| p.dot(&q).acos();
    let down = -Vector3::z();
    let m = 0.5
        * (4.0 * b * turn(down, nx)
            + 4.0 * a * turn(down, ny)
            + 4.0 * hip * turn(nx, ny)
            + 2.0 * ridge * turn(ny, Vector3::new(0.0, -h, d) / ly));
    (
        volume + area * r + m * r * r + 4.0 / 3.0 * PI * r.powi(3),
        area + 2.0 * m * r + 4.0 * PI * r * r,
    )
}

#[test]
fn a_rectangular_pyramids_apex_rounds_to_a_ridge() {
    for (w, d, h, r) in [
        (10.0, 6.0, 12.0, 1.0),
        (10.0, 6.0, 12.0, 0.25),
        (5.0, 2.5, 10.0, 1.0),
    ] {
        let (volume, area, faces) = rounded_pyramid(w, d, h, r);
        let (v, a) = steiner(w, d, h, r);
        assert!((volume - v).abs() < 1e-6 * v, "{volume}, want {v}");
        assert!((area - a).abs() < 1e-6 * a, "{area}, want {a}");
        // 5 faces, 8 edges, 4 corners, and the apex's two balls and the tube between them.
        assert_eq!(faces, 20);
    }
}

/// On a square the four sides still meet in one point, moved in: one ball there.
#[test]
fn a_square_pyramids_apex_rounds_to_one_ball() {
    assert_eq!(rounded_pyramid(6.0, 6.0, 12.0, 1.0).2, 18);
}

/// A cube rounded a hair under half its side: what's left of its faces is as wide as two points
/// the kernel still tells apart, and the solid the ball, near enough.
#[test]
fn a_cube_rounds_a_hair_under_half_its_side() {
    let mut k = NativeKernel::new();
    let square = Profile::with_holes(Plane::xy(0.0), Loop::rectangle(0.0, 0.0, 6.0, 6.0), vec![]);
    let cube = k.extrude(&square, Extent::Blind(6.0)).unwrap().bodies[0];
    let edges: Vec<EdgeId> = k.edges(cube).unwrap().iter().map(|e| e.id).collect();
    let out = k.fillet(cube, &edges, 3.0 - 5e-8).unwrap().bodies[0];
    let v = k.mass_properties(out).unwrap().volume;
    assert!((v - 36.0 * PI).abs() < 1e-5, "{v}");
}
