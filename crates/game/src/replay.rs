//! Port of `benchmark/level_replay.gd` `_load` and the recording format: a Godot `store_var` file of poses and `TickInput` rows.

use crate::tick::TickInput;
use gdcompat::{Basis, Vec3};

/// Floats per recorded tick: basis 9, origin 3, linear velocity 3, angular velocity 3, throttle, steer, handbrake.
pub const STRIDE: usize = 21;

/// A decoded Godot value, only the types a recording holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Var {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    F32s(Vec<f32>),
    Array(Vec<Var>),
    Dict(Vec<(String, Var)>),
}

impl Var {
    fn get(&self, key: &str) -> Option<&Var> {
        match self {
            Var::Dict(d) => d.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let s = self.b.get(self.at..self.at + n).ok_or("recording is truncated")?;
        self.at += n;
        Ok(s)
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn string(&mut self) -> Result<String, String> {
        let n = self.u32()? as usize;
        let s = String::from_utf8(self.take(n)?.to_vec()).map_err(|e| e.to_string())?;
        self.take((4 - n % 4) % 4)?;
        Ok(s)
    }

    /// The element type a typed Array or Dictionary announces before its contents.
    fn container_type(&mut self, kind: u32) -> Result<(), String> {
        match kind {
            0 => Ok(()),
            1 => self.u32().map(|_| ()),
            2 | 3 => self.string().map(|_| ()),
            _ => Err("bad container type".into()),
        }
    }

    fn var(&mut self) -> Result<Var, String> {
        let header = self.u32()?;
        let (ty, wide) = (header & 0xff, header & (1 << 16) != 0);
        Ok(match ty {
            0 => Var::Nil,
            1 => Var::Bool(self.u32()? != 0),
            2 if wide => Var::Int(i64::from_le_bytes(self.take(8)?.try_into().unwrap())),
            2 => Var::Int(self.u32()? as i32 as i64),
            3 if wide => Var::Float(f64::from_le_bytes(self.take(8)?.try_into().unwrap())),
            3 => Var::Float(f32::from_bits(self.u32()?) as f64),
            4 | 21 => Var::Str(self.string()?),
            32 => {
                let n = self.u32()? as usize;
                let raw = self.take(n * 4)?;
                Var::F32s(raw.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
            }
            28 => {
                self.container_type(header >> 16 & 3)?;
                let n = (self.u32()? & 0x7fff_ffff) as usize;
                Var::Array((0..n).map(|_| self.var()).collect::<Result<_, _>>()?)
            }
            27 => {
                self.container_type(header >> 16 & 3)?;
                self.container_type(header >> 18 & 3)?;
                let n = (self.u32()? & 0x7fff_ffff) as usize;
                let mut d = Vec::new();
                for _ in 0..n {
                    let Var::Str(k) = self.var()? else { return Err("recording key is not a string".into()) };
                    d.push((k, self.var()?));
                }
                Var::Dict(d)
            }
            other => return Err(format!("unsupported variant type {other}")),
        })
    }
}

/// One recorded tick's pose of the car.
pub struct Pose<'a>(&'a [f32]);

impl Pose<'_> {
    pub fn basis(&self) -> Basis {
        let c = |i: usize| Vec3::new(self.0[i], self.0[i + 1], self.0[i + 2]);
        Basis::from_columns(c(0), c(3), c(6))
    }

    pub fn origin(&self) -> Vec3 {
        Vec3::new(self.0[9], self.0[10], self.0[11])
    }
}

/// The pose with its velocities as plain arrays, ready for the physics world.
pub struct PoseState {
    pub linear: [f32; 3],
    pub angular: [f32; 3],
    basis: Basis,
    origin: Vec3,
}

impl PoseState {
    pub fn basis(&self) -> Basis {
        self.basis
    }

    pub fn origin(&self) -> Vec3 {
        self.origin
    }
}

#[derive(Clone, Debug)]
pub struct Recording {
    pub format: i64,
    pub level: String,
    pub car: String,
    pub hz: i64,
    pub seed: i64,
    pub at: String,
    pub auto_gearbox: bool,
    pub ticks: Vec<f32>,
    pub inputs: Vec<TickInput>,
}

impl Recording {
    /// Decodes the bytes `FileAccess.store_var` wrote: a u32 length, then one Dictionary.
    pub fn parse(bytes: &[u8]) -> Result<Recording, String> {
        let mut r = Reader { b: bytes, at: 4 };
        let d = r.var()?;
        let text = |k: &str| match d.get(k) {
            Some(Var::Str(s)) => s.clone(),
            _ => String::new(),
        };
        let int = |k: &str| match d.get(k) {
            Some(Var::Int(i)) => *i,
            _ => 0,
        };
        let Some(Var::F32s(ticks)) = d.get("ticks") else { return Err("recording has no ticks".into()) };
        let format = int("format").max(1);
        let mut inputs = Vec::new();
        if format >= 2 {
            let Some(Var::Array(rows)) = d.get("inputs") else { return Err("format 2 recording has no inputs".into()) };
            for row in rows {
                match row {
                    Var::F32s(f) if f.len() == 11 => inputs.push(TickInput(f.as_slice().try_into().unwrap())),
                    _ => return Err("bad input row".into()),
                }
            }
        }
        Ok(Recording {
            format,
            level: text("level"),
            car: text("car"),
            hz: int("hz"),
            seed: int("seed"),
            at: text("at"),
            auto_gearbox: matches!(d.get("auto_gearbox"), Some(Var::Bool(true))),
            ticks: ticks.clone(),
            inputs,
        })
    }

    /// Recorded ticks: the input rows of a format 2 file, else the pose rows.
    pub fn len(&self) -> usize {
        if self.format >= 2 {
            self.inputs.len()
        } else {
            self.ticks.len() / STRIDE
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn pose(&self, i: usize) -> Option<PoseState> {
        let f = self.ticks.get(i * STRIDE..(i + 1) * STRIDE)?;
        let p = Pose(f);
        Some(PoseState { linear: [f[12], f[13], f[14]], angular: [f[15], f[16], f[17]], basis: p.basis(), origin: p.origin() })
    }
}
