//! Keyboard and gamepad navigation of a flat page (`menu_nav.gd`): focus order, back, sliders, modals, scroll follow.

use crate::layout::{Focus, Kind, NodeId, Tree};

/// What a press means to a menu; arrows, WASD, D-pad and stick are all the same four directions.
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
    /// Where the cursor lands on open; the first focusable widget when it is missing or cannot take focus.
    pub first: Option<NodeId>,
    /// The page has a Back handler: Back is consumed and reported, not left to the host.
    pub has_back: bool,
    /// `false` for a page rebuilt while parked out of sight, so it does not pull the cursor off the page on screen.
    pub no_grab: bool,
    /// Focus rows, top to bottom, each left to right. Empty means one column in tree order.
    pub order: Vec<Vec<NodeId>>,
}

pub struct Nav {
    pub root: NodeId,
    pub first: Option<NodeId>,
    pub has_back: bool,
    pub order: Vec<Vec<NodeId>>,
    pending_grab: bool,
    was_visible: bool,
}

impl Nav {
    /// The live nav attached to `root`, if any.
    pub fn of(tree: &Tree, root: NodeId) -> Option<usize> {
        if tree.in_dying_subtree(root) {
            return None;
        }
        tree.navs.iter().position(|n| n.root == root)
    }

    /// Makes `root`'s buttons, sliders and fields focusable (unless `skip_nav`), turns on scroll follow, and queues the opening grab.
    /// Attaching twice to one root reconfigures the same nav.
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

    /// Once per frame: carries out the opening grab, and re-grabs when the page is shown again.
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

    /// Handles one press for the page `nav`.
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
            _ => {
                let rows = Nav::rows(tree, nav);
                match step(&rows, f, action) {
                    Some(to) => {
                        tree.focus = Some(to);
                        tree.editing = false;
                        tree.dirty_layout |= tree.reveal(to);
                        Outcome::Moved(to)
                    }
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

/// Left/right on a slider change its value (one step, or a twentieth of its range) instead of moving the cursor.
fn adjust(tree: &mut Tree, f: NodeId, up: bool) -> Outcome {
    let Kind::Slider { value, min, max, step, editable } = &mut tree.m(f).kind else { return Outcome::Ignored };
    if !*editable {
        return Outcome::Ignored;
    }
    let s = if *step > 0.0 { *step } else { (*max - *min) / 20.0 };
    *value = (*value + if up { s } else { -s }).clamp(*min, *max);
    Outcome::Adjusted(f, *value)
}

fn step(rows: &[Vec<NodeId>], from: NodeId, action: Action) -> Option<NodeId> {
    let (r, c) = rows.iter().enumerate().find_map(|(r, row)| row.iter().position(|&i| i == from).map(|c| (r, c)))?;
    match action {
        Action::Up if r > 0 => Some(rows[r - 1][c.min(rows[r - 1].len() - 1)]),
        Action::Down if r + 1 < rows.len() => Some(rows[r + 1][c.min(rows[r + 1].len() - 1)]),
        Action::Left if c > 0 => Some(rows[r][c - 1]),
        Action::Right if c + 1 < rows[r].len() => Some(rows[r][c + 1]),
        _ => None,
    }
}

pub fn is_focusable(tree: &Tree, id: NodeId) -> bool {
    let n = tree.n(id);
    !tree.in_dying_subtree(id) && n.focus != Focus::None && tree.control_visible(id) && !(matches!(n.kind, Kind::Button { disabled: true, .. }))
}

pub fn first_focusable(tree: &Tree, root: NodeId) -> Option<NodeId> {
    tree.descendants(root).into_iter().find(|&i| is_focusable(tree, i))
}

/// Gives `id` the cursor if it is in the control chain and can take focus. A hidden layer above it does not stop this.
pub fn focus_grab(tree: &mut Tree, id: NodeId) {
    if id < tree.nodes.len() && tree.control_visible(id) && tree.n(id).focus != Focus::None {
        tree.focus = Some(id);
        tree.editing = false;
    }
}

/// Should `node` ignore menu input right now: a modal is up and `node` is outside it, or the player is typing.
/// A node inside the open modal is never blocked by it, so the modal keeps its own Back and cursor.
pub fn input_blocked(tree: &Tree, node: NodeId) -> bool {
    if let Some(modal) = tree.modal_open() {
        return !(node == modal || tree.is_ancestor_of(modal, node));
    }
    tree.is_text_editing()
}

/// Every focusable widget under `root` can be reached from the opening cursor with direction presses alone,
/// and a page with a Back handler reports it. Returns what is wrong, empty when the page is navigable.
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

/// A page in the registry: how to build it into a tree and attach its nav; the root it returns has the nav on it.
pub struct PageDef {
    pub id: &'static str,
    pub build: fn(&mut Tree) -> NodeId,
}

/// Builds every page and lists what is wrong with each one's navigation.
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
