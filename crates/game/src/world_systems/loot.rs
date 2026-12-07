//! The engine-swap mass maths.

pub fn recompute_mass(m_total: f64, m_stock_engine: f64, m_new_engine: f64) -> f64 {
    m_total - m_stock_engine + m_new_engine
}

/// The front-axle weight share after the engine (a point mass `engine_pos` of its weight on the front axle) is swapped.
pub fn recompute_weight_front(m_total: f64, wf: f64, m_stock_engine: f64, m_new_engine: f64, engine_pos: f64) -> f64 {
    let new_total = recompute_mass(m_total, m_stock_engine, m_new_engine);
    if new_total <= 0.0 {
        return wf;
    }
    (wf * m_total - m_stock_engine * engine_pos + m_new_engine * engine_pos) / new_total
}
