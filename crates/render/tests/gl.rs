use render::gl::{variant, Culled};
use render::{cull_cpu, Probe};

#[test]
fn cpu_cull_groups_each_batch_into_one_run_and_counts_like_cull_cpu() {
    let (records, camera) = Probe::scene();
    let batches = camera.info[1] as usize;
    let mut args = vec![36, 0, 0, 0, 0].repeat(batches);
    let mut culled = Culled::default();
    culled.run(&records, records.len(), &camera, &mut args);
    let counts: Vec<u32> = (0..batches).map(|b| args[b * 5 + 1]).collect();
    assert_eq!(counts, cull_cpu(&records, &camera));
    assert_eq!(culled.instances.len() as u32, counts.iter().sum::<u32>());
    let mut start = 0;
    for b in 0..batches {
        assert_eq!(culled.first[b], start);
        start += counts[b];
    }
}

#[test]
fn shader_variants_keep_one_side_of_each_branch() {
    let src = "a\n//#if storage\nb\n//#else\nc\n//#endif\nd\n";
    assert_eq!(variant(src, false), "a\nb\nd\n");
    assert_eq!(variant(src, true), "a\nc\nd\n");
}
