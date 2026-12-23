"""The room of the pictures in docs/media, built and rendered with Blender.

Light adds up: every light is rendered by itself, once, and `mix.py` puts the pictures together with the colours
the mod itself gives. Three lights share one render as pure red, green and blue, so every surface here is grey.

blender -b --factory-startup -P scene.py -- <out folder> <camera> [preview | lights] [part/parts]
"""
import json
import math
import os
import sys

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector

args = sys.argv[sys.argv.index("--") + 1:]
OUT, VIEW, MODE = args[0], args[1], args[2] if len(args) > 2 else "preview"
PART, PARTS = (int(v) for v in args[3].split("/")) if len(args) > 3 else (0, 1)
GPU = os.environ.get("SHOWCASE_GPU", "RTX 2080")

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
ROOT = scene.collection
LIGHTS = []  # what mix.py and the recorder need to know of each light, in the order of the renders
MESHES = {}


# ---- materials ----------------------------------------------------------------------------------------------
def material(name, grey=0.5, rough=0.5, metal=0.0, spec=0.5, **more):
    m = bpy.data.materials.new(name)
    p = m.node_tree.nodes["Principled BSDF"]
    p.inputs["Base Color"].default_value = (grey, grey, grey, 1)
    p.inputs["Roughness"].default_value = rough
    p.inputs["Metallic"].default_value = metal
    p.inputs["Specular IOR Level"].default_value = spec
    for k, v in more.items():
        p.inputs[k.replace("_", " ")].default_value = v
    return m


def bumpy(m, scale, strength, stretch=(1, 1, 1)):
    t = m.node_tree
    noise, bump, coord, mapping = (t.nodes.new(n) for n in ("ShaderNodeTexNoise", "ShaderNodeBump", "ShaderNodeTexCoord", "ShaderNodeMapping"))
    mapping.inputs["Scale"].default_value = stretch
    noise.inputs["Scale"].default_value = scale
    noise.inputs["Detail"].default_value = 6
    bump.inputs["Strength"].default_value = strength
    bump.inputs["Distance"].default_value = 0.002
    t.links.new(coord.outputs["Object"], mapping.inputs["Vector"])
    t.links.new(mapping.outputs["Vector"], noise.inputs["Vector"])
    t.links.new(noise.outputs["Fac"], bump.inputs["Height"])
    t.links.new(bump.outputs["Normal"], t.nodes["Principled BSDF"].inputs["Normal"])
    return m


def glass():
    """A thin pane: light goes straight through, and it mirrors a little."""
    m = bpy.data.materials.new("glass")
    t = m.node_tree
    t.nodes.clear()
    out, blend, clear, shine, fresnel = (t.nodes.new(n) for n in ("ShaderNodeOutputMaterial", "ShaderNodeMixShader", "ShaderNodeBsdfTransparent", "ShaderNodeBsdfGlossy", "ShaderNodeLayerWeight"))
    fresnel.inputs["Blend"].default_value = 0.12
    clear.inputs["Color"].default_value = (0.93, 0.93, 0.93, 1)
    shine.inputs["Roughness"].default_value = 0.02
    t.links.new(fresnel.outputs["Fresnel"], blend.inputs["Fac"])
    t.links.new(clear.outputs[0], blend.inputs[1])
    t.links.new(shine.outputs[0], blend.inputs[2])
    t.links.new(blend.outputs[0], out.inputs["Surface"])
    return m


def milky(name, through):
    """Plastic that lets light through: the blades of a fan, the shade of a lamp."""
    m = bpy.data.materials.new(name)
    t = m.node_tree
    t.nodes.clear()
    out, blend, solid, lit = (t.nodes.new(n) for n in ("ShaderNodeOutputMaterial", "ShaderNodeMixShader", "ShaderNodeBsdfDiffuse", "ShaderNodeBsdfTranslucent"))
    solid.inputs["Color"].default_value = lit.inputs["Color"].default_value = (0.8, 0.8, 0.8, 1)
    blend.inputs["Fac"].default_value = through
    t.links.new(solid.outputs[0], blend.inputs[1])
    t.links.new(lit.outputs[0], blend.inputs[2])
    t.links.new(blend.outputs[0], out.inputs["Surface"])
    return m


def glowing(name, strength, round_=False):
    """Shines in the colour each point of the mesh has in its attribute `led`. `round_`: less towards the rim, as a
    shade of milk glass does."""
    m = bpy.data.materials.new(name)
    t = m.node_tree
    t.nodes.clear()
    out, light, color = (t.nodes.new(n) for n in ("ShaderNodeOutputMaterial", "ShaderNodeEmission", "ShaderNodeAttribute"))
    color.attribute_name = "led"
    light.inputs["Strength"].default_value = strength
    if round_:
        view, scale = t.nodes.new("ShaderNodeLayerWeight"), t.nodes.new("ShaderNodeMapRange")
        view.inputs["Blend"].default_value = 0.5
        for k, v in {"From Min": 0.0, "From Max": 1.0, "To Min": strength * 1.25, "To Max": strength * 0.30}.items():
            scale.inputs[k].default_value = v
        t.links.new(view.outputs["Facing"], scale.inputs["Value"])
        t.links.new(scale.outputs["Result"], light.inputs["Strength"])
    t.links.new(color.outputs["Color"], light.inputs["Color"])
    t.links.new(light.outputs[0], out.inputs["Surface"])
    return m


def picture_material(name, draw, size, strength):
    """A display with a drawing on it: `draw(x, y)` takes and gives arrays from 0 to 1."""
    w, h = size
    img = bpy.data.images.new(name, w, h, float_buffer=True)
    x, y = np.meshgrid((np.arange(w) + 0.5) / w, (np.arange(h) + 0.5) / h)
    px = np.ones((h, w, 4), np.float32)
    px[..., :3] = draw(x, y)
    img.pixels.foreach_set(px.ravel())
    m = bpy.data.materials.new(name)
    t = m.node_tree
    t.nodes.clear()
    out, light, tex = (t.nodes.new(n) for n in ("ShaderNodeOutputMaterial", "ShaderNodeEmission", "ShaderNodeTexImage"))
    tex.image = img
    light.inputs["Strength"].default_value = strength
    t.links.new(tex.outputs["Color"], light.inputs["Color"])
    t.links.new(light.outputs[0], out.inputs["Surface"])
    return m


