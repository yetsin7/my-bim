//! Interference (clash) detection: which elements' bodies occupy the same
//! space. Bodies that only touch (a wall on a slab, two joined walls) do not
//! interfere: the overlap has to be deeper than the tolerance.
//!
//! Two bodies interfere when an edge of one goes through a face of the other,
//! or when a point just inside one is also inside the other (which covers
//! bodies lying within one another or sharing the planes of their faces).

use crate::Solid;
use cc_core::ElementId;
use glam::DVec3;

/// Two elements whose bodies overlap, with the box around the overlap of
/// their bounding boxes.
#[derive(Debug, Clone, PartialEq)]
pub struct Interference {
    pub a: ElementId,
    pub b: ElementId,
    pub min: DVec3,
    pub max: DVec3,
}

struct Triangle {
    p: [DVec3; 3],
    /// Outward unit normal of its face.
    n: DVec3,
}

struct Body {
    element: ElementId,
    triangles: Vec<Triangle>,
    min: DVec3,
    max: DVec3,
}

impl Body {
    fn of(solid: &Solid) -> Option<Body> {
        let mut triangles = Vec::new();
        let (mut min, mut max) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
        for face in &solid.faces {
            if !face.verts.iter().all(|v| v.is_finite()) || face.normal.length_squared() < 0.5 {
                continue;
            }
            for t in face.triangulate() {
                let (Some(a), Some(b), Some(c)) = (face.verts.get(t[0]), face.verts.get(t[1]), face.verts.get(t[2]))
                else {
                    continue;
                };
                if (*b - *a).cross(*c - *a).length_squared() < 1e-16 {
                    continue;
                }
                for v in [a, b, c] {
                    min = min.min(*v);
                    max = max.max(*v);
                }
                triangles.push(Triangle { p: [*a, *b, *c], n: face.normal });
            }
        }
        (!triangles.is_empty()).then_some(Body { element: solid.element, triangles, min, max })
    }
}

/// A direction along no common face or edge, for the inside test's ray.
const RAY: DVec3 = DVec3::new(0.5917, 0.6841, 0.4263);

/// Where the segment from `a` to `b` goes through the triangle, if it does so
/// deeper than `tol` on both sides and farther than `tol` from its edges.
fn pierces(a: DVec3, b: DVec3, t: &Triangle, tol: f64) -> bool {
    let (da, db) = ((a - t.p[0]).dot(t.n), (b - t.p[0]).dot(t.n));
    if !((da > tol && db < -tol) || (da < -tol && db > tol)) {
        return false;
    }
    let hit = a + (b - a) * (da / (da - db));
    let winding = (t.p[1] - t.p[0]).cross(t.p[2] - t.p[0]).normalize_or_zero();
    (0..3).all(|i| {
        let (from, to) = (t.p[i], t.p[(i + 1) % 3]);
        winding.cross((to - from).normalize_or_zero()).dot(hit - from) > tol
    })
}

/// Distance along [`RAY`] from `origin` to the triangle (Möller–Trumbore).
fn ray_hit(origin: DVec3, t: &Triangle) -> Option<f64> {
    let (e1, e2) = (t.p[1] - t.p[0], t.p[2] - t.p[0]);
    let p = RAY.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return None;
    }
    let s = origin - t.p[0];
    let u = s.dot(p) / det;
    let q = s.cross(e1);
    let v = RAY.dot(q) / det;
    let distance = e2.dot(q) / det;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && distance > 0.0).then_some(distance)
}

/// Whether `point` is inside the body, farther than `tol` from its surface.
fn deep_inside(point: DVec3, body: &Body, tol: f64) -> bool {
    if point.cmple(body.min + tol).any() || point.cmpge(body.max - tol).any() {
        return false;
    }
    let near = body.triangles.iter().any(|t| {
        let d = (point - t.p[0]).dot(t.n);
        if d.abs() > tol {
            return false;
        }
        let foot = point - t.n * d;
        let winding = (t.p[1] - t.p[0]).cross(t.p[2] - t.p[0]).normalize_or_zero();
        (0..3).all(|i| {
            let (from, to) = (t.p[i], t.p[(i + 1) % 3]);
            winding.cross((to - from).normalize_or_zero()).dot(foot - from) >= -tol
        })
    });
    !near && body.triangles.iter().filter(|t| ray_hit(point, t).is_some()).count() % 2 == 1
}

/// Whether `a` reaches into `b`.
fn reaches_into(a: &Body, b: &Body, tol: f64) -> bool {
    let (low, high) = (a.min.max(b.min), a.max.min(b.max));
    a.triangles.iter().any(|t| {
        let (tmin, tmax) = (t.p[0].min(t.p[1]).min(t.p[2]), t.p[0].max(t.p[1]).max(t.p[2]));
        if tmin.cmpgt(high).any() || tmax.cmplt(low).any() {
            return false;
        }
        let crosses = (0..3).any(|i| b.triangles.iter().any(|u| pierces(t.p[i], t.p[(i + 1) % 3], u, tol)));
        // Just inside `a`: under the middle of the triangle and under points near its corners.
        let middle = (t.p[0] + t.p[1] + t.p[2]) / 3.0;
        crosses
            || [middle, middle.lerp(t.p[0], 0.8), middle.lerp(t.p[1], 0.8), middle.lerp(t.p[2], 0.8)]
                .into_iter()
                .map(|on_face| on_face - t.n * (2.0 * tol))
                // Inside both: at a thin wedge such as a miter the step inward can leave `a`.
                .any(|point| deep_inside(point, b, tol) && deep_inside(point, a, tol))
    })
}

