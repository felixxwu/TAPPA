//! Keyboard and gamepad navigation of a flat page: focus order, back, sliders, modals, scroll follow.

use crate::layout::{Focus, Kind, NodeId, Tree};
use crate::theme;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
    Accept,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Ignored,
    Moved(NodeId),
    Activated(NodeId),
    Adjusted(NodeId, f32),
    StoppedTyping(NodeId),
    StartedTyping(NodeId),
    Back,
}

#[derive(Clone, Default)]
pub struct Opts {
    pub first: Option<NodeId>,
    pub has_back: bool,
    pub no_grab: bool,
    pub order: Vec<Vec<NodeId>>,
    pub landing: Option<NodeId>,
}

pub struct Nav {
    pub root: NodeId,
    pub first: Option<NodeId>,
    pub has_back: bool,
    pub order: Vec<Vec<NodeId>>,
    landing: Option<NodeId>,
    pending_grab: bool,
    was_visible: bool,
}

impl Nav {
    pub fn of(tree: &Tree, root: NodeId) -> Option<usize> {
        if tree.in_dying_subtree(root) {
            return None;
        }
        tree.navs.iter().position(|n| n.root == root)
    }

    pub fn attach(tree: &mut Tree, root: NodeId, opts: Opts) -> usize {
        for id in tree.descendants(root) {
            let n = tree.m(id);
            if n.is_widget() && !n.skip_nav && n.focus == Focus::None {
                n.focus = Focus::All;
            }
            if let Kind::Scroll { follow_focus, .. } = &mut n.kind {
                *follow_focus = true;
            }
        }
        let first = opts.first.filter(|&f| tree.n(f).focus != Focus::None).or_else(|| first_focusable(tree, root));
        let nav = Nav {
            root,
            first,
            has_back: opts.has_back,
            order: opts.order,
            landing: opts.landing,
            pending_grab: !opts.no_grab,
            was_visible: tree.control_visible(root),
        };
        match Nav::of(tree, root) {
            Some(i) => {
                let was = tree.navs[i].was_visible;
                tree.navs[i] = Nav { was_visible: was, ..nav };
                i
            }
            None => {
                tree.navs.push(nav);
                tree.navs.len() - 1
            }
        }
    }

    pub fn update(tree: &mut Tree, nav: usize) {
        let (root, first) = (tree.navs[nav].root, tree.navs[nav].first);
        let visible = tree.control_visible(root);
        let grab = std::mem::take(&mut tree.navs[nav].pending_grab) || (visible && !tree.navs[nav].was_visible);
        tree.navs[nav].was_visible = visible;
        if grab {
            if let Some(f) = first {
                focus_grab(tree, f);
            }
        }
    }

    fn rows(tree: &Tree, nav: usize) -> Vec<Vec<NodeId>> {
        let n = &tree.navs[nav];
        if n.order.is_empty() {
            return tree.descendants(n.root).into_iter().filter(|&i| is_focusable(tree, i)).map(|i| vec![i]).collect();
        }
        n.order.iter().map(|r| r.iter().copied().filter(|&i| is_focusable(tree, i)).collect::<Vec<_>>()).filter(|r| !r.is_empty()).collect()
    }

    pub fn handle(tree: &mut Tree, nav: usize, action: Action) -> Outcome {
        let root = tree.navs[nav].root;
        if !tree.on_screen(root) {
            return Outcome::Ignored;
        }
        if tree.is_text_editing() && action == Action::Back {
            tree.editing = false;
            return Outcome::StoppedTyping(tree.focus.unwrap());
        }
        if input_blocked(tree, root) {
            return Outcome::Ignored;
        }
        if action == Action::Back {
            return if tree.navs[nav].has_back { Outcome::Back } else { Outcome::Ignored };
        }
        let Some(f) = tree.focus else {
            return match tree.navs[nav].first {
                Some(first) if tree.control_visible(first) => {
                    focus_grab(tree, first);
                    Outcome::Moved(first)
                }
                _ => Outcome::Ignored,
            };
        };
        if !tree.is_ancestor_of(root, f) {
            return Outcome::Ignored;
        }
        match action {
            Action::Accept => accept(tree, f),
            Action::Left | Action::Right if matches!(tree.n(f).kind, Kind::Slider { .. }) => adjust(tree, f, action == Action::Right),
            Action::Up if scroll_unselectable(tree, root, action) => Outcome::Moved(f),
            _ => {
                let rows = Nav::rows(tree, nav);
                let down = tree.navs[nav].landing.filter(|_| action == Action::Down);
                match step(&rows, f, action).map(|to| land(&rows, f, to, down)).or_else(|| stacked_step(tree, &rows, f, action)) {
                    Some(to) => {
                        tree.focus = Some(to);
                        tree.editing = false;
                        tree.dirty_layout |= tree.reveal(to);
                        Outcome::Moved(to)
                    }
                    None if scroll_unselectable(tree, root, action) => Outcome::Moved(f),
                    None => Outcome::Ignored,
                }
            }
        }
    }
}