M = {
    "wall": bumpy(material("wall", 0.62, 0.85), 60, 0.15),
    "slat": bumpy(material("slat", 0.20, 0.45), 14, 0.25, (8, 8, 0.6)),
    "felt": material("felt", 0.04, 0.95),
    "ceiling": material("ceiling", 0.78, 0.9),
    "floor": bumpy(material("floor", 0.16, 0.38), 5, 0.25, (1, 9, 1)),
    "rug": bumpy(material("rug", 0.22, 0.95), 160, 0.8),
    "desk": bumpy(material("desk", 0.035, 0.22), 9, 0.05, (1, 12, 1)),
    "metal": material("metal", 0.35, 0.32, 1.0),
    "bright": material("bright", 0.7, 0.18, 1.0),
    "black": material("black", 0.018, 0.42),
    "shiny": material("shiny", 0.012, 0.12),
    "matt": material("matt", 0.05, 0.7),
    "white": material("white", 0.72, 0.35),
    "board": bumpy(material("board", 0.03, 0.5), 200, 0.4),
    "grey": material("grey", 0.24, 0.5),
    "leaf": material("leaf", 0.22, 0.45),
    "cloth": bumpy(material("cloth", 0.02, 0.8), 500, 0.5),
    "glass": glass(),
    "blade": milky("blade", 0.55),
    "shade": milky("shade", 0.5),
    "off": material("off", 0.55, 0.4),
    "key": material("key", 0.03, 0.45),
    "dark": material("dark", 0.004, 0.25),
}


# ---- shapes -------------------------------------------------------------------------------------------------
def thing(name, data, mat=None, at=(0, 0, 0), turn=(0, 0, 0), into=None):
    o = bpy.data.objects.new(name, data)
    ROOT.objects.link(o)
    if mat is not None and data is not None and hasattr(data, "materials") and not data.materials:
        data.materials.append(M[mat] if isinstance(mat, str) else mat)
    o.location, o.rotation_euler = at, turn
    if into is not None:
        o.parent = into
    return o


def mesh_of(build, name="m", smooth=False):
    b = bmesh.new()
    build(b)
    m = bpy.data.meshes.new(name)
    b.to_mesh(m)
    b.free()
    if smooth:
        m.polygons.foreach_set("use_smooth", [True] * len(m.polygons))
    return m


def box(size, at, mat, bevel=0.003, turn=(0, 0, 0), into=None, name="box"):
    key = (tuple(round(s, 5) for s in size), round(bevel, 5), str(mat))
    if key not in MESHES:
        def build(b):
            bmesh.ops.create_cube(b, size=1.0)
            bmesh.ops.scale(b, vec=size, verts=b.verts)
            if bevel:
                bmesh.ops.bevel(b, geom=b.edges[:], offset=min(bevel, min(size) * 0.45), segments=3, affect="EDGES", profile=0.5)
        MESHES[key] = mesh_of(build, name, smooth=bool(bevel))
    return thing(name, MESHES[key], mat, at, turn, into)


def rod(radius, length, at, mat, turn=(0, 0, 0), into=None, sides=48, tip=None, bevel=0.0, name="rod"):
    def build(b):
        bmesh.ops.create_cone(b, cap_ends=True, segments=sides, radius1=radius, radius2=radius if tip is None else tip, depth=length)
        if bevel:
            rims = [e for e in b.edges if abs(e.verts[0].co.z - e.verts[1].co.z) < 1e-6]
            bmesh.ops.bevel(b, geom=rims, offset=bevel, segments=3, affect="EDGES", profile=0.5)
    m = mesh_of(build, name)
    m.polygons.foreach_set("use_smooth", [len(p.vertices) == 4 for p in m.polygons])
    return thing(name, m, mat, at, turn, into)


def ball(radius, at, mat, into=None, scale=(1, 1, 1), name="ball"):
    m = mesh_of(lambda b: (bmesh.ops.create_uvsphere(b, u_segments=48, v_segments=32, radius=radius), bmesh.ops.scale(b, vec=scale, verts=b.verts)), name, True)
    return thing(name, m, mat, at, (0, 0, 0), into)


def ring(radius, thick, at, mat, turn=(0, 0, 0), into=None, steps=96, flat=1.0, name="ring"):
    """Lies in x and y, starts at the top (+y) and runs clockwise."""
    n = 14
    def build(b):
        rows = []
        for i in range(steps):
            a = 2 * math.pi * i / steps
            rows.append([b.verts.new(((radius + thick * math.cos(c)) * math.sin(a), (radius + thick * math.cos(c)) * math.cos(a), thick * flat * math.sin(c)))
                         for c in (2 * math.pi * k / n for k in range(n))])
        for i in range(steps):
            for k in range(n):
                b.faces.new((rows[i][k], rows[(i + 1) % steps][k], rows[(i + 1) % steps][(k + 1) % n], rows[i][(k + 1) % n]))
        bmesh.ops.recalc_face_normals(b, faces=b.faces)
    return thing(name, mesh_of(build, name, True), mat, at, turn, into)


def tube(points, radius, mat, into=None, name="tube", closed=False):
    c = bpy.data.curves.new(name, "CURVE")
    c.dimensions, c.bevel_depth, c.bevel_resolution, c.resolution_u = "3D", radius, 4, 16
    s = c.splines.new("BEZIER")
    s.bezier_points.add(len(points) - 1)
    for p, co in zip(s.bezier_points, points):
        p.co, p.handle_left_type, p.handle_right_type = co, "AUTO", "AUTO"
    s.use_cyclic_u = closed
    c.materials.append(M[mat] if isinstance(mat, str) else mat)
    return thing(name, c, None, into=into)


def path_strip(points, width, across, at=(0, 0, 0), into=None, turn=(0, 0, 0), steps=6, name="strip"):
    """A flat band along points, `width` wide in the direction `across`. Its vertices know how far along they are."""
    pts = [Vector(p) for p in points]
    fine = [pts[0]]
    for a, b in zip(pts, pts[1:]):
        fine += [a.lerp(b, k / steps) for k in range(1, steps + 1)]
    far = [0.0]
    for a, b in zip(fine, fine[1:]):
        far.append(far[-1] + (b - a).length)
    side = Vector(across).normalized() * width / 2
    def build(b):
        rows = [(b.verts.new(p - side), b.verts.new(p + side)) for p in fine]
        for a, c in zip(rows, rows[1:]):
            b.faces.new((a[0], c[0], c[1], a[1]))
    o = thing(name, mesh_of(build, name), "off", at, turn, into)
    return o, np.repeat(np.array(far) / far[-1], 2)


# ---- lights -------------------------------------------------------------------------------------------------
class Glow:
    """Lights that share one mesh. `weights`: one row for each light, one number for each vertex."""

    def __init__(self, kind, objects, weights, places, device=None, strength=10.0, hidden=False):
        self.kind, self.objects, self.weights, self.hidden = kind, objects, [np.asarray(w, np.float32) for w in weights], hidden
        self.on = glowing(f"{kind} on", strength, kind in ("left", "right"))
        for o in objects:
            if "led" not in o.data.color_attributes:
                o.data.color_attributes.new("led", "FLOAT_COLOR", "POINT")
        for i, place in enumerate(places):
            LIGHTS.append({"kind": kind, "device": device, "x": place[0], "y": place[1]})
        self.first = len(LIGHTS) - len(places)
        self.count = len(places)
        GLOWS.append(self)

    def show(self, colors):
        """`colors`: number of a light here to a colour. Dark ones are no light at all, which saves samples."""
        lit = any(any(c) for c in colors.values())
        for o in self.objects:
            m = self.on if lit else M["dark" if self.hidden else "off"]
            if o.material_slots[0].material != m:
                o.material_slots[0].link = "OBJECT"
                o.material_slots[0].material = m
            if lit:
                n = len(o.data.vertices)
                total = np.zeros((n, 4), np.float32)
                total[:, 3] = 1
                for i, c in colors.items():
                    total[:, :3] += self.weights[i][:n, None] * np.array(c, np.float32)
                o.data.color_attributes["led"].data.foreach_set("color", total.ravel())
                o.data.update()


