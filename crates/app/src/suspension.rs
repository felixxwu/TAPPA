//! Fits the visible suspension from `models::suspension` to a loaded car and feeds it the drawn wheels' poses.

use config::Value;
use glam::Vec3;
use models::aero::Body;
use models::suspension::{AxleSpec, Corner, Corners, Kind, Piece, Rig, Shape, Spec};
use render::batches::Vertex;
use render::car::{CarSource, RigPiece, WheelMount, WheelPose};
use std::sync::Arc;

const REAR_DRIVE: i64 = 0;
const FRONT_DRIVE: i64 = 2;

fn slot(m: &WheelMount) -> (usize, usize) {
    (!m.front as usize, (m.hub[0] > 0.0) as usize)
}

fn spec(car: &CarSource, row: &Value, drive_kit: Option<i64>) -> Option<Spec> {
    let num = |k: &str, or: f64| row.get(k).and_then(Value::as_f64).unwrap_or(or);
    let drive = drive_kit.or_else(|| row.get("drive_mode").and_then(Value::as_i64)).unwrap_or(REAR_DRIVE);
    let axle = |i: usize, key: &str, driven: bool| {
        let kind = Kind::parse(row.get(key)?.as_str()?)?;
        let mount = car.wheels.iter().find(|m| slot(m) == (i, 1))?;
        Some(AxleSpec { kind, hub: mount.hub, wheel_width: mount.width, driven })
    };
    let axles = [axle(0, "suspension_front", drive != REAR_DRIVE)?, axle(1, "suspension_rear", drive != FRONT_DRIVE)?];
    let engine_pos = num("engine_pos", num("weight_front", 0.5));
    Some(Spec { axles, wheel_radius: car.wheels.first()?.radius, engine_z: (num("wheelbase", 2.5) * (0.5 - engine_pos)) as f32 })
}

fn packed(p: Piece) -> RigPiece {
    [p.u.extend(p.at.x), p.w.extend(p.at.y), p.along.extend(p.at.z)].map(|row| row.to_array())
}

fn vertices(shape: &Shape) -> Vec<Vertex> {
    shape.points.iter().map(|p| Vertex { pos: p.offset.to_array(), u: p.t, normal: p.normal.to_array(), v: p.piece as f32, color: [p.color[0], p.color[1], p.color[2], 1.0] }).collect()
}

pub(crate) fn body_triangles(car: &CarSource) -> Vec<f32> {
    car.parts.iter().filter(|p| !p.wheel).flat_map(|p| p.indices.iter().flat_map(|&i| p.vertices[i as usize].pos)).collect()
}

pub fn rig(car: &CarSource, row: &Value, drive_kit: Option<i64>) -> Option<render::car::Rig> {
    let slots: Vec<_> = car.wheels.iter().map(slot).collect();
    if slots.len() != 4 {
        return None;
    }
    let body = body_triangles(car);
    let rig = Rig::new(spec(car, row, drive_kit)?, &Body(&body));
    let shape = rig.shape();
    let pose = move |wheels: &mut [WheelPose], moved: &[Vec3]| {
        let mut corners = Corners::default();
        for ((&(axle, side), w), &mount_moved) in slots.iter().zip(wheels.iter()).zip(moved) {
            corners[axle][side] = Corner { hub: w.hub.into(), steer: w.steer, lean: w.lean, spin: w.spin, mount_moved };
        }
        rig.settle(&mut corners);
        for (&(axle, side), w) in slots.iter().zip(wheels) {
            w.lean = corners[axle][side].lean;
        }
        rig.pose(&corners).into_iter().map(packed).collect()
    };
    Some(render::car::Rig { vertices: vertices(&shape), indices: shape.indices, pose: Arc::new(pose) })
}
