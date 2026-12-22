# Turns a hand-modelled low-poly body into a textured game body: UVs, colour, fills for glass and gaps, a blank number plate, and the exported .glb.
import bpy, os
import numpy as np
from mathutils import Vector

GLASS = (0.03, 0.035, 0.04)

def tris(o): return sum(len(p.vertices) - 2 for p in o.data.polygons)

def outward(o):
    # Paint and glass are told apart by which way each face points, so every face must point out of the car.
    bpy.context.view_layer.objects.active = o
    bpy.ops.object.mode_set(mode='EDIT'); bpy.ops.mesh.select_all(action='SELECT'); bpy.ops.mesh.normals_make_consistent(inside=False); bpy.ops.object.mode_set(mode='OBJECT')

def mirror_fill(own, covered, weight, below, col, tol=0.02):
    from mathutils.kdtree import KDTree
    cidx = np.flatnonzero(covered)
    good = weight >= below
    mirrored = np.zeros(len(col), bool)
    if not good.any(): return mirrored
    tree = KDTree(int(good.sum()))
    for i in cidx[good]: tree.insert(Vector(own[i]), int(i))
    tree.balance()
    for k in np.flatnonzero(~good):
        mirror = own[cidx[k]] * np.array([-1, 1, 1])
        _, j, dist = tree.find(Vector(mirror))
        if j is not None and dist < tol:
            col[cidx[k], :3] = col[j, :3]; mirrored[cidx[k]] = True
    return mirrored

def coverage_split(covered, normal, seen, mirrored, forced):
    underside = covered & (normal[:, 2] < -0.5)
    material = covered & forced & ~underside
    mirror = covered & mirrored & ~underside & ~material
    video = covered & seen & ~underside & ~material & ~mirror
    filled = covered & ~(underside | material | mirror | video)
    return {'seen by video': video, 'mirrored': mirror, 'material (Glass/Paint)': material, 'filled/grown': filled,
            'underside (normal z < -0.5)': underside}

