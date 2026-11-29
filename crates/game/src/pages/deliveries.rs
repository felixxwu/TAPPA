//! The delivery job lists: every job from the points found so far, or the jobs on offer at one point.

use super::common::{card_page, CardSpec, Entry, Page};
use ui::{NodeId, Tree};

#[derive(Clone, Debug)]
pub struct Job {
    pub key: String,
    pub cargo: String,
    pub pay: i64,
    pub km: f32,
    pub kg: i64,
    pub driving: bool,
}

pub fn entry(j: &Job) -> Entry {
    Entry::new(&j.key, &j.cargo).desc(&format!("£{}", j.pay)).sub(&format!("{:.1} km · {} kg", j.km, j.kg)).extra(if j.driving { "Driving" } else { "" }, false)
}

/// The map's page lists every known job and says what to do when there are none; a point's page is the same list without that hint.
pub fn build(tree: &mut Tree, title: &str, jobs: &[Job], hint_when_empty: bool) -> Page {
    let header = if jobs.is_empty() && hint_when_empty { vec!["Find teleport points to see their deliveries".to_string()] } else { vec![] };
    card_page(tree, &CardSpec { title: title.into(), header, entries: jobs.iter().map(entry).collect(), back: Some("< Back".into()), back_key: Some("back".into()), ..Default::default() })
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    let jobs = [Job { key: "job:0".into(), cargo: "Timber".into(), pay: 120, km: 2.4, kg: 300, driving: false }];
    build(tree, "All Delivery Jobs", &jobs, true).root
}