GLOWS = []


def hats(at, count, closed=False):
    """How much each of `count` lights in a row adds at each point (0 to 1 along it): one runs into the next."""
    at = np.asarray(at, float)
    out = []
    for i in range(count):
        if closed:
            d = np.abs((at - i / count + 0.5) % 1.0 - 0.5) * count
        else:
            d = np.abs(np.clip(at, 0.5 / count, 1 - 0.5 / count) - (i + 0.5) / count) * count
        k = np.clip(1 - d, 0, 1)
        out.append(k * k * (3 - 2 * k))
    return out


# ---- the room -----------------------------------------------------------------------------------------------
W, H, DEEP = 1.62, 1.98, 2.3 if VIEW == "room" else 3.6
DESK = 0.74
box((2 * W + 0.4, 0.1, H + 0.2), (0, 0.05, H / 2), "wall", 0, name="back wall")
OPEN = []  # what a look into the room from outside goes through
OPEN.append(box((0.1, DEEP, H + 0.2), (-W - 0.05, -DEEP / 2, H / 2), "wall", 0))
box((0.1, DEEP, H + 0.2), (W + 0.05, -DEEP / 2, H / 2), "wall", 0)
box((2 * W, DEEP, 0.1), (0, -DEEP / 2, -0.05), "floor", 0)
ceiling = box((2 * W + 0.4, DEEP + 0.4, 0.1), (0, -DEEP / 2 + 0.2, H + 0.05), "ceiling", 0)
box((2.3, 1.5, 0.012), (0, -1.35, 0.006), "rug", 0.004)
box((2 * W, 0.012, 0.09), (0, -0.006, 0.045), "white", 0.002)

# slats behind the desk: light from above and below draws them
box((2.5, 0.006, 1.24), (0, -0.003, 1.18), "felt", 0)
for i in range(46):
    box((0.031, 0.024, 1.24), (-1.215 + i * 0.054, -0.017, 1.18), "slat", 0.002)

# the ledge for the ceiling's strip, on three walls
EDGE = 1.845
for size, at in [((2 * W, 0.075, 0.014), (0, -0.0375, EDGE)), ((2 * W, 0.01, 0.036), (0, -0.075, EDGE + 0.012)),
                 ((0.075, DEEP, 0.014), (-W + 0.0375, -DEEP / 2, EDGE)), ((0.01, DEEP, 0.036), (-W + 0.075, -DEEP / 2, EDGE + 0.012)),
                 ((0.075, DEEP, 0.014), (W - 0.0375, -DEEP / 2, EDGE)), ((0.01, DEEP, 0.036), (W - 0.075, -DEEP / 2, EDGE + 0.012))]:
    o = box(size, at, "white", 0.002)
    OPEN += [o] if at[0] < -1 else []
sky = []
for z, into_room, broad in [(EDGE + 0.012, 0.035, 0.02), (EDGE - 0.0095, 0.045, 0.008)]:
    d = into_room
    o, _ = path_strip([(-W + d, -DEEP, z), (-W + d, -d, z)], broad, (1, 0, 0))
    p, _ = path_strip([(-W + d, -d, z), (W - d, -d, z)], broad, (0, 1, 0))
    q, _ = path_strip([(W - d, -d, z), (W - d, -DEEP, z)], broad, (1, 0, 0))
    sky += [o, p, q]
    OPEN.append(o)
Glow("sky", sky, [np.ones(4000)], [(0, 0)], strength=16)

# the desk, and the light along its edge
box((2.62, 0.80, 0.036), (0.04, -0.44, DESK - 0.018), "desk", 0.006, name="desk")
for x in (-1.17, 1.25):
    box((0.05, 0.62, 0.03), (x, -0.44, 0.015), "metal", 0.004)
    box((0.05, 0.07, DESK - 0.036), (x, -0.44, (DESK - 0.036) / 2), "metal", 0.004)
box((2.3, 0.018, 0.30), (0.04, -0.10, 0.55), "matt", 0.004)
box((0.42, 0.56, 0.54), (0.86, -0.42, 0.29), "black", 0.008)
for z in (0.14, 0.31, 0.48):
    box((0.40, 0.012, 0.155), (0.86, -0.704, z), "matt", 0.005)
    box((0.12, 0.012, 0.010), (0.86, -0.714, z + 0.045), "metal", 0.003)
edge, _ = path_strip([(-1.25, -0.8415, DESK - 0.0275), (1.33, -0.8415, DESK - 0.0275)], 0.010, (0, 0, 1), name="desk edge")
under, _ = path_strip([(-1.2, -0.80, DESK - 0.040), (1.28, -0.80, DESK - 0.040)], 0.016, (0, 1, 0), name="under desk")
back, _ = path_strip([(-1.2, -0.05, 0.36), (1.28, -0.05, 0.36)], 0.016, (0, 1, 0), name="behind desk")
Glow("floor", [edge, under, back], [np.ones(4000)], [(0, 0)], strength=16)

# a lamp on the desk and a column of light in the corner, on each side
for side, x, column in [("left", -1.06, -1.46), ("right", 1.235, 1.49)]:
    globe = ball(0.088, (x, -0.33, DESK + 0.108), "off", scale=(1, 1, 0.94), name=side)
    rod(0.058, 0.026, (x, -0.33, DESK + 0.013), "metal", bevel=0.004)
    tall = rod(0.019, 1.36, (column, -0.16, 0.86), "off", name=side)
    rod(0.10, 0.016, (column, -0.16, 0.008), "black", bevel=0.004)
    rod(0.021, 0.17, (column, -0.16, 0.10), "black")
    rod(0.021, 0.012, (column, -0.16, 1.546), "black")
    Glow(side, [globe, tall], [np.ones(4000)], [(0, 0)], strength=9)