/// The pairs of elements among `solids` whose bodies overlap by more than
/// `tolerance` meters, each once, ordered by their ids. `wanted` says which
/// pairs to look at.
pub fn find<'a>(
    solids: impl IntoIterator<Item = &'a Solid>,
    tolerance: f64,
    wanted: impl Fn(ElementId, ElementId) -> bool,
) -> Vec<Interference> {
    let tol = if tolerance.is_finite() { tolerance.max(1e-5) } else { 1e-3 };
    let mut bodies: Vec<Body> = solids.into_iter().filter(|s| !s.secondary).filter_map(Body::of).collect();
    // Sweep along X: only bodies whose boxes overlap are compared.
    bodies.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
    let mut found = std::collections::BTreeMap::<(ElementId, ElementId), (DVec3, DVec3)>::new();
    for (i, a) in bodies.iter().enumerate() {
        for b in bodies.iter().skip(i + 1).take_while(|b| b.min.x < a.max.x - tol) {
            let (low, high) = (a.min.max(b.min), a.max.min(b.max));
            if a.element == b.element || (high - low).cmple(DVec3::splat(tol)).any() {
                continue;
            }
            let key = (a.element.min(b.element), a.element.max(b.element));
            if !wanted(key.0, key.1) || !(reaches_into(a, b, tol) || reaches_into(b, a, tol)) {
                continue;
            }
            let span = found.entry(key).or_insert((low, high));
            *span = (span.0.min(low), span.1.max(high));
        }
    }
    found.into_iter().map(|((a, b), (min, max))| Interference { a, b, min, max }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Face;
    use cc_core::Category;

    fn block(id: u64, min: [f64; 3], max: [f64; 3]) -> Solid {
        let (a, b) = (DVec3::from(min), DVec3::from(max));
        let p = |x: bool, y: bool, z: bool| {
            DVec3::new(if x { b.x } else { a.x }, if y { b.y } else { a.y }, if z { b.z } else { a.z })
        };
        let mut s = Solid::new(ElementId(id), Category::Wall, [0; 3]);
        let (o, i) = (false, true);
        for (corners, normal) in [
            ([p(o, o, o), p(o, i, o), p(i, i, o), p(i, o, o)], -DVec3::Z),
            ([p(o, o, i), p(i, o, i), p(i, i, i), p(o, i, i)], DVec3::Z),
            ([p(o, o, o), p(i, o, o), p(i, o, i), p(o, o, i)], -DVec3::Y),
            ([p(o, i, o), p(o, i, i), p(i, i, i), p(i, i, o)], DVec3::Y),
            ([p(o, o, o), p(o, o, i), p(o, i, i), p(o, i, o)], -DVec3::X),
            ([p(i, o, o), p(i, i, o), p(i, i, i), p(i, o, i)], DVec3::X),
        ] {
            s.faces.push(Face::new(corners.to_vec(), normal));
        }
        s
    }

    fn pairs(solids: &[Solid]) -> usize {
        find(solids, 0.001, |_, _| true).len()
    }

    #[test]
    fn apart_and_touching_bodies_do_not_interfere() {
        let a = block(1, [0.0; 3], [1.0; 3]);
        assert_eq!(pairs(&[a.clone(), block(2, [2.0, 0.0, 0.0], [3.0, 1.0, 1.0])]), 0, "apart");
        assert_eq!(pairs(&[a.clone(), block(2, [1.0, 0.0, 0.0], [2.0, 1.0, 1.0])]), 0, "face to face");
        assert_eq!(pairs(&[a.clone(), block(2, [0.5, 0.5, 1.0], [1.5, 1.5, 2.0])]), 0, "resting on it");
        assert_eq!(pairs(&[a, block(2, [1.0, 1.0, 0.0], [2.0, 2.0, 1.0])]), 0, "along an edge");
    }

    #[test]
    fn overlapping_bodies_interfere() {
        let a = block(1, [0.0; 3], [1.0; 3]);
        assert_eq!(pairs(&[a.clone(), block(2, [0.5; 3], [1.5; 3])]), 1, "corner in corner");
        assert_eq!(pairs(&[a.clone(), block(2, [0.5, 0.0, 0.0], [1.5, 1.0, 1.0])]), 1, "shared side planes");
        assert_eq!(pairs(&[a.clone(), block(2, [0.2; 3], [0.4; 3])]), 1, "one within the other");
        assert_eq!(pairs(&[a.clone(), block(2, [0.0; 3], [1.0; 3])]), 1, "the same space");
        let crossing = [block(1, [0.0, 0.9, 0.0], [3.0, 1.1, 3.0]), block(2, [1.4, 0.0, 0.0], [1.6, 2.0, 3.0])];
        assert_eq!(pairs(&crossing), 1, "crossing walls");
    }

    #[test]
    fn pieces_of_one_element_and_unwanted_pairs_are_left_out() {
        let a = block(1, [0.0; 3], [1.0; 3]);
        assert_eq!(pairs(&[a.clone(), block(1, [0.5; 3], [1.5; 3])]), 0);
        assert!(find(&[a, block(2, [0.5; 3], [1.5; 3])], 0.001, |_, _| false).is_empty());
    }
}
