//! The level pipelines' shared inputs (group 2): a table of numbers, seven 2D texture slots, the tree sheets and one sampler.

use crate::batches::{Assets, SHEET_LEVELS};
use crate::car::BodyBox;
use assets::texture::Texture;
use std::cell::RefCell;
use std::ops::Range;

pub const PARAM_VEC4S: usize = 32;
const HEADLIGHT_VEC4S: usize = 10;
pub type LightRows = [[f32; 4]; HEADLIGHT_VEC4S];
const MAX_BODY_BOXES: usize = 4;
const NO_BODY_BOX: [[f32; 4]; 3] = [[0.0, 0.0, 0.0, 2.0]; 3];

struct Table {
    rows: Vec<[f32; 4]>,
    changed: Range<usize>,
}

impl Table {
    fn new(len: usize) -> Table {
        Table { rows: vec![[0.0; 4]; len], changed: 0..len }
    }

    fn set(&mut self, at: usize, rows: &[[f32; 4]]) {
        for (i, row) in rows.iter().enumerate().map(|(i, row)| (at + i, row)) {
            if self.rows[i] != *row {
                self.rows[i] = *row;
                self.changed = if self.changed.is_empty() { i..i + 1 } else { self.changed.start.min(i)..self.changed.end.max(i + 1) };
            }
        }
    }

    fn take_changed(&mut self) -> Option<Range<usize>> {
        let changed = std::mem::take(&mut self.changed);
        (!changed.is_empty()).then_some(changed)
    }
}

pub struct Materials {
    pub layout: wgpu::BindGroupLayout,
    pub bind_group: wgpu::BindGroup,
    params: wgpu::Buffer,
    table: RefCell<Table>,
    pub textures: Vec<wgpu::Texture>,
}

fn entry(binding: u32, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty, count: None }
}

fn texture_type(dim: wgpu::TextureViewDimension) -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: dim,
        multisampled: false,
    }
}

fn texture(device: &wgpu::Device, label: &str, w: u32, h: u32, layers: u32, levels: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: layers },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn write_layer(queue: &wgpu::Queue, t: &wgpu::Texture, layer: u32, level: u32, w: u32, h: u32, pixels: &[u8]) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: t,
            mip_level: level,
            origin: wgpu::Origin3d { x: 0, y: 0, z: layer },
            aspect: wgpu::TextureAspect::All,
        },
        pixels,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    queue.submit([]);
}