# ---- on the desk --------------------------------------------------------------------------------------------
SCREEN = (-0.34, -0.36, DESK + 0.345)
SW, SH = 0.86, 0.86 * 9 / 16
box((SW + 0.022, 0.030, SH + 0.022), (SCREEN[0], SCREEN[1] + 0.017, SCREEN[2]), "black", 0.005)
box((0.40, 0.05, 0.26), (SCREEN[0], SCREEN[1] + 0.05, SCREEN[2] - 0.02), "matt", 0.018)
box((0.055, 0.03, 0.26), (SCREEN[0], SCREEN[1] + 0.075, DESK + 0.15), "metal", 0.008)
box((0.30, 0.20, 0.012), (SCREEN[0], SCREEN[1] + 0.05, DESK + 0.006), "metal", 0.005)
SX, SY = 8, 5
def screen_mesh(b):
    nx, ny = 33, 21
    v = [[b.verts.new(((i / (nx - 1) - 0.5) * SW, 0, (0.5 - j / (ny - 1)) * SH)) for i in range(nx)] for j in range(ny)]
    for j in range(ny - 1):
        for i in range(nx - 1):
            b.faces.new((v[j][i], v[j + 1][i], v[j + 1][i + 1], v[j][i + 1]))
screen = thing("screen", mesh_of(screen_mesh), "dark", SCREEN)
co = np.array([v.co for v in screen.data.vertices])
across, down = hats(co[:, 0] / SW + 0.5, SX), hats(0.5 - co[:, 2] / SH, SY)
Glow("screen", [screen], [across[i] * down[j] for j in range(SY) for i in range(SX)], [((i + 0.5) / SX, (j + 0.5) / SY) for j in range(SY) for i in range(SX)], strength=3, hidden=True)

# keyboard: 21 columns, 6 rows, with a light under each key and one in its letter
KEY = 0.0205
keyboard = thing("keyboard", None, at=(-0.36, -0.665, DESK + 0.014), turn=(math.radians(5), 0, 0))
box((KEY * 22.2, 0.158, 0.014), (0, 0, 0), "black", 0.005, into=keyboard)
box((KEY * 22.2, 0.052, 0.012), (0, -0.108, -0.004), "matt", 0.006, into=keyboard)
rod(0.007, 0.05, (0.185, 0.070, 0.010), "bright", (0, math.pi / 2, 0), into=keyboard)
rows = [
    [(0, 1), *[(2 + i, 1) for i in range(4)], *[(6.5 + i, 1) for i in range(4)], *[(11 + i, 1) for i in range(4)], *[(15.4 + i, 1) for i in range(3)]],
    [*[(i, 1) for i in range(13)], (13, 2), *[(15.4 + i, 1) for i in range(3)], *[(18.7 + i, 1) for i in range(3)]],
    [(0, 1.5), *[(1.5 + i, 1) for i in range(12)], (13.5, 1.5), *[(15.4 + i, 1) for i in range(3)], *[(18.7 + i, 1) for i in range(3)]],
    [(0, 1.75), *[(1.75 + i, 1) for i in range(11)], (12.75, 2.25), *[(18.7 + i, 1) for i in range(3)]],
    [(0, 2.25), *[(2.25 + i, 1) for i in range(10)], (12.25, 2.75), (16.4, 1), *[(18.7 + i, 1) for i in range(3)]],
    [(0, 1.25), (1.25, 1.25), (2.5, 1.25), (3.75, 6.25), (10, 1.25), (11.25, 1.25), (12.5, 1.25), (13.75, 1.25), *[(15.4 + i, 1) for i in range(3)], (18.7, 2), (20.7, 1)],
]
for r, row in enumerate(rows):
    y = 0.056 - r * KEY * 1.06 - (0.004 if r else 0)
    for x0, w in row:
        x = (x0 + w / 2 - 10.85) * KEY
        plate = box((w * KEY - 0.0008, KEY - 0.0004, 0.0012), (x, y, 0.0078), "off", 0, into=keyboard, name="key light")
        plate.data = plate.data.copy()
        cap = box((w * KEY - 0.0062, KEY - 0.0062, 0.0085), (x, y, 0.0140), "key", 0.0018, into=keyboard)
        sign = box((0.0062, 0.0062, 0.0006), (x, y + 0.0008, 0.0184), "off", 0, into=keyboard, name="key sign")
        sign.data = sign.data.copy()
        Glow("keyboard", [plate, sign], [np.ones(8)], [((x0 + w / 2) / 21.7, r / 5)], device="keyboard", strength=20)

# mouse pad with light around three sides, and the mouse
box((0.33, 0.27, 0.006), (0.11, -0.66, DESK + 0.003), "cloth", 0.003)
rim, along = path_strip([(-0.055, -0.527, 0), (-0.055, -0.793, 0), (0.275, -0.793, 0), (0.275, -0.527, 0)], 0.007, (0.001, 0.001, 1), (0, 0, DESK + 0.0045), steps=12)
rim.data.transform(Matrix.Translation((0, 0, 0)))
o, i = Vector((0.11, -0.66)), []
for k in range(15):
    s = (k + 0.5) / 15 * (0.266 * 2 + 0.33)
    i.append((0.0, s / 0.266) if s < 0.266 else (((s - 0.266) / 0.33), 1.0) if s < 0.596 else (1.0, 1 - (s - 0.596) / 0.266))
Glow("mousepad", [rim], hats(along, 15), i, device="mousepad", strength=26)
mouse = thing("mouse", None, at=(0.13, -0.655, DESK + 0.006), turn=(0, 0, math.radians(-8)))
ball(0.05, (0, 0, 0.002), "shiny", mouse, (0.64, 1.18, 0.66))
wheel = rod(0.0075, 0.006, (0, 0.036, 0.0215), "off", (0, math.pi / 2, 0), into=mouse)
stripe = ring(0.0425, 0.0022, (0, 0, 0.0035), "off", into=mouse)
stripe.scale = (0.76, 1.38, 1)
Glow("mouse", [wheel, stripe], [np.ones(4000)], [(0.5, 0.5)], device="mouse", strength=16)

# a controller, leaning on a small stand
pad = thing("pad", None, at=(-0.80, -0.655, DESK + 0.047), turn=(math.radians(52), 0, math.radians(14)))
meta = bpy.data.metaballs.new("pad")
meta.resolution = meta.render_resolution = 0.0028
meta.threshold = 0.25
for kind, co, r, size, turn in [("ELLIPSOID", (0, 0.004, 0), 0.05, (1.5, 0.62, 0.42), 0), ("ELLIPSOID", (-0.056, -0.018, -0.002), 0.05, (0.50, 1.02, 0.46), -0.34), ("ELLIPSOID", (0.056, -0.018, -0.002), 0.05, (0.50, 1.02, 0.46), 0.34)]:
    e = meta.elements.new(type=kind)
    e.co, e.radius, e.size_x, e.size_y, e.size_z = co, r, *size
    e.rotation = Euler((0, 0, turn)).to_quaternion()
meta.materials.append(M["white"])
thing("pad body", meta, None, into=pad)
bpy.context.view_layer.update()
box((0.052, 0.034, 0.006), (0, 0.016, 0.0165), "white", 0.003, into=pad)
for x in (-0.026, 0.026):
    rod(0.0105, 0.012, (x, -0.012, 0.021), "black", into=pad, bevel=0.003)
    rod(0.0125, 0.006, (x, -0.012, 0.014), "black", into=pad, bevel=0.002)