fn accept(tree: &mut Tree, f: NodeId) -> Outcome {
    match tree.n(f).kind {
        Kind::Button { disabled: false, .. } => Outcome::Activated(f),
        Kind::TextField { .. } => {
            tree.editing = true;
            Outcome::StartedTyping(f)
        }
        _ => Outcome::Ignored,
    }
}

fn adjust(tree: &mut Tree, f: NodeId, up: bool) -> Outcome {
    let Kind::Slider { value, min, max, step, editable } = &mut tree.m(f).kind else { return Outcome::Ignored };
    if !*editable {
        return Outcome::Ignored;
    }
    let by = (*max - *min) / slider_steps(*min, *max, *step);
    let to = slider_stop(*value + if up { by } else { -by }, *min, *max, *step);
    if to == *value {
        return Outcome::Ignored;
    }
    *value = to;
    Outcome::Adjusted(f, to)
}

fn slider_steps(min: f32, max: f32, step: f32) -> f32 {
    if step > 0.0 { ((max - min) / step).round().max(1.0) } else { 20.0 }
}

pub fn slider_stop(v: f32, min: f32, max: f32, step: f32) -> f32 {
    let steps = slider_steps(min, max, step);
    let at = ((v - min) / (max - min) * steps).round().clamp(0.0, steps);
    (min + (max - min) * at / steps).clamp(min, max)
}

fn step(rows: &[Vec<NodeId>], from: NodeId, action: Action) -> Option<NodeId> {
    let Some((r, c)) = rows.iter().enumerate().find_map(|(r, row)| row.iter().position(|&i| i == from).map(|c| (r, c))) else {
        return rows.first().and_then(|row| row.first()).copied();
    };
    match action {
        Action::Up if r > 0 => Some(rows[r - 1][c.min(rows[r - 1].len() - 1)]),
        Action::Down if r + 1 < rows.len() => Some(rows[r + 1][c.min(rows[r + 1].len() - 1)]),
        Action::Left if c > 0 => Some(rows[r][c - 1]),
        Action::Right if c + 1 < rows[r].len() => Some(rows[r][c + 1]),
        _ => None,
    }
}

fn land(rows: &[Vec<NodeId>], from: NodeId, to: NodeId, landing: Option<NodeId>) -> NodeId {
    let row = |id: NodeId| rows.iter().find(|r| r.contains(&id));
    landing.filter(|l| row(from).is_some_and(|r| r.len() == 1) && row(to).is_some_and(|r| r.contains(l))).unwrap_or(to)
}

fn stacked_step(tree: &Tree, rows: &[Vec<NodeId>], from: NodeId, action: Action) -> Option<NodeId> {
    let sideways = match action {
        Action::Up => Action::Left,
        Action::Down => Action::Right,
        _ => return None,
    };
    let (to, from) = (step(rows, from, sideways)?, tree.n(from).rect);
    let r = tree.n(to).rect;
    (r.y >= from.bottom() || r.bottom() <= from.y).then_some(to)
}

