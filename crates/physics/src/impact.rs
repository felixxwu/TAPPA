//! What the car's body struck or slides along this tick, so the game can make a sound of it.

use gdcompat::Vec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Struck {
    Ground,
    Stone,
    Wood,
    Metal,
    Tree,
    Fence,
}

impl Struck {
    pub fn from_body_name(name: &str) -> Struck {
        match name {
            "" => Struck::Ground,
            "ParkedCar" => Struck::Metal,
            "Collision" => Struck::Fence,
            log if log.starts_with("LogPile") => Struck::Wood,
            _ => Struck::Stone,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Impact {
    pub at: Vec3,
    pub dv_ms: f64,
    pub struck: Struck,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scrape {
    pub at: Vec3,
    pub speed_ms: f64,
    pub struck: Struck,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Touch {
    pub point: Vec3,
    pub normal: Vec3,
    pub struck: Struck,
}