for x, y in [(0.052, 0.024), (0.052, 0.006), (0.061, 0.015), (0.043, 0.015), (-0.052, 0.022), (-0.052, 0.008), (-0.059, 0.015), (-0.045, 0.015)]:
    rod(0.0042, 0.006, (x, y, 0.0155), "grey", into=pad, bevel=0.001)
bars = [box((0.0032, 0.036, 0.003), (x, 0.016, 0.0185), "off", 0, into=pad, name="bar") for x in (-0.0285, 0.0285)]
bars.append(box((0.056, 0.0028, 0.003), (0, -0.0025, 0.0185), "off", 0, into=pad, name="bar"))
for b in bars:
    b.data = b.data.copy()
Glow("pad", bars, [np.ones(400)], [(0, 0.5)], device="pad", strength=34)
box((0.07, 0.05, 0.012), (-0.80, -0.628, DESK + 0.006), "black", 0.004, turn=(0, 0, math.radians(14)))
box((0.05, 0.008, 0.075), (-0.79, -0.618, DESK + 0.035), "black", 0.003, turn=(math.radians(-32), 0, math.radians(14)))

# small things
rod(0.036, 0.088, (-0.93, -0.50, DESK + 0.044), "white", bevel=0.004)
rod(0.032, 0.002, (-0.93, -0.50, DESK + 0.0885), "black")
ring(0.022, 0.005, (-0.972, -0.50, DESK + 0.046), "white", (math.pi / 2, 0, 0))
for x, s in [(-1.03, 1), (1.02, 1)]:
    z = 1.47 if s else 1.5
    box((0.52, 0.16, 0.022), (x, -0.105, z), "black", 0.004)
def palm(at, high, into=None, leaves=9):
    root = thing("palm", None, at=at, into=into)
    rod(0.036, 0.062, (0, 0, 0.031), "white", into=root, tip=0.044, bevel=0.003)
    tube([(0, 0, 0.05), (0.008, 0, 0.05 + high * 0.4), (0.0, 0.004, 0.05 + high * 0.75)], 0.0052, "grey", root)
    for k in range(leaves):
        a, up = 2 * math.pi * k / leaves + 0.3, 0.7 + 0.5 * ((k * 7) % 3) / 2
        def build(b):
            last = None
            for s in range(9):
                q = s / 8
                far, z = 0.13 * high / 0.3 * q, (0.10 * up * math.sin(q * 2.4) - 0.05 * q * q) * high / 0.3
                w = 0.020 * math.sin(math.pi * min(1, 0.12 + q * 0.9)) + 0.0006
                mid = Vector((math.cos(a) * far, math.sin(a) * far, z))
                side = Vector((-math.sin(a), math.cos(a), 0)) * w
                now = (b.verts.new(mid - side - Vector((0, 0, w * 0.5))), b.verts.new(mid), b.verts.new(mid + side - Vector((0, 0, w * 0.5))))
                if last:
                    b.faces.new((last[0], now[0], now[1], last[1]))
                    b.faces.new((last[1], now[1], now[2], last[2]))
                last = now
        thing("leaf", mesh_of(build, "leaf", True), "leaf", (0, 0, 0.05 + high * 0.75), into=root)
palm((-1.16, -0.105, 1.481), 0.24)
palm((1.18, -0.105, 1.481), 0.17, leaves=7)
for k, (w, h) in enumerate([(0.030, 0.17), (0.024, 0.19), (0.034, 0.165), (0.026, 0.182)]):
    box((w, 0.11, h), (-1.0 + k * 0.034, -0.095, 1.481 + h / 2), ["grey", "white", "matt", "metal"][k], 0.003)
car = thing("toy", None, at=(0.93, -0.11, 1.481), turn=(0, 0, math.radians(12)))
box((0.15, 0.062, 0.020), (0, 0, 0.022), "white", 0.008, into=car)
box((0.070, 0.054, 0.018), (0.010, 0, 0.039), "shiny", 0.009, into=car)
for x in (-0.045, 0.047):
    for y in (-0.030, 0.030):
        rod(0.0135, 0.012, (x, y, 0.0135), "black", (math.pi / 2, 0, 0), into=car)


# ---- the PC -------------------------------------------------------------------------------------------------
# Its front looks along -y, its pane along -x; turned so that both can be seen.
PC = thing("pc", None, at=(0.735, -0.455, DESK + 0.014), turn=(0, 0, math.radians(41)))
PC.scale = (1.2, 1.2, 1.2)
CW, CD, CH = 0.27, 0.47, 0.54
FAN = 0.140


def fan(at, turn):
    """In x and y, blows along z."""
    f = thing("fan", None, at=at, turn=turn, into=PC)
    half, r = FAN / 2, FAN * 0.445
    def frame(b):
        n = 64
        outer, inner = [], []
        for z in (-0.0125, 0.0125):
            out_row, in_row = [], []
            for i in range(n):
                a = 2 * math.pi * i / n
                s, c = math.sin(a), math.cos(a)
                k = min(half / max(abs(s), abs(c), 1e-9), half * 1.30)
                out_row.append(b.verts.new((s * k, c * k, z)))
                in_row.append(b.verts.new((s * r * 1.03, c * r * 1.03, z)))
            outer.append(out_row)
            inner.append(in_row)
        for i in range(n):
            j = (i + 1) % n
            b.faces.new((outer[0][i], outer[0][j], inner[0][j], inner[0][i]))
            b.faces.new((outer[1][j], outer[1][i], inner[1][i], inner[1][j]))
            b.faces.new((outer[0][j], outer[0][i], outer[1][i], outer[1][j]))
            b.faces.new((inner[0][i], inner[0][j], inner[1][j], inner[1][i]))
    if "frame" not in MESHES:
        MESHES["frame"] = mesh_of(frame, "frame")
        def blades(b):
            for k in range(9):
                last = None
                for s in range(8):
                    q = s / 7
                    rad = 0.022 + (r * 0.90 - 0.022) * q
                    a = 2 * math.pi * k / 9 + 0.55 * q
                    wide = 0.27 + 0.10 * q
                    row = [b.verts.new((rad * math.sin(a + wide * v), rad * math.cos(a + wide * v), 0.0075 * (0.5 - (v + 1) / 2) * 1.6)) for v in (-1, -0.5, 0, 0.5, 1)]
                    if last:
                        for i in range(4):
                            b.faces.new((last[i], row[i], row[i + 1], last[i + 1]))
                    last = row
        MESHES["blades"] = mesh_of(blades, "blades", True)
    thing("frame", MESHES["frame"], "black", into=f)
    thing("blades", MESHES["blades"], "blade", into=f)
    rod(0.0205, 0.018, (0, 0, 0), "matt", into=f, bevel=0.003)
    rod(0.0125, 0.0195, (0, 0, 0), "bright", into=f)
    for k in range(4):
        a = math.pi / 4 + k * math.pi / 2
        box((0.004, r - 0.018, 0.004), (math.sin(a) * (r + 0.02) / 2, math.cos(a) * (r + 0.02) / 2, -0.0105), "black", 0.001, (0, 0, -a), f)
    return ring(r * 0.955, 0.0046, (0, 0, 0), "off", into=f, flat=2.3, name="fan ring"), ring(0.0225, 0.0022, (0, 0, 0.0065), "off", into=f, steps=48, name="hub ring")