def texture(low, out, glass_min_z, paint, rules, mirror_below=None, plate_size=(0.34, 0.17), tex_size=1024):
    slot_names = [s.material.name if s.material else '' for s in low.material_slots] or ['']
    face_slots = [float(p.material_index) for p in low.data.polygons]   # clearing the materials below resets these to 0
    img = bpy.data.images.new('car_body_texture', tex_size, tex_size)
    img.generated_color = (0.02, 0.02, 0.02, 1)
    mat = bpy.data.materials.new('car_body')
    mat.use_nodes = True
    tex = mat.node_tree.nodes.new('ShaderNodeTexImage'); tex.image = img
    mat.node_tree.links.new(tex.outputs['Color'], mat.node_tree.nodes['Principled BSDF'].inputs['Base Color'])
    mat.node_tree.nodes['Principled BSDF'].inputs['Roughness'].default_value = 0.5
    mat.node_tree.nodes.active = tex
    low.data.materials.clear(); low.data.materials.append(mat)
    while low.data.uv_layers: low.data.uv_layers.remove(low.data.uv_layers[0])
    low.data.uv_layers.new(name='UVMap')
    bpy.ops.object.select_all(action='DESELECT')
    low.select_set(True); bpy.context.view_layer.objects.active = low
    bpy.ops.object.mode_set(mode='EDIT')
    bpy.ops.mesh.select_all(action='SELECT')
    bpy.ops.uv.smart_project(angle_limit=1.15, island_margin=0.004)
    bpy.ops.object.mode_set(mode='OBJECT')

    sc = bpy.context.scene
    sc.render.engine = 'CYCLES'
    sc.cycles.samples = 4
    sc.cycles.device = 'GPU'
    col = np.empty(tex_size * tex_size * 4, np.float32); img.pixels.foreach_get(col); col = col.reshape(-1, 4)

    def bake_own(output, face_attribute=None):
        # Bakes a property of the low-poly body itself (where each texel is, or which way it faces).
        m = bpy.data.materials.new(output); m.use_nodes = True; nt = m.node_tree
        e = nt.nodes.new('ShaderNodeEmission')
        if face_attribute:
            src = nt.nodes.new('ShaderNodeAttribute'); src.attribute_type = 'GEOMETRY'; src.attribute_name = face_attribute
            nt.links.new(src.outputs['Fac'], e.inputs['Color'])
        else:
            nt.links.new(nt.nodes.new('ShaderNodeNewGeometry').outputs[output], e.inputs['Color'])
        nt.links.new(e.outputs['Emission'], nt.nodes['Material Output'].inputs['Surface'])
        t = nt.nodes.new('ShaderNodeTexImage'); t.image = bpy.data.images.new(output, tex_size, tex_size, float_buffer=True)
        t.image.generated_color = (0, 0, 100, 1); nt.nodes.active = t
        low.data.materials[0] = m
        bpy.ops.object.bake(type='EMIT', use_selected_to_active=False, margin=0, use_clear=False)
        low.data.materials[0] = mat
        px = np.empty(tex_size * tex_size * 4, np.float32); t.image.pixels.foreach_get(px)
        return px.reshape(-1, 4)[:, :3]
    own, normal = bake_own('Position'), bake_own('Normal')
    slot_attr = low.data.attributes.new('slot', 'FLOAT', 'FACE')
    slot_attr.data.foreach_set('value', face_slots)
    slot = bake_own('slot', face_attribute='slot')[:, 0]
    low.data.attributes.remove(slot_attr)
    slot_index = np.clip(np.round(slot), 0, len(slot_names) - 1).astype(int)
    covered = own[:, 2] < 50

    colour, weight = paint(own[covered], normal[covered])
    col[covered, :3] = colour
    quality = np.zeros(len(own), np.float32); quality[covered] = weight
    seen = np.zeros(len(own), bool); seen[covered] = weight >= 1e-3
    filled = covered & ~seen
    mirrored = np.zeros(len(own), bool)
    if mirror_below is not None:
        mirrored = mirror_fill(own, covered, weight, mirror_below, col)
        filled &= ~mirrored
        print('MIRRORED %.0f%% of the body from its other side' % (100 * mirrored.sum() / covered.sum()))
    print('PAINT VIDEO saw %.0f%% of the body' % (100 * seen.sum() / covered.sum()))

    # Where no frame saw the body, glass above the beltline goes flat dark, as does the underside; other gaps take the
    # colour of the real surface around them.
    glass = filled & (own[:, 2] > glass_min_z) & (normal[:, 2] < 0.7)
    paint_mask, glass_mask, paint_rgb = rules(normal, covered, quality, col[:, :3], slot_index, slot_names, glass)
    col[paint_mask, :3] = paint_rgb
    col[glass_mask, :3] = GLASS
    forced = paint_mask | glass_mask
    filled &= ~forced; glass &= ~forced
    dark = filled & (normal[:, 2] < -0.7)
    gap = filled & ~glass & ~dark
    col[glass, :3] = GLASS
    col[dark, :3] = (0.02, 0.02, 0.02)
    known = (covered & ~gap).reshape(tex_size, tex_size)
    rgb = np.where(known[..., None], col[:, :3].reshape(tex_size, tex_size, 3), 0)
    todo = gap.reshape(tex_size, tex_size).copy()
    # Grow the known colours into the gaps a texel at a time; neighbouring texels are almost always on the same face.
    for _ in range(tex_size // 4):
        if not todo.any(): break
        total = np.zeros_like(rgb); count = np.zeros(known.shape)
        pad_rgb, pad_known = np.pad(rgb, ((1, 1), (1, 1), (0, 0))), np.pad(known, 1)
        for a, b in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            total += pad_rgb[1 + a:1 + a + tex_size, 1 + b:1 + b + tex_size]; count += pad_known[1 + a:1 + a + tex_size, 1 + b:1 + b + tex_size]
        grow = todo & (count > 0)
        rgb[grow] = total[grow] / count[grow, None]; known |= grow; todo &= ~grow
    col[:, :3] = np.where(gap[:, None], rgb.reshape(-1, 3), col[:, :3])
    print('FILLED %.0f%% of the body: %.0f%% glass, %.0f%% from the surrounding surface' % (
        100 * filled.sum() / covered.sum(), 100 * glass.sum() / covered.sum(), 100 * gap.sum() / covered.sum()))
    split = coverage_split(covered, normal, seen, mirrored, forced)
    print('COVERAGE of %d body texels: ' % covered.sum() + ', '.join(
        '%s %.0f%%' % (name, 100 * mask.sum() / covered.sum()) for name, mask in split.items()))

    # Blank the rear number plate: every car wears the same plate, so slide a plate-sized rectangle over the rear
    # (1 cm grid, x by height) and take the spot that is most white; badges and lights are bright but not plate-shaped.
    rear_face = (own[:, 1] < own[own[:, 2] < 50, 1].min() + 0.25) & (np.abs(own[:, 0]) < 0.5) & (own[:, 2] > 0.2) & (own[:, 2] < 1.0)
    bright = (col[:, :3].min(1) > 0.4) & (col[:, :3].max(1) - col[:, :3].min(1) < 0.2)   # off-white: the plate is a little warm-tinted
    gx = ((own[:, 0] + 0.5) * 100).astype(int); gz = ((own[:, 2] - 0.2) * 100).astype(int)
    total = np.zeros((100, 80)); white = np.zeros((100, 80))
    np.add.at(total, (gx[rear_face], gz[rear_face]), 1); np.add.at(white, (gx[rear_face & bright], gz[rear_face & bright]), 1)
    w, h = round(plate_size[0] * 100), round(plate_size[1] * 100)
    def box_sums(grid):
        c = np.pad(grid.cumsum(0).cumsum(1), ((1, 0), (1, 0)))
        return c[w:, h:] - c[:-w, h:] - c[w:, :-h] + c[:-w, :-h]
    white_in, total_in = box_sums(white), box_sums(total)
    i, j = np.unravel_index(white_in.argmax(), white_in.shape)
    share = white_in[i, j] / max(total_in[i, j], 1)
    if share > 0.4:
        x0, z0 = i / 100 - 0.5, j / 100 + 0.2
        fill = rear_face & (own[:, 0] > x0) & (own[:, 0] < x0 + plate_size[0]) & (own[:, 2] > z0) & (own[:, 2] < z0 + plate_size[1])
        col[fill, :3] = np.median(col[fill & bright, :3], axis=0)
        print('PLATE blanked at x %.2f..%.2f, z %.2f..%.2f' % (x0, x0 + plate_size[0], z0, z0 + plate_size[1]))
    else:
        print('PLATE not found (best %.0f%% white)' % (100 * share))
    img.pixels.foreach_set(col.ravel())
    img.filepath_raw = os.path.join(out, 'car_body_texture.png'); img.file_format = 'PNG'; img.save()

    bpy.ops.object.select_all(action='DESELECT')
    low.select_set(True)
    bpy.ops.export_scene.gltf(filepath=os.path.join(out, 'car_body.glb'), use_selection=True, export_format='GLB')
    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(out, 'car_body.blend'))
    print('DONE')
