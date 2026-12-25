//! One sound the car or the world makes in a tick, waiting for the frame that plays it.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Noise {
    pub id: &'static str,
    pub gain_db: f64,
    pub pan: f32,
    pub at: Option<[f32; 3]>,
}