def fans(device, places):
    n = len(places)
    for i, (at, turn) in enumerate(places):
        outer, inner = fan(at, turn)
        steps = len(outer.data.vertices) // 96
        around = np.repeat(np.arange(96) / 96, steps)
        spots = [((i + 0.5 + 0.44 * math.sin(2 * math.pi * k / 8)) / n, 0.5 - 0.48 * math.cos(2 * math.pi * k / 8)) for k in range(8)]
        Glow("fan", [outer], hats(around, 8, closed=True), spots, device=device, strength=11)
        Glow("hub", [inner], [np.ones(4000)], [((i + 0.5) / n, 0.5)], device=device, strength=11)


up, rail = math.pi / 2, CD / 2 - 0.03
fans("fans 1", [((0.0, y, CH - 0.034), (math.pi, 0, 0)) for y in (-0.148, 0.0, 0.148)] + [((0.0, CD / 2 - 0.030, CH - 0.150), (up, 0, 0))])
fans("fans 2", [((0.0, -CD / 2 + 0.026, z), (up, 0, 0)) for z in (CH - 0.118, CH - 0.266, CH - 0.414)] + [((0.0, y, 0.040), (0, 0, 0)) for y in (-0.120, 0.028, 0.176)])

# posts, plates and panes
post = 0.014
for x in (-CW / 2, CW / 2):
    for y in (-CD / 2, CD / 2):
        box((post, post, CH), (x, y, CH / 2), "black", 0.003, into=PC)
    for z in (0.006, CH - 0.006):
        box((post, CD, 0.012), (x, 0, z), "black", 0.003, into=PC)
for y in (-CD / 2, CD / 2):
    for z in (0.006, CH - 0.006):
        box((CW, post, 0.012), (0, y, z), "black", 0.003, into=PC)
box((CW, CD, 0.006), (0, 0, 0.014), "black", 0.001, into=PC)
box((CW, CD, 0.005), (0, 0, CH - 0.0025), "matt", 0.001, into=PC)
for k in range(17):
    box((CW * 0.80, 0.010, 0.004), (0, -CD * 0.42 + k * CD * 0.0525, CH + 0.001), "black", 0.001, into=PC)
box((0.004, CD, CH), (CW / 2, 0, CH / 2), "matt", 0.001, into=PC)
box((CW, 0.004, CH * 0.52), (0, CD / 2, CH * 0.26), "matt", 0.001, into=PC)
box((CW, 0.004, 0.06), (0, CD / 2, CH - 0.03), "matt", 0.001, into=PC)
pane = box((0.003, CD - 0.012, CH - 0.024), (-CW / 2 - 0.002, 0, CH / 2), "glass", 0, into=PC, name="pane")
front = box((CW - 0.012, 0.003, CH - 0.024), (0, -CD / 2 - 0.002, CH / 2), "glass", 0, into=PC, name="pane")
for x in (-0.10, 0.10):
    for y in (-0.19, 0.19):
        box((0.03, 0.05, 0.014), (x, y, -0.005), "black", 0.003, into=PC)

# inside: the board looks along -x
bx = CW / 2 - 0.028
box((0.006, 0.262, 0.330), (bx, 0.060, 0.330), "board", 0.001, into=PC)
box((0.010, 0.300, 0.40), (bx + 0.012, 0.03, 0.30), "matt", 0.002, into=PC)
box((0.030, 0.030, 0.115), (bx - 0.016, 0.160, 0.405), "grey", 0.004, into=PC)
box((0.030, 0.110, 0.028), (bx - 0.016, 0.085, 0.470), "grey", 0.004, into=PC)
for k in range(7):
    box((0.034, 0.0022, 0.115), (bx - 0.018, 0.149 + k * 0.0036, 0.405), "black", 0, into=PC)
box((0.012, 0.17, 0.034), (bx - 0.008, 0.06, 0.272), "metal", 0.003, into=PC)
box((0.012, 0.10, 0.070), (bx - 0.008, -0.01, 0.140), "grey", 0.004, into=PC)
box((0.0125, 0.16, 0.004), (bx - 0.009, 0.06, 0.281), "black", 0, into=PC)
# chips, slots and sockets, so that the light has something to play on
rng = np.random.default_rng(6)
for k in range(46):
    y, z = 0.060 + rng.uniform(-0.122, 0.122), 0.330 + rng.uniform(-0.158, 0.158)
    a, h = rng.uniform(0.003, 0.012, 2)
    box((0.004 + 0.006 * rng.random(), a, h), (bx - 0.005, y, z), ["grey", "black", "metal"][k % 3], 0.0006, into=PC)
for k in range(9):
    rod(0.0032, 0.010, (bx - 0.008, 0.118 - k * 0.0092, 0.446), "bright", (0, math.pi / 2, 0), into=PC, sides=20, bevel=0.0006)
for z in (0.183, 0.166):
    box((0.010, 0.088, 0.006), (bx - 0.007, 0.105, z), "metal", 0.001, into=PC)
for x in (-1, 1):
    box((0.062, 0.004, 0.222), (x * 0.1035, CD / 2, 0.390), "matt", 0.001, into=PC)
box((0.148, 0.004, 0.044), (0, CD / 2, 0.298), "matt", 0.001, into=PC)
# pump with a small display
rod(0.043, 0.046, (bx - 0.028, 0.070, 0.372), "black", (0, up, 0), into=PC, bevel=0.004)
rod(0.040, 0.010, (bx - 0.053, 0.070, 0.372), "metal", (0, up, 0), into=PC, bevel=0.002)
def gauge(x, y):
    dx, dy = x - 0.5, y - 0.5
    r, a = np.hypot(dx, dy) * 2, np.arctan2(dx, -dy) / math.pi
    arc = (np.abs(r - 0.82) < 0.06) & (np.abs(a) < 0.75)
    fill = arc & (a < 0.25)
    out = np.zeros((*x.shape, 3), np.float32) + 0.008
    out[arc] = (0.05, 0.05, 0.05)
    out[fill] = (0.45, 0.45, 0.45)
    digits = {"4": "101101111001001", "2": "111001111100111"}
    for n, d in enumerate("42"):
        gx, gy = (x - 0.27 - n * 0.25) / 0.21, (0.70 - y) / 0.40
        ok = (gx >= 0) & (gx < 1) & (gy >= 0) & (gy < 1)
        cell = (np.clip((gy * 5).astype(int), 0, 4) * 3 + np.clip((gx * 3).astype(int), 0, 2))
        out[ok & np.array([c == "1" for c in digits[d]])[cell]] = (0.9, 0.9, 0.9)
    out[r > 0.98] = 0
    return out
