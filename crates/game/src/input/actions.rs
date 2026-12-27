//! Live action state from raw device events, with separate press latches for the sim tick and for the menus.

use super::bindings::{code_to_godot_key, pad_axis_to_godot, pad_button_to_godot};
use super::remap::Remap;
use super::table::{ACTIONS, LOOK_DEADZONE, LOOK_DOWN, LOOK_LEFT, LOOK_RIGHT, LOOK_UP};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ev {
    Key(u32),
    Button(i32),
    Motion { axis: i32, value: f32 },
}

pub struct ActionDef {
    pub name: &'static str,
    pub deadzone: f32,
    pub events: &'static [Ev],
}

pub fn action_index(name: &str) -> Option<usize> {
    ACTIONS.iter().position(|a| a.name == name)
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Edges {
    pub pressed: u32,
    pub released: u32,
}

impl Edges {
    pub fn just_pressed(&self, action: usize) -> bool {
        self.pressed >> action & 1 == 1
    }
    pub fn any_pressed(&self) -> bool {
        self.pressed != 0
    }
    pub fn just_released(&self, action: usize) -> bool {
        self.released >> action & 1 == 1
    }
}

pub struct Input {
    events: Vec<Vec<Ev>>,
    keys: HashSet<u32>,
    buttons: HashSet<i32>,
    axes: [f32; 6],
    down: u32,
    tick: Edges,
    frame: Edges,
}

impl Input {
    pub fn new(remap: &Remap) -> Self {
        let mut i = Input {
            events: Vec::new(),
            keys: HashSet::new(),
            buttons: HashSet::new(),
            axes: [0.0; 6],
            down: 0,
            tick: Edges::default(),
            frame: Edges::default(),
        };
        i.set_bindings(remap);
        i
    }

    pub fn set_bindings(&mut self, remap: &Remap) {
        self.events = (0..ACTIONS.len()).map(|a| remap.events(a)).collect();
        self.refresh();
    }

    pub fn key(&mut self, code: &str, pressed: bool) {
        if let Some(k) = code_to_godot_key(code) {
            if pressed { self.keys.insert(k) } else { self.keys.remove(&k) };
            self.refresh();
        }
    }

    pub fn pad_button(&mut self, name: &str, pressed: bool) {
        if let Some(b) = pad_button_to_godot(name) {
            if pressed { self.buttons.insert(b) } else { self.buttons.remove(&b) };
            self.refresh();
        }
    }

    pub fn pad_axis(&mut self, name: &str, value: f32) -> Edges {
        let Some((a, sign)) = pad_axis_to_godot(name) else { return Edges::default() };
        self.axes[a as usize] = value * sign;
        self.refresh()
    }

    pub fn release_all(&mut self) {
        self.keys.clear();
        self.buttons.clear();
        self.axes = [0.0; 6];
        self.refresh();
    }

    pub fn strength(&self, action: usize) -> f32 {
        let dz = ACTIONS[action].deadzone;
        self.events[action]
            .iter()
            .map(|e| match *e {
                Ev::Key(k) => self.keys.contains(&k) as u8 as f32,
                Ev::Button(b) => self.buttons.contains(&b) as u8 as f32,
                Ev::Motion { axis, value } => {
                    let v = self.axis_value(axis);
                    if v * value > 0.0 && v.abs() >= dz { ((v.abs() - dz) / (1.0 - dz)).min(1.0) } else { 0.0 }
                }
            })
            .fold(0.0, f32::max)
    }

    pub fn look(&self) -> Option<f32> {
        let push = |action: usize| {
            let along = |e: &Ev| if let Ev::Motion { axis, value } = *e { self.axis_value(axis) * value } else { 0.0 };
            self.events[action].iter().map(along).fold(0.0, f32::max)
        };
        let (left, up) = (push(LOOK_LEFT) - push(LOOK_RIGHT), push(LOOK_UP) - push(LOOK_DOWN));
        (left.hypot(up) >= LOOK_DEADZONE).then(|| left.atan2(up))
    }

    pub fn binds(&self, action: usize, ev: Ev) -> bool {
        self.events[action].contains(&ev)
    }

    pub fn pressed(&self, action: usize) -> bool {
        self.down >> action & 1 == 1
    }

    pub fn take_tick_edges(&mut self) -> Edges {
        std::mem::take(&mut self.tick)
    }

    pub fn take_frame_edges(&mut self) -> Edges {
        std::mem::take(&mut self.frame)
    }

    fn refresh(&mut self) -> Edges {
        let mut changed = Edges::default();
        for a in 0..ACTIONS.len() {
            let now = self.events[a].iter().any(|e| self.active(*e, ACTIONS[a].deadzone));
            let was = self.down >> a & 1 == 1;
            if now != was {
                let (p, r) = if now { (1 << a, 0) } else { (0, 1 << a) };
                for e in [&mut self.tick, &mut self.frame, &mut changed] {
                    e.pressed |= p;
                    e.released |= r;
                }
                self.down = self.down & !(1 << a) | (now as u32) << a;
            }
        }
        changed
    }

    fn axis_value(&self, axis: i32) -> f32 {
        self.axes.get(axis as usize).copied().unwrap_or(0.0)
    }

    fn active(&self, e: Ev, dz: f32) -> bool {
        match e {
            Ev::Key(k) => self.keys.contains(&k),
            Ev::Button(b) => self.buttons.contains(&b),
            Ev::Motion { axis, value } => {
                let v = self.axis_value(axis);
                v * value > 0.0 && v.abs() >= dz
            }
        }
    }
}
