//! Lofts along a path (Onshape's Loft › Path): the profiles carried along a sketched path.

use std::f64::consts::{FRAC_PI_2, PI};

use cadrs_kernel::native::kernel::NativeKernel;
use cadrs_kernel::native::topo::CheckLevel;
use cadrs_kernel::*;
use nalgebra::{Point2, Point3, Unit, Vector3};

/// The path's radius.
const R: f64 = 40.0;

fn circle(plane: Plane, r: f64) -> LoftSection {
    let curves = vec![Curve2::Circle {
        center: Point2::new(0.0, 0.0),
        radius: r,
        source: None,
    }];
    LoftSection::Profile(Profile::new(
        plane,
        vec![Region {
            outer: Loop { curves },
            holes: vec![],
            source: None,
        }],
    ))
}

/// The Front plane: sketch x is model X, sketch y is model Z.
fn front() -> Plane {
    Plane {
        origin: Point3::origin(),
        x_dir: Vector3::x_axis(),
        normal: Unit::new_normalize(-Vector3::y()),
    }
}

/// A quarter circle in Front from the origin, leaving up Z, to (R, 0, R), arriving along X.
fn bend() -> Vec<PathCurve> {
    vec![PathCurve::Sketch {
        plane: front(),
        curve: Curve2::Arc {
            center: Point2::new(R, 0.0),
            radius: R,
            start_angle: PI,
            sweep: -FRAC_PI_2,
            source: None,
        },
    }]
}

/// The plane square to the bend's end, through it.
fn end_plane() -> Plane {
    Plane {
        origin: Point3::new(R, 0.0, R),
        x_dir: Vector3::y_axis(),
        normal: Vector3::x_axis(),
    }
}

fn spec(body: BodyKind, sections: Vec<LoftSection>) -> LoftSpec {
    LoftSpec {
        body,
        sections,
        start: LoftEnd::default(),
        end: LoftEnd::default(),
        source: 7,
    }
}

fn sound(k: &NativeKernel, b: BodyId) {
    let found = k.get(b).unwrap().check_with(CheckLevel::Full);
    assert!(found.is_empty(), "not sound: {found:?}");
}

/// Two equal circles square to a quarter bend make the bent tube: π r² times the path's length
/// (Pappus), inside the bend's box.
#[test]
fn equal_circles_along_a_bend_make_a_bent_tube() {
    let mut k = NativeKernel::new();
    let r = 5.0;
    let s = spec(
        BodyKind::Solid,
        vec![circle(Plane::top(), r), circle(end_plane(), r)],
    );
    let b = k.loft_path(&s, &bend()).unwrap().bodies[0];
    sound(&k, b);
    let v = k.mass_properties(b).unwrap().volume;
    let want = PI * r * r * (FRAC_PI_2 * R);
    assert!((v - want).abs() < 0.01 * want, "volume {v}, want {want}");
    let bb = k.bounding_box(b).unwrap();
    assert!(bb.min.x > -r - 0.1 && bb.max.x < R + 0.1, "{bb:?}");
    assert!(bb.min.z > -0.1 && bb.max.z < R + r + 0.1, "{bb:?}");
    // The straight loft between the same circles cuts the corner: the path is followed.
    let straight = k.loft_with(&s).map(|o| o.bodies[0]);
    if let Ok(sb) = straight {
        let sv = k.mass_properties(sb).unwrap().volume;
        assert!((sv - want).abs() > 0.02 * want, "straight {sv}, path {v}");
    }
}

/// A circle blending into a smaller one round the bend, as a surface: no caps, open ends.
#[test]
fn a_taper_along_a_bend_as_a_surface() {
    let mut k = NativeKernel::new();
    let s = spec(
        BodyKind::Surface,
        vec![circle(Plane::top(), 6.0), circle(end_plane(), 3.0)],
    );
    let out = k.loft_path(&s, &bend()).unwrap();
    assert_eq!(out.bodies.len(), 1);
}

/// Profiles picked against the path's direction loft as well; profiles out of order don't.
#[test]
fn profiles_must_follow_the_path_in_order() {
    let mut k = NativeKernel::new();
    let mid = Plane {
        origin: Point3::new(R - R * (PI / 4.0).cos(), 0.0, R * (PI / 4.0).sin()),
        x_dir: Vector3::y_axis(),
        normal: Unit::new_normalize(Vector3::new(1.0, 0.0, 1.0)),
    };
    let back = spec(
        BodyKind::Solid,
        vec![
            circle(end_plane(), 4.0),
            circle(mid, 5.0),
            circle(Plane::top(), 4.0),
        ],
    );
    let b = k.loft_path(&back, &bend()).unwrap().bodies[0];
    sound(&k, b);
    let mixed = spec(
        BodyKind::Solid,
        vec![
            circle(Plane::top(), 4.0),
            circle(end_plane(), 4.0),
            circle(mid, 5.0),
        ],
    );
    assert!(k.loft_path(&mixed, &bend()).is_err());
}

/// Two equal circles along an S of two quarter arcs (it turns one way, then back): the tube
/// keeps its section through the inflection.
#[test]
fn equal_circles_along_an_s_make_a_tube() {
    let mut k = NativeKernel::new();
    let r = 5.0;
    let arc = |cx: f64, cz: f64, a: f64, sweep: f64| PathCurve::Sketch {
        plane: front(),
        curve: Curve2::Arc {
            center: Point2::new(cx, cz),
            radius: 20.0,
            start_angle: a,
            sweep,
            source: None,
        },
    };
    let path = vec![
        arc(20.0, 0.0, FRAC_PI_2, FRAC_PI_2),
        arc(20.0, 40.0, -FRAC_PI_2, FRAC_PI_2),
    ];
    let top = Plane {
        origin: Point3::new(40.0, 0.0, 40.0),
        ..Plane::top()
    };
    let s = spec(
        BodyKind::Solid,
        vec![circle(Plane::top(), r), circle(top, r)],
    );
    let b = k.loft_path(&s, &path).unwrap().bodies[0];
    sound(&k, b);
    let v = k.mass_properties(b).unwrap().volume;
    let want = PI * r * r * (PI * 20.0);
    assert!((v - want).abs() < 0.01 * want, "volume {v}, want {want}");
}