face = thing("pump display", mesh_of(lambda b: (bmesh.ops.create_circle(b, cap_ends=True, segments=64, radius=0.036))), picture_material("gauge", gauge, (128, 128), 1.0), (bx - 0.0585, 0.070, 0.372), (up, 0, -up), PC)
uv = face.data.uv_layers.new()
for loop in face.data.loops:
    c = face.data.vertices[loop.vertex_index].co
    uv.data[loop.index].uv = (c.x / 0.072 + 0.5, c.y / 0.072 + 0.5)
STATIC = [face]
for dz, dy in ((0.012, -0.012), (-0.012, -0.012)):
    tube([(bx - 0.035, 0.030, 0.372 + dz), (bx - 0.075, -0.040, 0.385 + dz), (bx - 0.085, -0.125, 0.440 + dz), (bx - 0.075, -0.165, 0.495)], 0.0072, "black", PC)
# memory: four sticks with light along their edge
for s in range(4):
    y = -0.012 - s * 0.0135
    box((0.034, 0.0062, 0.150), (bx - 0.020, y, 0.372), "bright" if s % 2 else "grey", 0.001, into=PC)
    bar, along = path_strip([(0, 0, 0.076), (0, 0, -0.076)], 0.0066, (0, 1, 0), (bx - 0.0395, y, 0.372), PC, steps=30)
    Glow("memory", [bar], hats(along, 5), [((k + 0.5) / 5, 0.5) for k in range(5)], device=f"memory {s + 1}", strength=16)
# graphics card
gz = 0.215
box((0.135, 0.300, 0.050), (bx - 0.078, 0.062, gz), "black", 0.006, into=PC)
box((0.137, 0.300, 0.004), (bx - 0.078, 0.062, gz + 0.027), "metal", 0.001, into=PC)
box((0.004, 0.130, 0.030), (bx - 0.146, 0.125, gz + 0.004), "grey", 0.002, into=PC)
for k in range(26):
    box((0.005, 0.0016, 0.030), (bx - 0.1465, 0.064 + k * 0.0050, gz + 0.004), "black", 0, into=PC)
lines, w = [], []
for k in range(3):
    o, along = path_strip([(0, 0.045 - k * 0.006, 0), (0, -0.075 - k * 0.006, 0)], 0.0042, (0, 0, 1), (bx - 0.1482, -0.002, gz + 0.012 - k * 0.0095), PC, steps=24)
    lines.append(o)
    w = hats(along, 3)
Glow("card", lines, w, [((k + 0.5) / 3, 0.5) for k in range(3)], device="card", strength=18)
# sleeved cables that hang in a bow
for k in range(10):
    z = 0.440 - k * 0.0092
    tube([(bx - 0.005, -0.082, z), (bx - 0.050, -0.105, z - 0.003), (bx - 0.040, -0.150, z - 0.004), (bx + 0.012, -0.172, z)], 0.0036, "white", PC)
for k in range(6):
    y = 0.020 + k * 0.0075
    tube([(bx - 0.150, y, gz + 0.012), (bx - 0.168, y - 0.03, gz - 0.02), (bx - 0.130, y - 0.10, gz - 0.09), (bx - 0.02, y - 0.12, gz - 0.10)], 0.0030, "black", PC)
# strips along the pane, above and below
for name, z in (("strip 1", CH - 0.0165), ("strip 2", 0.0205)):
    o, along = path_strip([(0, -CD / 2 + 0.014, 0), (0, CD / 2 - 0.014, 0)], 0.0085, (1, 0, 0.35 if z > 0.2 else -0.35), (-CW / 2 + 0.012, 0, z), PC, steps=60)
    spots = np.asarray(along) * 27 % 1  # the single LEDs shine through
    w = [h * (0.35 + 1.1 * np.exp(-((spots - 0.5) / 0.22) ** 2)) for h in hats(along, 9)]
    Glow("strip", [o], w, [((k + 0.5) / 9, 0.5) for k in range(9)], device=name, strength=30)


# ---- the name, as a sign on the wall ------------------------------------------------------------------------
def sign(text, x, z, size, color):
    c = bpy.data.curves.new(text, "FONT")
    c.body, c.align_x, c.size, c.fill_mode = text, "CENTER", size, "NONE"
    c.font = bpy.data.fonts.load(os.environ.get("SHOWCASE_FONT", "C:/Windows/Fonts/KaushanScript-Regular.ttf"))
    c.bevel_depth, c.bevel_resolution, c.space_character = 0.0040, 3, 1.06
    o = thing(text, c, None, (x, -0.052, z), (up, 0, 0))
    m = bpy.data.materials.new(text)
    t = m.node_tree
    t.nodes.clear()
    out, light = t.nodes.new("ShaderNodeOutputMaterial"), t.nodes.new("ShaderNodeEmission")
    light.inputs["Color"].default_value, light.inputs["Strength"].default_value = (*color, 1), 9
    t.links.new(light.outputs[0], out.inputs["Surface"])
    c.materials.append(m)
    return o


# ---- cameras ------------------------------------------------------------------------------------------------
def camera(at, to, wide, size, shift=(0, 0)):
    c = bpy.data.cameras.new("camera")
    c.angle, c.clip_start = math.radians(wide), 0.02
    c.shift_x, c.shift_y = shift
    o = thing("camera", c, at=at)
    o.rotation_euler = (Vector(to) - Vector(at)).to_track_quat("-Z", "Y").to_euler()
    scene.camera = o
    scene.render.resolution_x, scene.render.resolution_y = size
    return o


if VIEW == "desk":
    cam = camera((0.10, -3.02, 1.42), (0.06, 0, 1.19), 57, (1600, 900))
elif VIEW == "pc":
    cam = camera((0.18, -1.50, 1.12), (0.735, -0.46, DESK + 0.315), 39, (1080, 1080))