fn scroll_unselectable(tree: &mut Tree, root: NodeId, action: Action) -> bool {
    let by = (theme::MENU_ROW_H + theme::GAP_TIGHT) as f32 * if action == Action::Up { -1.0 } else { 1.0 };
    if !matches!(action, Action::Up | Action::Down) {
        return false;
    }
    for s in tree.descendants(root) {
        let Kind::Scroll { scroll_y, .. } = tree.n(s).kind else { continue };
        if tree.descendants(s).into_iter().any(|i| is_focusable(tree, i)) {
            continue;
        }
        let content = tree.n(s).children.iter().map(|&k| tree.n(k).rect.h).fold(0.0, f32::max);
        let to = (scroll_y + by).clamp(0.0, (content - tree.n(s).rect.h).max(0.0));
        if to != scroll_y {
            if let Kind::Scroll { scroll_y, .. } = &mut tree.m(s).kind {
                *scroll_y = to;
            }
            tree.dirty_layout = true;
            return true;
        }
    }
    false
}

pub fn is_focusable(tree: &Tree, id: NodeId) -> bool {
    let n = tree.n(id);
    !tree.in_dying_subtree(id) && n.focus != Focus::None && tree.control_visible(id) && !(matches!(n.kind, Kind::Button { disabled: true, .. }))
}

pub fn first_focusable(tree: &Tree, root: NodeId) -> Option<NodeId> {
    tree.descendants(root).into_iter().find(|&i| is_focusable(tree, i))
}

pub fn focus_grab(tree: &mut Tree, id: NodeId) {
    if id < tree.nodes.len() && tree.control_visible(id) && tree.n(id).focus != Focus::None {
        tree.focus = Some(id);
        tree.editing = false;
        tree.reveal_due = true;
    }
}

pub fn input_blocked(tree: &Tree, node: NodeId) -> bool {
    if let Some(modal) = tree.modal_open() {
        return !(node == modal || tree.is_ancestor_of(modal, node));
    }
    tree.is_text_editing()
}

pub fn check_navigable(tree: &mut Tree, nav: usize) -> Vec<String> {
    Nav::update(tree, nav);
    let root = tree.navs[nav].root;
    let mut bad = vec![];
    let widgets: Vec<NodeId> = tree
        .descendants(root)
        .into_iter().filter(|&i| tree.n(i).is_widget() && !tree.n(i).skip_nav && !tree.n(i).disabled() && tree.control_visible(i) && !tree.in_dying_subtree(i))
        .collect();
    for &w in &widgets {
        if tree.n(w).focus == Focus::None {
            bad.push(format!("widget {w} ({}) is not focusable", tree.n(w).box_name()));
        }
    }
    let Some(start) = tree.focus.filter(|&f| tree.is_ancestor_of(root, f)) else {
        if !widgets.is_empty() {
            bad.push("no cursor on the page after opening".into());
        }
        return bad;
    };
    let mut seen = vec![start];
    let mut queue = vec![start];
    while let Some(at) = queue.pop() {
        for a in [Action::Up, Action::Down, Action::Left, Action::Right] {
            tree.focus = Some(at);
            if let Outcome::Moved(to) = Nav::handle(tree, nav, a) {
                if !seen.contains(&to) {
                    seen.push(to);
                    queue.push(to);
                }
            }
        }
    }
    for &w in &widgets {
        if !seen.contains(&w) {
            bad.push(format!("widget {w} ({}) cannot be reached", tree.n(w).box_name()));
        }
    }
    tree.focus = Some(start);
    if tree.navs[nav].has_back && Nav::handle(tree, nav, Action::Back) != Outcome::Back {
        bad.push("Back is not reported".into());
    }
    bad
}

pub struct PageDef {
    pub id: &'static str,
    pub build: fn(&mut Tree) -> NodeId,
}

pub fn verify_pages(defs: &[PageDef], font: &crate::text::FontMetrics) -> Vec<String> {
    let mut out = vec![];
    for d in defs {
        let mut tree = Tree::new();
        let root = (d.build)(&mut tree);
        tree.layout(root, crate::layout::Rect::new(0.0, 0.0, 1280.0, 720.0), font);
        match Nav::of(&tree, root) {
            None => out.push(format!("{}: no nav attached", d.id)),
            Some(nav) => out.extend(check_navigable(&mut tree, nav).into_iter().map(|e| format!("{}: {e}", d.id))),
        }
    }
    out
}