impl Materials {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, assets: &Assets, uploaded: &[wgpu::Texture]) -> Result<Materials, String> {
        let m = &assets.material;
        let white = texture(device, "white", 1, 1, 1, 1);
        write_layer(queue, &white, 0, 0, 1, 1, &[255; 4]);
        let flat = wgpu::TextureViewDimension::D2;
        let array = wgpu::TextureViewDimension::D2Array;
        let mut entries = vec![entry(
            0,
            wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
        )];
        entries.extend((1..=6).map(|b| entry(b, texture_type(flat))));
        entries.push(entry(7, texture_type(array)));
        entries.push(entry(8, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)));
        entries.push(entry(9, texture_type(flat)));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("material"), entries: &entries });

        let sheet = match m.layers.first() {
            None => {
                let t = texture(device, "tree sheets", 1, 1, 1, 1);
                write_layer(queue, &t, 0, 0, 1, 1, &[0; 4]);
                t
            }
            Some(first) => {
                let (w, h) = (first[0].width as u32, first[0].height as u32);
                let t = texture(device, "tree sheets", w, h, m.layers.len() as u32, SHEET_LEVELS as u32);
                for (i, levels) in m.layers.iter().enumerate() {
                    for (level, src) in levels.iter().enumerate() {
                        let (w, h) = (w >> level, h >> level);
                        if src.width as u32 != w || src.height as u32 != h || src.pixels.len() < (w * h * 4) as usize {
                            return Err(format!("{}: tree sheets must share one size", src.source));
                        }
                        write_layer(queue, &t, i as u32, level as u32, w, h, &src.pixels[..(w * h * 4) as usize]);
                    }
                }
                t
            }
        };
        let slot_views: Vec<wgpu::TextureView> = m
            .slots
            .iter()
            .map(|s| match s {
                Some(i) => uploaded[*i].create_view(&Default::default()),
                None => white.create_view(&Default::default()),
            })
            .collect();
        let sheet_view = sheet.create_view(&wgpu::TextureViewDescriptor { dimension: Some(array), ..Default::default() });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("material params"),
            size: ((PARAM_VEC4S + HEADLIGHT_VEC4S + MAX_BODY_BOXES * 3) * 16) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut bg = vec![wgpu::BindGroupEntry { binding: 0, resource: params.as_entire_binding() }];
        bg.extend(slot_views.iter().enumerate().map(|(i, v)| wgpu::BindGroupEntry {
            binding: if i < 6 { i as u32 + 1 } else { 9 },
            resource: wgpu::BindingResource::TextureView(v),
        }));
        bg.push(wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&sheet_view) });
        bg.push(wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::Sampler(&sampler) });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("material"), layout: &layout, entries: &bg });
        let out = Materials { layout, bind_group, params, table: RefCell::new(Table::new(PARAM_VEC4S + HEADLIGHT_VEC4S + MAX_BODY_BOXES * 3)), textures: vec![white, sheet] };
        out.set_params(&m.params);
        out.set_body_boxes(&[]);
        out.flush(queue);
        Ok(out)
    }

    pub fn set_sheet(&self, queue: &wgpu::Queue, layer: u32, levels: &[Texture; SHEET_LEVELS]) {
        let sheets = &self.textures[1];
        for (level, src) in levels.iter().enumerate() {
            let (w, h) = (sheets.width() >> level, sheets.height() >> level);
            if (src.width as u32, src.height as u32) == (w, h) && layer < sheets.depth_or_array_layers() {
                write_layer(queue, sheets, layer, level as u32, w, h, &src.pixels);
            }
        }
    }

    pub fn set_headlights(&self, headlights: &LightRows) {
        self.table.borrow_mut().set(PARAM_VEC4S, headlights);
    }

    pub fn set_body_boxes(&self, nearest_first: &[BodyBox]) {
        let mut rows = [NO_BODY_BOX; MAX_BODY_BOXES];
        for (dst, body) in rows.iter_mut().zip(nearest_first) {
            *dst = body.unit_rows();
        }
        self.table.borrow_mut().set(PARAM_VEC4S + HEADLIGHT_VEC4S, rows.as_flattened());
    }

    pub fn set_params(&self, params: &[[f32; 4]]) {
        let mut all = [[0.0f32; 4]; PARAM_VEC4S];
        for (dst, src) in all.iter_mut().zip(params) {
            *dst = *src;
        }
        self.table.borrow_mut().set(0, &all);
    }

    pub fn flush(&self, queue: &wgpu::Queue) {
        let mut table = self.table.borrow_mut();
        if let Some(changed) = table.take_changed() {
            queue.write_buffer(&self.params, (changed.start * 16) as u64, bytemuck::cast_slice(&table.rows[changed]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_sends_all_of_itself_once_then_only_the_rows_that_changed() {
        let mut t = Table::new(8);
        assert_eq!(t.take_changed(), Some(0..8));
        assert_eq!(t.take_changed(), None);
        t.set(2, &[[1.0; 4], [0.0; 4]]);
        t.set(5, &[[2.0; 4]]);
        assert_eq!(t.take_changed(), Some(2..6), "one write from the first changed row to the last");
        t.set(2, &[[1.0; 4]]);
        assert_eq!(t.take_changed(), None, "the same values again");
        assert_eq!((t.rows[2], t.rows[5]), ([1.0; 4], [2.0; 4]));
    }
}
