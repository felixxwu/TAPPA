//! Fits the visible suspension from `models::suspension` to a loaded car and feeds it the drawn wheels' poses.

use config::Value;
use glam::Vec3;
use models::aero::Body;
use models::suspension::{AxleSpec, Corner, Corners, Kind, Rig, Skin, Spec};
use render::batches::Vertex;
use render::car::{CarSource, WheelMount, WheelPose};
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

fn vertices(skin: &Skin) -> Vec<Vertex> {
    skin.points.iter().map(|p| Vertex { pos: p.pos.to_array(), u: 0.0, normal: p.normal.to_array(), v: 0.0, color: [p.color[0], p.color[1], p.color[2], 1.0] }).collect()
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
    let pose = move |wheels: &mut [WheelPose], moved: &[Vec3]| {
        let mut corners = Corners::default();
        for ((&(axle, side), w), &mount_moved) in slots.iter().zip(wheels.iter()).zip(moved) {
            corners[axle][side] = Corner { hub: w.hub.into(), steer: w.steer, lean: w.lean, spin: w.spin, mount_moved };
        }
        rig.settle(&mut corners);
        for (&(axle, side), w) in slots.iter().zip(wheels) {
            w.lean = corners[axle][side].lean;
        }
        rig.build(&corners)
    };
    let mut rest: Vec<WheelPose> = car.wheels.iter().map(|m| WheelPose { hub: m.hub, ..WheelPose::default() }).collect();
    let indices = pose(&mut rest, &[Vec3::ZERO; 4]).indices;
    Some(render::car::Rig { indices, pose: Arc::new(move |wheels: &mut [WheelPose], moved: &[Vec3]| vertices(&pose(wheels, moved))) })
}