elif VIEW == "room":
    ceiling.hide_render = True
    for o in OPEN:
        o.visible_camera = False
    # a chair, pushed aside
    chair = thing("chair", None, at=(-0.42, -1.55, 0), turn=(0, 0, math.radians(-148)))
    for k in range(5):
        a = 2 * math.pi * k / 5
        box((0.045, 0.30, 0.028), (math.sin(a) * 0.15, math.cos(a) * 0.15, 0.075), "black", 0.008, (0, 0, -a), chair)
        ball(0.028, (math.sin(a) * 0.29, math.cos(a) * 0.29, 0.03), "black", chair)
    rod(0.026, 0.30, (0, 0, 0.22), "metal", into=chair)
    box((0.50, 0.50, 0.10), (0, 0, 0.42), "cloth", 0.04, into=chair)
    for x in (-0.23, 0.23):
        box((0.08, 0.48, 0.13), (x, 0, 0.445), "white", 0.035, into=chair)
        box((0.07, 0.10, 0.62), (x * 0.92, 0.235, 0.80), "white", 0.03, (math.radians(-9), 0, 0), chair)
        box((0.07, 0.26, 0.035), (x * 1.25, 0.02, 0.66), "black", 0.012, into=chair)
        box((0.035, 0.05, 0.24), (x * 1.25, 0.02, 0.53), "black", 0.01, into=chair)
    box((0.38, 0.09, 0.78), (0, 0.245, 0.83), "cloth", 0.04, (math.radians(-9), 0, 0), chair)
    box((0.26, 0.07, 0.13), (0, 0.235, 1.11), "white", 0.03, (math.radians(-9), 0, 0), chair)
    cam = camera((-3.55, -4.95, 3.85), (0.0, -0.92, 0.80), 36.5, (1440, 1080))

# ---- rendering ----------------------------------------------------------------------------------------------
scene.render.engine = "CYCLES"
prefs = bpy.context.preferences.addons["cycles"].preferences
prefs.compute_device_type = "OPTIX"
prefs.get_devices()
for d in prefs.devices:
    d.use = d.type == "OPTIX" and GPU in d.name
c = scene.cycles
c.device = "GPU"
c.use_adaptive_sampling, c.adaptive_threshold = True, 0.015
c.samples = 48 if MODE == "preview" else 400
c.max_bounces, c.diffuse_bounces, c.glossy_bounces, c.transmission_bounces, c.transparent_max_bounces = 10, 5, 4, 6, 12
c.caustics_reflective = c.caustics_refractive = False
c.sample_clamp_indirect = 6
c.use_denoising, c.denoiser, c.denoising_input_passes = True, "OPENIMAGEDENOISE", "RGB_ALBEDO_NORMAL"
c.denoising_use_gpu = True
scene.render.use_persistent_data = True
scene.world = bpy.data.worlds.new("dark")
scene.world.node_tree.nodes["Background"].inputs[0].default_value = (0, 0, 0, 1)
scene.view_settings.view_transform = "Raw"
s = scene.render.image_settings
s.file_format, s.color_depth, s.color_mode = "OPEN_EXR", "32", "RGB"
s.exr_codec = "ZIP"


def shoot(name):
    """Renders and keeps the picture as half floats, top row first."""
    file = os.path.join(OUT, VIEW, name)
    if os.path.exists(file + ".npy"):
        return
    scene.render.filepath = file + ".exr"
    bpy.ops.render.render(write_still=True)
    img = bpy.data.images.load(file + ".exr")
    img.colorspace_settings.name = "Non-Color"
    px = np.empty(img.size[0] * img.size[1] * img.channels, np.float32)
    img.pixels.foreach_get(px)
    np.save(file + ".npy", px.reshape(img.size[1], img.size[0], -1)[::-1, :, :3].astype(np.float16))
    bpy.data.images.remove(img)
    os.remove(file + ".exr")


def light(colors):
    """`colors`: number of a light to its colour. All others are dark."""
    for g in GLOWS:
        g.show({n - g.first: c for n, c in colors.items() if g.first <= n < g.first + g.count})


PINK, CYAN = (1.0, 0.03, 0.30), (0.02, 0.62, 1.0)
words = [sign("Vice", -0.27, 1.55, 0.30, PINK), sign("Lights", 0.24, 1.55, 0.30, CYAN)]

os.makedirs(os.path.join(OUT, VIEW), exist_ok=True)
corners = [(-SW / 2, SH / 2), (SW / 2, SH / 2), (SW / 2, -SH / 2), (-SW / 2, -SH / 2)]
bpy.context.view_layer.update()
from bpy_extras.object_utils import world_to_camera_view
rx, ry = scene.render.resolution_x, scene.render.resolution_y
quad = [world_to_camera_view(scene, cam, Vector((SCREEN[0] + x, SCREEN[1], SCREEN[2] + z))) for x, z in corners]
with open(os.path.join(OUT, VIEW, "lights.json"), "w") as f:
    json.dump({"size": [rx, ry], "screen": [[q.x * rx, (1 - q.y) * ry] for q in quad], "grid": [SX, SY], "lights": LIGHTS}, f)
print("LIGHTS", len(LIGHTS))

if MODE == "preview":
    # everything at once, in colours that show the shapes
    looks = {"sky": (0.5, 0.05, 1.0), "left": (1.0, 0.03, 0.35), "right": (0.0, 0.7, 1.0), "floor": (1.0, 0.25, 0.02)}
    def color(l):
        if l["kind"] in looks:
            return looks[l["kind"]]
        if l["kind"] == "screen":
            return (1.0, 0.35 + 0.3 * l["y"], 0.5 - 0.3 * l["y"])
        h = (0.92 - 0.42 * l["x"]) * 6
        return tuple(max(0.0, min(1.0, v)) ** 2.2 for v in (abs(h - 3) - 1, 2 - abs(h - 2), 2 - abs(h - 4)))
    light({n: color(l) for n, l in enumerate(LIGHTS)})
    c.adaptive_threshold = 0.05
    shoot("preview")
else:
    light({})
    if PART == 0:
        # what always shows: a little light from the window, the pump's display; and the two words
        for o in words:
            o.hide_render = True
        window = bpy.data.lights.new("window", "AREA")
        window.energy, window.size, window.color = 6, 1.6, (0.45, 0.55, 1.0)
        w = thing("window", window, at=(-0.6, -3.3, 1.9), turn=(math.radians(68), 0, math.radians(-12)))
        shoot("still")
        w.hide_render = True
        shown = face.data.materials[0]
        face.data.materials[0] = M["dark"]
        for o, name in zip(words, ("word1", "word2")):
            o.hide_render = False
            shoot(name)
            o.hide_render = True
        # where the screen can be seen
        light({n: (1 / 3, 1 / 3, 1 / 3) for n, l in enumerate(LIGHTS) if l["kind"] == "screen"})
        for way in ("diffuse", "glossy", "transmission", "volume_scatter", "shadow"):
            setattr(screen, f"visible_{way}", False)
        c.samples, c.use_denoising = 64, False
        shoot("mask")
        c.samples, c.use_denoising = 400, True
        for way in ("diffuse", "glossy", "transmission", "volume_scatter", "shadow"):
            setattr(screen, f"visible_{way}", True)
    face.data.materials[0] = M["dark"]
    for o in words:
        o.hide_render = True
    screen.visible_camera = False
    for n in range(0, len(LIGHTS), 3):
        if n // 3 % PARTS == PART:
            light({n + k: tuple(float(k == i) for i in range(3)) for k in range(3) if n + k < len(LIGHTS)})
            shoot(f"{n:03d}")
print("DONE")
