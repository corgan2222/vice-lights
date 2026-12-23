"""What the screen shows in the pictures of docs/media: short scenes of an own small world by the sea. Nothing in
them comes from the game.

blender -b --factory-startup -P game.py -- <out folder> <scene> [frame]
"""
import math
import os
import random
import sys

import bmesh
import bpy
import numpy as np
from mathutils import Vector

args = sys.argv[sys.argv.index("--") + 1:]
OUT, NAME = args[0], args[1]
ONLY = int(args[2]) if len(args) > 2 else None
GPU = os.environ.get("SHOWCASE_GPU", "RTX 2080")
FPS = 20
#        frames, speed of the car in m/s
CLIPS = {"sunset": (80, 24), "music": (80, 15), "police": (80, 30), "blast": (44, 18), "low": (60, 0), "storm": (80, 21), "water": (80, 0), "fire": (80, 0), "shots": (80, 0)}
# when it is fired in "shots": three by themselves, then a burst; film.py and the demo page have the same
FIRED = [6, 20, 34, *range(48, 66, 2)]
FRAMES, SPEED = CLIPS[NAME]

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.fps = FPS
scene.frame_start, scene.frame_end = 0, FRAMES - 1
rnd = random.Random(4)
#      haze: colour, how thick
HAZE = {"sunset": ((1.0, 0.36, 0.22), 0.0042), "music": ((0.10, 0.02, 0.16), 0.006), "police": ((0.05, 0.02, 0.10), 0.007), "blast": ((0.05, 0.02, 0.10), 0.007),
        "low": ((0.05, 0.02, 0.06), 0.012), "storm": ((0.035, 0.05, 0.085), 0.016), "fire": ((0.09, 0.025, 0.02), 0.014), "shots": ((0.03, 0.035, 0.06), 0.010), "water": ((0.0, 0.16, 0.30), 0.085)}[NAME]


# ---- materials ----------------------------------------------------------------------------------------------
def haze(m):
    """Far things fade into the air."""
    t = m.node_tree
    out = next(n for n in t.nodes if n.type == "OUTPUT_MATERIAL")
    surface = out.inputs["Surface"].links[0].from_socket
    dist, power, blend, air = (t.nodes.new(n) for n in ("ShaderNodeCameraData", "ShaderNodeMath", "ShaderNodeMixShader", "ShaderNodeEmission"))
    power.operation = "POWER"
    power.inputs[0].default_value = math.exp(-HAZE[1])
    t.links.new(dist.outputs["View Distance"], power.inputs[1])
    air.inputs["Color"].default_value = (*HAZE[0], 1)
    t.links.new(power.outputs[0], blend.inputs["Fac"])
    t.links.new(air.outputs[0], blend.inputs[1])
    t.links.new(surface, blend.inputs[2])
    t.links.new(blend.outputs[0], out.inputs["Surface"])
    return m


def paint(name, color, rough=0.5, metal=0.0, coat=0.0, bump=None):
    m = bpy.data.materials.new(name)
    t = m.node_tree
    p = t.nodes["Principled BSDF"]
    p.inputs["Base Color"].default_value = (*color, 1)
    p.inputs["Roughness"].default_value, p.inputs["Metallic"].default_value, p.inputs["Coat Weight"].default_value = rough, metal, coat
    if bump:
        noise, node, coord = (t.nodes.new(n) for n in ("ShaderNodeTexNoise", "ShaderNodeBump", "ShaderNodeTexCoord"))
        noise.inputs["Scale"].default_value, noise.inputs["Detail"].default_value = bump[0], 5
        node.inputs["Strength"].default_value, node.inputs["Distance"].default_value = bump[1], bump[2]
        t.links.new(coord.outputs["Object"], noise.inputs["Vector"])
        t.links.new(noise.outputs["Fac"], node.inputs["Height"])
        t.links.new(node.outputs["Normal"], p.inputs["Normal"])
    return haze(m)


def light(name, color, strength):
    m = bpy.data.materials.new(name)
    t = m.node_tree
    t.nodes.clear()
    out, e = t.nodes.new("ShaderNodeOutputMaterial"), t.nodes.new("ShaderNodeEmission")
    e.inputs["Color"].default_value, e.inputs["Strength"].default_value = (*color, 1), strength
    t.links.new(e.outputs[0], out.inputs["Surface"])
    return m


def windows(name, base, tint, share, strength):
    """A wall with windows, some of them lit."""
    n, m_ = 16, 32
    img = bpy.data.images.new(name, n * 8, m_ * 8, float_buffer=True)
    px = np.zeros((m_ * 8, n * 8, 4), np.float32)
    px[..., 3] = 1
    r = np.random.default_rng(sum(map(ord, name)))
    for i in range(n):
        for j in range(m_):
            if r.random() < share:
                px[j * 8 + 2:j * 8 + 7, i * 8 + 1:i * 8 + 7, :3] = np.array(tint[r.integers(len(tint))]) * r.uniform(0.3, 1.0)
    img.pixels.foreach_set(px.ravel())
    m = bpy.data.materials.new(name)
    t = m.node_tree
    p = t.nodes["Principled BSDF"]
    p.inputs["Base Color"].default_value, p.inputs["Roughness"].default_value = (*base, 1), 0.5
    tex = t.nodes.new("ShaderNodeTexImage")
    tex.image, tex.interpolation = img, "Closest"
    t.links.new(tex.outputs["Color"], p.inputs["Emission Color"])
    p.inputs["Emission Strength"].default_value = strength
    return haze(m)


NIGHT = NAME not in ("sunset", "water")
WET = NAME == "storm"
ASPHALT = paint("asphalt", (0.035, 0.035, 0.042), 0.12 if WET else 0.32 if NIGHT else 0.55, bump=(9, 0.25 if WET else 0.12, 0.02))
LINE, CURB = paint("line", (0.8, 0.78, 0.7), 0.6), paint("curb", (0.32, 0.29, 0.30), 0.7)
SAND, GRASS = paint("sand", (0.55, 0.40, 0.27), 0.9, bump=(3, 0.4, 0.05)), paint("grass", (0.05, 0.12, 0.05), 0.9)
SEA = paint("sea", (0.01, 0.07, 0.12), 0.10, bump=(0.35, 1.0, 0.9))
TRUNK, LEAF = paint("trunk", (0.16, 0.10, 0.07), 0.8), paint("leaf", (0.03, 0.10, 0.035), 0.55)
BLACK, RUBBER, CHROME, GLASS = paint("black", (0.012, 0.012, 0.014), 0.35), paint("rubber", (0.015, 0.015, 0.016), 0.8), paint("chrome", (0.7, 0.7, 0.72), 0.15, 1.0), paint("glass", (0.01, 0.012, 0.018), 0.05, 0, 1)
BODY, WHITE = paint("body", (0.75, 0.02, 0.17), 0.25, 0.25, 1.0), paint("white", (0.75, 0.76, 0.80), 0.3, 0, 1.0)
TAIL, HEAD = light("tail", (1.0, 0.02, 0.03), 14 if NIGHT else 6), light("head", (1.0, 0.92, 0.78), 60 if NIGHT else 10)
WALLS = [windows(f"wall{i}", c, [(1.0, 0.72, 0.36), (1.0, 0.86, 0.62), (0.5, 0.75, 1.0)], 0.34 if NIGHT else 0.05, 2.2) for i, c in enumerate([(0.10, 0.08, 0.13), (0.14, 0.09, 0.12), (0.07, 0.09, 0.13)])]


# ---- shapes -------------------------------------------------------------------------------------------------
def thing(name, data, at=(0, 0, 0), turn=(0, 0, 0), into=None, mats=()):
    o = bpy.data.objects.new(name, data)
    scene.collection.objects.link(o)
    o.location, o.rotation_euler, o.parent = at, turn, into
    if data is not None and hasattr(data, "materials") and not data.materials:
        for m in mats if isinstance(mats, (list, tuple)) else [mats]:
            data.materials.append(m)
    return o


def mesh(build, name="m", smooth=False):
    b = bmesh.new()
    build(b)
    m = bpy.data.meshes.new(name)
    b.to_mesh(m)
    b.free()
    if smooth:
        m.polygons.foreach_set("use_smooth", [True] * len(m.polygons))
    return m


def box(size, at, mat, into=None, bevel=0.0, turn=(0, 0, 0)):
    def build(b):
        bmesh.ops.create_cube(b, size=1)
        bmesh.ops.scale(b, vec=size, verts=b.verts)
        if bevel:
            bmesh.ops.bevel(b, geom=b.edges[:], offset=bevel, segments=2, affect="EDGES", profile=0.5)
    return thing("box", mesh(build), at, turn, into, mat)


def rod(radius, length, at, mat, turn=(0, 0, 0), into=None, sides=28):
    def build(b):
        bmesh.ops.create_cone(b, cap_ends=True, segments=sides, radius1=radius, radius2=radius, depth=length)
    return thing("rod", mesh(build), at, turn, into, mat)


def wall_box(size, at, mat, into):
    """A house: its windows keep their size, whatever its own."""
    o = box(size, at, mat, into)
    uv = o.data.uv_layers.new()
    for p in o.data.polygons:
        for i in p.loop_indices:
            c = o.data.vertices[o.data.loops[i].vertex_index].co + Vector(at)
            across = c.y if abs(p.normal.x) > 0.5 else c.x
            uv.data[i].uv = (0.001, 0.001) if abs(p.normal.z) > 0.5 else (across / 40, c.z / 100)
    return o


PALM = None
def palm(at, high, into, lean=0.0, turn=0.0):
    global PALM
    if PALM is None:
        def build(b):
            last = None
            for s in range(9):
                q = s / 8
                c = Vector((0.10 * q * q, 0, q))
                r = 0.022 - 0.010 * q + (0.008 if s == 0 else 0)
                row = [b.verts.new(c + Vector((math.cos(a) * r, math.sin(a) * r, 0))) for a in (2 * math.pi * k / 8 for k in range(8))]
                if last:
                    for k in range(8):
                        b.faces.new((last[k], last[(k + 1) % 8], row[(k + 1) % 8], row[k]))
                last = row
        trunk = mesh(build, "trunk", True)
        def leaves(b):
            for k in range(15):
                a, up = 2 * math.pi * k / 15 + 0.2 * (k % 3), 0.05 + 0.16 * (k % 4) / 3
                out, side = Vector((math.cos(a), math.sin(a), 0)), Vector((-math.sin(a), math.cos(a), 0))
                def spine(q):
                    return Vector((0.10, 0, 1)) + out * (0.40 * math.sin(q * 1.35)) + Vector((0, 0, up * math.sin(q * 2.6) - 0.24 * q * q))
                for s in range(16):
                    q = 0.10 + 0.9 * s / 16
                    p, n = spine(q), spine(q + 0.05)
                    long = 0.125 * math.sin(math.pi * min(1.0, 0.18 + q * 0.82)) + 0.012
                    for way in (-1, 1):
                        tip = n + side * way * long + Vector((0, 0, -long * 0.55)) + (n - p) * 1.1
                        b.faces.new([b.verts.new(v) for v in (p, n, tip)])
        PALM = trunk, mesh(leaves, "leaves")
        PALM[0].materials.append(TRUNK)
        PALM[1].materials.append(LEAF)
    root = thing("palm", None, at, (lean, 0, turn), into)
    root.scale = (high,) * 3
    thing("trunk", PALM[0], into=root)
    thing("leaves", PALM[1], into=root)
    return root


def vehicle(at, police=False, into=None, turn=0.0):
    """Drives along +y."""
    car = thing("car", None, at, (0, 0, turn), into)
    if police:
        rows = [(-2.35, 0.84, 0.42, 0.86, 0.76, 0.92), (-2.1, 0.92, 0.28, 0.92, 0.80, 1.00), (-1.35, 0.94, 0.24, 0.94, 0.78, 1.03), (-0.75, 0.95, 0.24, 0.94, 0.62, 1.42),
                (0.25, 0.95, 0.24, 0.92, 0.62, 1.43), (0.95, 0.94, 0.24, 0.90, 0.74, 0.98), (1.9, 0.92, 0.26, 0.80, 0.80, 0.86), (2.35, 0.84, 0.36, 0.66, 0.74, 0.70)]
        cabin, body = (2, 5), WHITE
    else:
        rows = [(-2.20, 0.86, 0.40, 0.80, 0.84, 0.90), (-2.0, 0.97, 0.28, 0.84, 0.86, 0.93), (-1.25, 1.01, 0.20, 0.86, 0.78, 0.97), (-0.55, 1.00, 0.18, 0.83, 0.62, 1.17),
                (0.15, 0.99, 0.18, 0.80, 0.60, 1.16), (0.95, 0.98, 0.18, 0.74, 0.74, 0.79), (1.75, 0.95, 0.20, 0.60, 0.80, 0.64), (2.25, 0.86, 0.26, 0.44, 0.74, 0.47)]
        cabin, body = (2, 5), BODY
    def build(b):
        rings = []
        for y, w, low, belt, top, high in rows:
            half = [(w * 0.93, low), (w, low + (belt - low) * 0.45), (w * 0.97, belt), (top, high)]
            rings.append([b.verts.new((x, y, z)) for x, z in half] + [b.verts.new((-x, y, z)) for x, z in reversed(half)])
        for i, (a, c) in enumerate(zip(rings, rings[1:])):
            for k in range(7):
                f = b.faces.new((a[k], c[k], c[k + 1], a[k + 1]))
                glassy = cabin[0] <= i < cabin[1] and k in (2, 4) or i in (cabin[0], cabin[1] - 1) and k == 3
                f.material_index = 1 if glassy else 0
            b.faces.new((a[7], c[7], c[0], a[0])).material_index = 2
        b.faces.new(rings[0])
        b.faces.new(list(reversed(rings[-1])))
        bmesh.ops.recalc_face_normals(b, faces=b.faces)
    shell = thing("shell", mesh(build, "shell"), into=car, mats=[body, GLASS, BLACK])
    bevel = shell.modifiers.new("soft", "BEVEL")
    bevel.width, bevel.segments, bevel.limit_method, bevel.angle_limit = 0.035, 3, "ANGLE", 0.3
    for x in (-0.86, 0.86):
        for y in (-1.38, 1.42):
            rod(0.335, 0.26, (x, y, 0.335), RUBBER, (0, math.pi / 2, 0), car)
            rod(0.22, 0.27, (x, y, 0.335), CHROME, (0, math.pi / 2, 0), car, 10)
    if police:
        for x in (-0.62, 0.62):
            box((0.26, 0.04, 0.12), (x, -2.36, 0.76), TAIL, car)
            box((0.34, 0.06, 0.12), (x * 0.96, 2.34, 0.60), HEAD, car, 0.01)
        for x in (-0.965, 0.965):
            box((0.012, 1.7, 0.50), (x, -0.15, 0.64), BLACK, car)
        box((1.5, 0.08, 0.26), (0, 2.42, 0.44), BLACK, car, 0.02)
        box((1.16, 0.26, 0.05), (0, -0.25, 1.45), BLACK, car, 0.01)
        left = box((0.60, 0.30, 0.20), (-0.33, -0.25, 1.57), light("red", (1, 0.01, 0.01), 1), car, 0.02)
        right = box((0.60, 0.30, 0.20), (0.33, -0.25, 1.57), light("blue", (0.01, 0.06, 1), 1), car, 0.02)
        lamps = []
        for x, c in ((-0.3, (1, 0.02, 0.02)), (0.3, (0.03, 0.10, 1))):
            l = bpy.data.lights.new("flash", "POINT")
            l.color, l.shadow_soft_size = c, 0.2
            thing("flash", l, (x, -0.25, 1.95), into=car)
            lamps.append(l)
        return car, (left, right), lamps
    box((1.72, 0.03, 0.10), (0, -2.215, 0.74), BLACK, car)
    box((1.62, 0.04, 0.055), (0, -2.225, 0.745), TAIL, car)
    box((1.50, 0.10, 0.20), (0, -2.14, 0.42), BLACK, car, 0.02)
    box((0.50, 0.02, 0.13), (0, -2.225, 0.55), WHITE, car)
    for x in (-0.5, -0.36, 0.36, 0.5):
        rod(0.05, 0.12, (x, -2.24, 0.36), CHROME, (math.pi / 2, 0, 0), car, 16)
    box((1.74, 0.30, 0.035), (0, -2.02, 1.13), BODY, car, 0.012)
    for x in (-0.72, 0.72):
        box((0.04, 0.20, 0.22), (x, -2.0, 1.02), BODY, car)
        box((0.36, 0.05, 0.07), (x * 0.85, 2.23, 0.42), HEAD, car, 0.01, (0, 0, 0))
    for k in range(5):
        box((1.18, 0.07, 0.02), (0, -1.86 + k * 0.13, 0.965 + k * 0.012), BLACK, car, 0, (0.12, 0, 0))
    return car, None, None


def beams(car, power):
    for x in (-0.62, 0.62):
        l = bpy.data.lights.new("beam", "SPOT")
        l.energy, l.color, l.spot_size, l.spot_blend, l.shadow_soft_size = power, (1.0, 0.92, 0.80), math.radians(52), 0.6, 0.08
        thing("beam", l, (x, 2.4, 0.62), (math.radians(84), 0, 0), car)


def glow(at, color, power, into=None, size=0.3):
    l = bpy.data.lights.new("glow", "POINT")
    l.color, l.energy, l.shadow_soft_size = color, power, size
    return thing("glow", l, at, into=into)


def maths(t):
    """Arithmetic in a material: do("ADD", a, b), with numbers or what other nodes give."""
    def do(kind, *values):
        n = t.nodes.new("ShaderNodeMath")
        n.operation = kind
        for i, v in enumerate(values):
            if isinstance(v, (int, float)):
                n.inputs[i].default_value = v
            else:
                t.links.new(v, n.inputs[i])
        return n.outputs[0]
    return do


def shades(ramp, stops):
    """Four colours from low to high."""
    for q in (0.25, 0.5):
        ramp.color_ramp.elements.new(q)
    for el, (q, c) in zip(ramp.color_ramp.elements, stops):
        el.position, el.color = q, (*c, 1)


def key(target, path, values):
    """`values`: frame to value, in straight lines."""
    for f, v in values:
        setattr(target, path, v)
        target.keyframe_insert(path, frame=f)
    data = getattr(target, "animation_data", None)
    if data and data.action:
        for layer in data.action.layers:
            for strip in layer.strips:
                for bag in strip.channelbags:
                    for curve in bag.fcurves:
                        for k in curve.keyframe_points:
                            k.interpolation = "LINEAR"


def sky(stops, strength=1.0, stars=0.0):
    """`stops`: how high above the horizon (-1 to 1) to a colour."""
    scene.world = w = bpy.data.worlds.new("sky")
    t = w.node_tree
    back = t.nodes["Background"]
    coord, split, ramp, fit = (t.nodes.new(n) for n in ("ShaderNodeTexCoord", "ShaderNodeSeparateXYZ", "ShaderNodeValToRGB", "ShaderNodeMapRange"))
    fit.inputs["From Min"].default_value = -1
    t.links.new(coord.outputs["Generated"], split.inputs[0])
    t.links.new(split.outputs["Z"], fit.inputs["Value"])
    t.links.new(fit.outputs["Result"], ramp.inputs["Fac"])
    while len(ramp.color_ramp.elements) < len(stops):
        ramp.color_ramp.elements.new(0.5)
    for e, (h, c) in zip(ramp.color_ramp.elements, stops):
        e.position, e.color = (h + 1) / 2, (*c, 1)
    t.links.new(ramp.outputs["Color"], back.inputs["Color"])
    back.inputs["Strength"].default_value = strength


WORLD = thing("world", None)  # what passes by
if SPEED:
    key(WORLD, "location", [(-1, (0, SPEED / FPS, 0)), (FRAMES, (0, -SPEED / FPS * FRAMES, 0))])


def road(houses, side=True, trees=12.0, coast=True):
    far = 520
    box((11, far, 0.1), (0, far / 2 - 60, -0.05), ASPHALT, WORLD)
    for k in range(int(far / 8)):
        box((0.16, 3.4, 0.012), (0, -60 + k * 8, 0.005), LINE, WORLD)
    for x in (-5.1, 5.1):
        box((0.12, far, 0.012), (x, far / 2 - 60, 0.005), LINE, WORLD)
    for x in (-7.2, 7.2):
        box((3.2, far, 0.18), (x, far / 2 - 60, 0.05), CURB, WORLD, 0.02)
    for k in range(int(far / trees)):
        y = -48 + k * trees
        palm((-7.4, y, 0.1), rnd.uniform(6.6, 9.0), WORLD, rnd.uniform(-0.05, 0.05), rnd.uniform(0, 6.3))
        palm((7.4, y + trees / 2, 0.1), rnd.uniform(6.6, 9.0), WORLD, rnd.uniform(-0.05, 0.05), rnd.uniform(0, 6.3))
    if coast:
        box((9, far, 0.1), (-13.2, far / 2 - 60, -0.12), SAND, WORLD)
        box((900, 1400, 0.1), (-480, 500, -0.35), SEA)
    else:
        box((60, far, 0.1), (-38, far / 2 - 60, -0.06), GRASS, WORLD)
    box((60, far, 0.1), (38, far / 2 - 60, -0.06), GRASS if not NIGHT else CURB, WORLD)
    if houses:
        houses()


def far_city(xs, y=430, low=20, high=95, move=False):
    for x in xs:
        w, h = rnd.uniform(14, 26), rnd.uniform(low, high)
        wall_box((w, 14, h), (x, y + rnd.uniform(-40, 40), h / 2 - 1), WALLS[rnd.randrange(3)], WORLD if move else None)


NEON = [light(f"neon{i}", c, 9) for i, c in enumerate([(1.0, 0.02, 0.32), (0.0, 0.62, 1.0), (0.55, 0.05, 1.0), (1.0, 0.25, 0.02), (0.0, 1.0, 0.55)])]
def hotels():
    """Small houses by the beach road with neon on every edge."""
    pastel = [paint(f"pastel{i}", c, 0.7) for i, c in enumerate([(0.42, 0.20, 0.26), (0.16, 0.34, 0.36), (0.40, 0.32, 0.20), (0.28, 0.20, 0.40)])]
    pane = light("pane", (1.0, 0.62, 0.30), 1.6)
    names = ["CORAL", "LA PALMA", "MIRADOR", "THE TIDE", "ROSITA", "MAREA"]
    y, k = -40, 0
    while y < 300:
        for x in (-1, 1):
            wide, high, tone = rnd.uniform(13, 17), rnd.uniform(9, 16), NEON[(k * 2 + (x > 0)) % 5]
            root = thing("hotel", None, (x * 16.5, y + (6 if x > 0 else 0), 0), into=WORLD)
            box((12, wide, high), (0, 0, high / 2), pastel[(k + (x > 0)) % 4], root, 0.5)
            box((3.2, 2.6, high + 3), (-x * 5.2, 0, (high + 3) / 2), pastel[(k + 1) % 4], root, 0.4)
            for z in range(3, int(high) - 1, 3):
                for w in (-1, 1):
                    for u in (0.24, 0.40):
                        box((0.1, 1.5, 1.4), (-x * 6.02, w * wide * u, z), pane if rnd.random() < 0.6 else GLASS, root)
                box((0.12, wide * 0.99, 0.10), (-x * 6.12, 0, z + 1.35), tone, root)
            box((0.12, wide * 0.99, 0.16), (-x * 6.12, 0, high - 0.4), NEON[(k + 1) % 5], root)
            for w in (-1.25, 1.25):
                box((0.14, 0.14, high + 2), (-x * 6.86, w, (high + 2) / 2 + 0.6), NEON[(k + 2 + (x > 0)) % 5], root)
            c = bpy.data.curves.new("name", "FONT")
            c.body, c.size, c.align_x, c.extrude = names[(k * 2 + (x > 0)) % 6], 1.5, "CENTER", 0.05
            c.font = bpy.data.fonts.load("C:/Windows/Fonts/bahnschrift.ttf")
            c.materials.append(NEON[(k + 3) % 5])
            thing("name", c, (-x * 6.95, 0, high + 1.1), (math.pi / 2, 0, -x * math.pi / 2), root)
            glow((-x * 9.0, 0, 4.0), [(1.0, 0.06, 0.35), (0.05, 0.6, 1.0), (0.55, 0.1, 1.0), (1.0, 0.3, 0.05), (0.05, 1.0, 0.55)][(k * 2 + (x > 0)) % 5], 260, root, 1.0)
        y, k = y + 18, k + 1


def lanterns(color=(1.0, 0.62, 0.30), power=700, step=24, reach=210):
    lamp = light("lantern", color, 40)
    for k in range(int(reach / step)):
        for x in (-1, 1):
            y = -24 + k * step + (step / 2 if x > 0 else 0)
            rod(0.07, 6.4, (x * 6.2, y, 3.2), BLACK, into=WORLD, sides=10)
            box((1.7, 0.10, 0.08), (x * 5.4, y, 6.4), BLACK, WORLD)
            box((0.7, 0.22, 0.06), (x * 4.8, y, 6.34), lamp, WORLD)
            glow((x * 4.8, y, 6.0), color, power, WORLD, 0.2)


def camera(at, to, wide=50):
    c = bpy.data.cameras.new("camera")
    c.angle = math.radians(wide)
    o = thing("camera", c, at)
    aim = thing("aim", None, to)
    track = o.constraints.new("TRACK_TO")
    track.target, track.track_axis, track.up_axis = aim, "TRACK_NEGATIVE_Z", "UP_Y"
    scene.camera = o
    return o, aim


def flashing(marks, lamps, power=900, hz=2.0, shift=0.0):
    """Police lights: left and right take turns."""
    for f in range(-1, FRAMES + 1):
        left = ((f / FPS * hz) + shift) % 1.0 < 0.5
        for o, l, on in zip(marks, lamps, (left, not left)):
            e = o.data.materials[0].node_tree.nodes["Emission"].inputs["Strength"]
            e.default_value = 60 if on else 0.6
            e.keyframe_insert("default_value", frame=f)
            l.energy = power if on else 0
            l.keyframe_insert("energy", frame=f)


# ---- the scenes ---------------------------------------------------------------------------------------------
exposure = 0.0
if NAME == "sunset":
    sky([(-0.1, (0.9, 0.22, 0.12)), (0.0, (1.0, 0.36, 0.10)), (0.09, (1.0, 0.17, 0.16)), (0.22, (0.75, 0.09, 0.34)), (0.5, (0.18, 0.06, 0.42))], 1.0)
    road(lambda: far_city([-60, -84, -112, -140, 30, 52, 76, 100, 128], 420, 18, 80))
    thing("sun", mesh(lambda b: bmesh.ops.create_circle(b, cap_ends=True, segments=96, radius=44)), (-82, 700, 46), (math.pi / 2, 0, 0), mats=light("sun", (1.0, 0.62, 0.20), 9))
    s = bpy.data.lights.new("sun", "SUN")
    s.energy, s.color, s.angle = 3.2, (1.0, 0.42, 0.18), 0.05
    thing("sun light", s, turn=(math.radians(-83), 0, math.radians(8)))
    car, _, _ = vehicle((1.9, 0, 0))
    cam, aim = camera((0.7, -7.6, 1.75), (0.55, 12, 1.65), 58)
    key(cam, "location", [(0, (0.4, -7.7, 1.62)), (FRAMES, (1.3, -7.3, 1.85))])
    exposure = -0.25
elif NAME == "music":
    sky([(-0.1, (0.02, 0.01, 0.05)), (0.05, (0.13, 0.03, 0.20)), (0.3, (0.03, 0.02, 0.10)), (0.8, (0.01, 0.01, 0.04))], 1.0)
    road(hotels, trees=18, coast=False)
    far_city([-30, -8, 14, 36], 420, 40, 110)
    car, _, _ = vehicle((1.6, 0, 0))
    beams(car, 900)
    glow((1.6, 0, 0.12), (1.0, 0.05, 0.5), 60, car, 0.5)
    cam, aim = camera((0.6, -7.0, 1.7), (0.5, 12, 2.4), 60)
    exposure = 0.35
elif NAME in ("police", "blast"):
    sky([(-0.1, (0.02, 0.01, 0.05)), (0.05, (0.09, 0.03, 0.15)), (0.3, (0.02, 0.02, 0.08)), (0.8, (0.01, 0.01, 0.03))], 1.0)
    def street():
        for x in (-1, 1):
            y = -50
            while y < 330:
                w, h = rnd.uniform(12, 20), rnd.uniform(14, 44)
                wall_box((14, w, h), (x * 18, y, h / 2), WALLS[rnd.randrange(3)], WORLD)
                if rnd.random() < 0.7:
                    box((0.2, w * 0.7, 0.2), (x * 10.9, y, rnd.uniform(4, 8)), NEON[rnd.randrange(5)], WORLD)
                y += w + 1.5
    road(street, trees=24, coast=False)
    lanterns(power=520)
    far_city([-40, -16, 8, 32], 430, 50, 120)
    if NAME == "police":
        car, _, _ = vehicle((0.4, 0, 0))
        beams(car, 900)
        key(car, "location", [(0, (-0.7, 0.2, 0)), (26, (0.9, 0.5, 0)), (54, (-0.5, 0.0, 0)), (FRAMES, (-0.7, 0.2, 0))])
        key(car, "rotation_euler", [(0, (0, 0, -0.07)), (20, (0, 0, -0.04)), (32, (0, 0, 0.07)), (48, (0, 0, 0.05)), (62, (0, 0, -0.05)), (FRAMES, (0, 0, -0.07))])
        for k, (x, y, shift) in enumerate([(-2.5, -6.9, 0.0), (2.7, -7.6, 0.5), (0.5, -13.5, 0.25)]):
            cop, marks, lamps = vehicle((x, y, 0), True)
            beams(cop, 260)
            flashing(marks, lamps, shift=shift)
            key(cop, "location", [(0, (x, y, 0)), (FRAMES // 2, (x + (0.8 if k % 2 else -0.5), y + 1.6, 0)), (FRAMES, (x, y, 0))])
        cam, aim = camera((-3.1, 8.4, 1.25), (0.3, -4.5, 1.0), 52)
        key(cam, "location", [(0, (-3.3, 8.2, 1.15)), (FRAMES, (-2.6, 8.6, 1.45))])
        exposure = 0.4
    else:
        car, _, _ = vehicle((1.4, 0, 0))
        beams(car, 900)
        cam, aim = camera((0.5, -7.4, 1.7), (0.3, 12, 1.9), 58)
        # a van further on blows up: balls of fire that grow and rise
        root = thing("blast", None, (-2.2, 17, 0.6))
        box((2.0, 4.6, 2.0), (0, 0, 0.7), BLACK, root, 0.1)
        fire = bpy.data.materials.new("fire")
        t = fire.node_tree
        t.nodes.clear()
        out, e, noise, ramp, coord = (t.nodes.new(n) for n in ("ShaderNodeOutputMaterial", "ShaderNodeEmission", "ShaderNodeTexNoise", "ShaderNodeValToRGB", "ShaderNodeTexCoord"))
        noise.inputs["Scale"].default_value, noise.inputs["Detail"].default_value = 1.6, 8
        for el, (p, c) in zip([*ramp.color_ramp.elements, ramp.color_ramp.elements.new(0.5)], [(0.38, (0.02, 0.002, 0.0)), (0.70, (1.0, 0.60, 0.16)), (0.53, (1.0, 0.10, 0.006))]):
            el.position, el.color = p, (*c, 1)
        t.links.new(coord.outputs["Object"], noise.inputs["Vector"])
        t.links.new(noise.outputs["Fac"], ramp.inputs["Fac"])
        t.links.new(ramp.outputs["Color"], e.inputs["Color"])
        t.links.new(e.outputs[0], out.inputs["Surface"])
        START = 8
        for f, v in [(START, 22), (START + 8, 5), (FRAMES, 0.9)]:
            e.inputs["Strength"].default_value = v
            e.inputs["Strength"].keyframe_insert("default_value", frame=f)
        lumps = bpy.data.textures.new("lumps", "CLOUDS")
        lumps.noise_scale = 0.55
        for k in range(17):
            a, r = 2.4 * k, 0.5 + 0.13 * k
            o = thing("ball", mesh(lambda b: bmesh.ops.create_icosphere(b, subdivisions=4, radius=1), "ball", True), into=root, mats=fire)
            d = o.modifiers.new("lumps", "DISPLACE")
            d.texture, d.strength = lumps, 0.8
            end = Vector((math.cos(a) * r * 1.3, math.sin(a) * r, 0.9 + (k * 0.37) % 3.4))
            size = 1.0 + (k * 0.618) % 1.0
            key(o, "scale", [(START - 1, (0.001,) * 3), (START + 2, (size * 0.8,) * 3), (START + 8, (size * 1.55,) * 3), (FRAMES, (size * 2.0,) * 3)])
            key(o, "location", [(START, (0, 0, 0.5)), (START + 4, tuple(end * 0.75)), (START + 10, tuple(end * 1.15)), (FRAMES, tuple(end * 1.3 + Vector((0, 0, 1.8))))])
        for k in range(36):
            a, up = rnd.uniform(0, 6.28), rnd.uniform(3, 9)
            o = box((0.10, 0.10, 0.10), (0, 0, 0), light("spark", (1.0, 0.45, 0.08), 30), root)
            far = rnd.uniform(3, 9)
            key(o, "location", [(START, (0, 0, 0.6)), (START + 8, (math.cos(a) * far * 0.6, math.sin(a) * far * 0.6, up)), (START + 22, (math.cos(a) * far, math.sin(a) * far, 0))])
        boom = glow((0, -1, 3), (1.0, 0.42, 0.10), 0, root, 1.5)
        for f, v in [(START - 1, 0), (START, 60000), (START + 6, 26000), (FRAMES, 2500)]:
            boom.data.energy = v
            boom.data.keyframe_insert("energy", frame=f)
        key(WORLD, "location", [(-1, (0, SPEED / FPS, 0)), (START, (0, -SPEED / FPS * START, 0)), (START + 14, (0, -SPEED / FPS * (START + 6), 0)), (FRAMES, (0, -SPEED / FPS * (START + 6.5), 0))])
        key(aim, "location", [(START, (0.3, 12, 1.9)), (START + 1, (0.1, 12, 2.3)), (START + 3, (0.5, 12, 1.8)), (START + 5, (0.2, 12, 2.2)), (START + 8, (0.0, 12, 2.1)), (FRAMES, (-0.4, 12, 2.3))])
        exposure = 0.3
elif NAME == "low":
    sky([(-0.1, (0.02, 0.01, 0.03)), (0.05, (0.08, 0.03, 0.10)), (0.3, (0.02, 0.02, 0.06)), (0.8, (0.01, 0.01, 0.03))], 1.0)
    def street():
        for x in (-1, 1):
            for k in range(9):
                h = rnd.uniform(14, 40)
                wall_box((14, 16, h), (x * 18, -20 + k * 17.5, h / 2), WALLS[rnd.randrange(3)], WORLD)
    road(street, trees=24, coast=False)
    lanterns(power=260)
    car, _, _ = vehicle((0.9, 5.5, 0.03), turn=0.9)
    cop, marks, lamps = vehicle((-3.4, 21, 0), True, turn=2.6)
    flashing(marks, lamps, 700)
    burn = glow((0.6, 6.8, 1.3), (1.0, 0.32, 0.06), 500, None, 0.4)
    for f in range(-1, FRAMES + 1, 2):
        burn.data.energy = 420 + 260 * math.sin(f * 1.9) * math.sin(f * 0.7)
        burn.data.keyframe_insert("energy", frame=f)
    cam, aim = camera((-1.2, -3.4, 0.62), (0.5, 8, 1.25), 62)
    key(cam, "location", [(0, (-1.3, -3.4, 0.60)), (FRAMES, (-1.0, -2.9, 0.66))])
    exposure = 0.1
elif NAME == "storm":
    sky([(-0.1, (0.015, 0.025, 0.04)), (0.05, (0.05, 0.075, 0.125)), (0.3, (0.018, 0.028, 0.055)), (0.8, (0.01, 0.014, 0.03))], 1.0)
    road(lambda: far_city([-52, -76, 34, 58, 84], 300, 20, 70))
    lanterns((0.75, 0.85, 1.0), 460)
    car, _, _ = vehicle((1.7, 0, 0))
    beams(car, 1600)
    glow((1.7, -3.4, 0.7), (1.0, 0.03, 0.03), 60, None, 0.3)
    drop = light("drop", (0.55, 0.68, 0.95), 0.9)
    def rain(b):
        r = random.Random(1)
        for _ in range(1500):
            x, y, z = r.uniform(-9, 11), r.uniform(-6.6, 26), r.uniform(0, 14)
            w = 0.0032 + 0.0003 * max(0, y + 7)
            b.faces.new([b.verts.new(v) for v in ((x - w, y, z), (x + w, y, z), (x + w + 0.10, y, z + 0.75), (x - w + 0.10, y, z + 0.75))])
    fall = mesh(rain, "rain")
    for up in (0, 14, 28):  # falls 14 metres in 0.7 seconds, then from the start
        o = thing("rain", fall, (0, 0, up), mats=drop)
        for f in range(-1, FRAMES + 1):
            o.location = (0, 0, up - 14 - (f % 14) * 0.0)
        o.visible_shadow = o.visible_diffuse = o.visible_glossy = False
        o["up"] = up
    cam, aim = camera((0.6, -7.2, 1.65), (0.5, 12, 1.9), 58)
    exposure = 0.55
elif NAME == "water":
    sky([(-0.3, (0.0, 0.03, 0.09)), (0.0, (0.0, 0.14, 0.26)), (0.4, (0.02, 0.40, 0.50)), (1.0, (0.35, 0.95, 0.95))], 1.0)
    box((160, 160, 0.4), (0, 40, -0.4), paint("bed", (0.32, 0.36, 0.30), 0.9, bump=(0.7, 1.0, 0.8)))
    s = bpy.data.lights.new("sun", "SUN")
    s.energy, s.color = 3.0, (0.55, 0.95, 1.0)
    thing("sun light", s, turn=(0.35, 0.2, 0))
    coral = [paint(f"coral{i}", c, 0.7) for i, c in enumerate([(0.9, 0.12, 0.28), (0.95, 0.42, 0.08), (0.55, 0.15, 0.75), (0.1, 0.55, 0.45)])]
    for k in range(70):
        x, y = rnd.uniform(-13, 13), rnd.uniform(-2, 30)
        if abs(x + 1) < 2.5 and y < 9:
            continue
        for j in range(rnd.randint(4, 8)):
            h = rnd.uniform(0.3, 1.5)
            rod(rnd.uniform(0.04, 0.12), h, (x + rnd.uniform(-0.4, 0.4), y + rnd.uniform(-0.4, 0.4), h * 0.42 - 0.2), coral[k % 4], (rnd.uniform(-0.6, 0.6), rnd.uniform(-0.6, 0.6), 0), sides=8)
    wreck, _, _ = vehicle((3.4, 11.5, -0.15), turn=2.2)
    wreck.rotation_euler = (0.12, -0.16, 2.3)
    def fish(b):
        bmesh.ops.create_uvsphere(b, u_segments=14, v_segments=8, radius=1)
        bmesh.ops.scale(b, vec=(0.05, 0.24, 0.10), verts=b.verts)
        b.faces.new([b.verts.new(v) for v in ((0, -0.20, 0), (0, -0.38, 0.12), (0, -0.33, 0), (0, -0.38, -0.12))])
        b.faces.new([b.verts.new(v) for v in ((0, 0.06, 0.09), (0, -0.08, 0.17), (0, -0.10, 0.07))])
    shape = [mesh(fish, f"fish{i}", True) for i in range(3)]
    for m, c in zip(shape, [(1.0, 0.45, 0.04), (0.95, 0.85, 0.15), (0.25, 0.55, 1.0)]):
        m.materials.append(paint("scales", c, 0.3, 0.2))
    for k in range(64):
        a, r, z = rnd.uniform(0, 6.28), rnd.uniform(2.4, 6.0), rnd.uniform(0.7, 4.2)
        o = thing("fish", shape[k % 3])
        o.scale = (rnd.uniform(0.8, 1.7),) * 3
        turn = 2 * math.pi / 14  # the shoal goes around; one fourteenth of the circle in a clip
        for f in range(-1, FRAMES + 1, 4):
            q = a + turn * 5 * f / FRAMES
            o.location = (math.cos(q) * r - 0.5, 8.5 + math.sin(q) * r * 0.8, z + 0.12 * math.sin(f * 0.16 + k))
            o.rotation_euler = (0, 0, q + 0.10 * math.sin(f * 0.9 + k))
            o.keyframe_insert("location", frame=f)
            o.keyframe_insert("rotation_euler", frame=f)
    ray = bpy.data.materials.new("ray")
    t = ray.node_tree
    t.nodes.clear()
    out, add, clear, e = (t.nodes.new(n) for n in ("ShaderNodeOutputMaterial", "ShaderNodeAddShader", "ShaderNodeBsdfTransparent", "ShaderNodeEmission"))
    e.inputs["Color"].default_value, e.inputs["Strength"].default_value = (0.4, 1.0, 0.95, 1), 0.045
    t.links.new(clear.outputs[0], add.inputs[0])
    t.links.new(e.outputs[0], add.inputs[1])
    t.links.new(add.outputs[0], out.inputs["Surface"])
    for k in range(11):
        x, y, w = rnd.uniform(-8, 8), rnd.uniform(6, 20), rnd.uniform(0.3, 0.9)
        def shaft(b):
            v = [b.verts.new(p) for p in ((-w * 0.5, 0, 12), (w * 0.5, 0, 12), (w * 1.6 + 2.6, 0, -0.5), (-w * 1.6 + 2.6, 0, -0.5))]
            b.faces.new(v)
        o = thing("shaft", mesh(shaft), (x, y, 0), mats=ray)
        key(o, "location", [(0, (x, y, 0)), (FRAMES // 2, (x + rnd.uniform(0.3, 0.9), y, 0)), (FRAMES, (x, y, 0))])
        o.visible_shadow = o.visible_diffuse = o.visible_glossy = False
    bubble = paint("bubble", (0.7, 1.0, 1.0), 0.05, 0.0, 1.0)
    for k in range(46):
        x, y, z, r = rnd.uniform(-3.2, 2.0), rnd.uniform(1.5, 8), rnd.uniform(0, 5), rnd.uniform(0.012, 0.05)
        o = thing("bubble", mesh(lambda b: bmesh.ops.create_icosphere(b, subdivisions=2, radius=r), "bubble", True), mats=bubble)
        key(o, "location", [(0, (x, y, z)), (FRAMES, (x + rnd.uniform(-0.3, 0.3), y, z + 3.4))])
    cam, aim = camera((-0.6, -2.6, 1.7), (0.0, 9, 2.0), 62)
    key(cam, "location", [(0, (-1.0, -2.8, 1.6)), (FRAMES, (0.2, -1.8, 1.8))])
    exposure = 0.2

elif NAME == "fire":
    sky([(-0.1, (0.03, 0.01, 0.02)), (0.05, (0.13, 0.04, 0.05)), (0.3, (0.03, 0.02, 0.05)), (0.8, (0.01, 0.01, 0.02))], 1.0)
    def street():
        for x in (-1, 1):
            for k in range(9):
                h = rnd.uniform(14, 40)
                wall_box((14, 16, h), (x * 18, -20 + k * 17.5, h / 2), WALLS[rnd.randrange(3)], WORLD)
    road(street, trees=24, coast=False)
    lanterns(power=220)
    vehicle((1.1, 7.5, 0.03), turn=0.7)
    # a flame: a sheet that always faces the camera, noise runs up in it, and it only adds light
    flame = bpy.data.materials.new("flame")
    t = flame.node_tree
    t.nodes.clear()
    do = maths(t)
    coord, split, who, clock = (t.nodes.new(n) for n in ("ShaderNodeTexCoord", "ShaderNodeSeparateXYZ", "ShaderNodeObjectInfo", "ShaderNodeValue"))
    t.links.new(coord.outputs["UV"], split.inputs[0])
    x, y, own = split.outputs[0], split.outputs[1], who.outputs["Random"]
    key(clock.outputs[0], "default_value", [(0, 0.0), (FRAMES, 5.2)])
    def noise(size, fast, detail):
        join, n = t.nodes.new("ShaderNodeCombineXYZ"), t.nodes.new("ShaderNodeTexNoise")
        t.links.new(do("MULTIPLY", x, size), join.inputs[0])
        t.links.new(do("SUBTRACT", do("MULTIPLY", y, size * 0.8), do("MULTIPLY", clock.outputs[0], fast)), join.inputs[1])
        t.links.new(do("MULTIPLY", own, 60), join.inputs[2])
        t.links.new(join.outputs[0], n.inputs["Vector"])
        n.inputs["Scale"].default_value, n.inputs["Detail"].default_value = 1, detail
        return n.outputs["Fac"]
    sway = do("MULTIPLY", do("SUBTRACT", noise(2.2, 1.5, 2), 0.5), do("MULTIPLY", y, 1.5))
    aside = do("ABSOLUTE", do("SUBTRACT", do("ADD", x, sway), 0.5))
    body = do("SUBTRACT", do("MULTIPLY", do("POWER", do("SUBTRACT", 1.0, y), 0.8), 0.46), aside)
    heat = do("MULTIPLY", do("MULTIPLY", body, 3.4), do("ADD", do("MULTIPLY", noise(5.0, 2.6, 6), 2.6), -0.55), 0.0)
    heat = do("MINIMUM", do("MAXIMUM", heat, 0.0), 1.0)
    foot = do("MINIMUM", do("MULTIPLY", y, 9.0), 1.0)
    ramp, e, clear, add, out = (t.nodes.new(n) for n in ("ShaderNodeValToRGB", "ShaderNodeEmission", "ShaderNodeBsdfTransparent", "ShaderNodeAddShader", "ShaderNodeOutputMaterial"))
    shades(ramp, [(0.0, (0, 0, 0)), (0.18, (0.60, 0.03, 0.0)), (0.52, (1.0, 0.17, 0.008)), (0.95, (1.0, 0.50, 0.10))])
    t.links.new(heat, ramp.inputs["Fac"])
    t.links.new(ramp.outputs["Color"], e.inputs["Color"])
    t.links.new(do("MULTIPLY", foot, do("ADD", do("MULTIPLY", heat, 1.1), 0.36)), e.inputs["Strength"])
    t.links.new(clear.outputs[0], add.inputs[0])
    t.links.new(e.outputs[0], add.inputs[1])
    t.links.new(add.outputs[0], out.inputs["Surface"])
    def sheet(b):
        v = [b.verts.new(p) for p in ((-0.5, 0, 0), (0.5, 0, 0), (0.5, 0, 1), (-0.5, 0, 1))]
        f, uv = b.faces.new(v), b.loops.layers.uv.new()
        for loop, at in zip(f.loops, ((0, 0), (1, 0), (1, 1), (0, 1))):
            loop[uv].uv = at
    one = mesh(sheet, "flame")
    one.materials.append(flame)
    #      on the car, on the road around it, and right before the eyes: it is the player who burns
    fires = [(0.3 + 0.42 * k, 6.6 + 0.3 * (k % 3), 0.45, 1.9, 3.2 + 0.7 * (k % 2)) for k in range(6)] + [(-4.6, 11, 0, 3.4, 4.2), (4.9, 12, 0, 3.6, 5.0), (-2.6, 15, 0, 3.0, 3.4), (3.4, 5.2, 0, 1.6, 1.7), (-1.6, 6.2, 0, 1.7, 1.4),
             (-1.75, -0.9, 0.05, 1.7, 2.3), (-1.15, -0.7, 0.0, 1.1, 1.3), (1.70, -0.9, 0.05, 1.8, 2.5), (1.10, -0.7, 0.0, 1.0, 1.2), (-0.3, -0.8, 0.05, 1.5, 0.85), (0.5, -0.8, 0.05, 1.4, 0.75)]
    for x, y, z, w, h in fires:
        o = thing("flame", one, (x, y, z))
        o.scale = (w, 1, h)
        o.visible_shadow = o.visible_diffuse = False
    for x, y, z, power in ((1.2, 6.0, 2.0, 1100), (-4.4, 10.6, 1.6, 650), (4.7, 11.6, 1.8, 750), (0.0, -1.2, 0.5, 60)):
        l = glow((x, y, z), (1.0, 0.30, 0.05), power, None, 0.7)
        for f in range(-1, FRAMES + 1, 2):
            l.data.energy = power * (0.78 + 0.22 * math.sin(f * 1.7 + x) * math.sin(f * 0.6 + y))
            l.data.keyframe_insert("energy", frame=f)
    ember = light("ember", (1.0, 0.36, 0.05), 22)
    for k in range(80):
        x, y, size, up = rnd.uniform(-4, 4), rnd.uniform(0.5, 11), rnd.uniform(0.006, 0.02), rnd.uniform(4, 8)
        o = box((size,) * 3, (0, 0, 0), ember)
        z = rnd.uniform(-up, 3)
        key(o, "location", [(0, (x, y, z)), (FRAMES // 2, (x + rnd.uniform(-0.5, 0.5), y, z + up / 2)), (FRAMES, (x + rnd.uniform(-0.6, 0.6), y, z + up))])
    cam, aim = camera((-0.2, -3.6, 1.45), (0.4, 8, 1.7), 60)
    key(cam, "location", [(0, (-0.35, -3.6, 1.42)), (FRAMES // 2, (0.05, -3.5, 1.5)), (FRAMES, (-0.35, -3.6, 1.42))])
    exposure = 0.0
elif NAME == "shots":
    # practice at the harbour: cans on crates, seen over the own hands
    sky([(-0.1, (0.02, 0.02, 0.04)), (0.05, (0.07, 0.06, 0.13)), (0.3, (0.02, 0.02, 0.07)), (0.8, (0.01, 0.01, 0.03))], 1.0)
    box((80, 120, 0.1), (0, 40, -0.05), ASPHALT)
    far_city([-60, -36, -12, 14, 40, 66], 190, 16, 60)
    tones = [paint(f"steel{i}", c, 0.45, 0.3) for i, c in enumerate([(0.40, 0.07, 0.05), (0.04, 0.17, 0.26), (0.38, 0.22, 0.03), (0.05, 0.20, 0.12)])]
    def container(at, tone, turn=0.0):
        root = thing("container", None, at, (0, 0, turn))
        box((6.0, 2.4, 2.5), (0, 0, 1.25), tone, root, 0.03)
        for k in range(19):
            box((0.10, 2.46, 2.2), (-2.75 + k * 0.306, 0, 1.25), tone, root)
        for x in (-2.97, 2.97):
            box((0.12, 2.5, 2.56), (x, 0, 1.28), BLACK, root)
    for x, y, z, k, turn in ((-6.2, 11, 0, 0, 0.12), (-6.0, 11, 2.52, 1, 0.09), (0.6, 14.5, 0, 1, 0.0), (0.9, 14.5, 2.52, 2, 0.03), (7.0, 11.6, 0, 3, -0.16), (7.1, 11.6, 2.52, 0, -0.12), (0.3, 14.7, 5.04, 3, -0.04)):
        container((x, y, z), tones[k], turn)
    wood = paint("wood", (0.30, 0.17, 0.08), 0.75, bump=(5, 0.4, 0.02))
    for x, y in ((-2.0, 7.2), (-0.2, 7.6), (1.7, 7.1)):
        box((1.1, 0.8, 0.95), (x, y, 0.475), wood, None, 0.02, (0, 0, x * 0.1))
        for z in (0.12, 0.82):
            box((1.16, 0.84, 0.10), (x, y, z), wood, None, 0.01, (0, 0, x * 0.1))
    for x, tone in ((-3.9, tones[0]), (3.7, tones[1]), (4.4, tones[2])):
        rod(0.32, 0.95, (x, 7.8, 0.475), tone)
    glow((-4.2, 5.4, 5.8), (1.0, 0.66, 0.34), 620, None, 0.25)
    glow((4.8, 5.8, 5.6), (0.35, 0.65, 1.0), 520, None, 0.25)
    glow((-1.6, 10.2, 3.4), (1.0, 0.10, 0.40), 120, None, 0.4)
    tins = [paint(f"tin{i}", c, 0.25, 0.7) for i, c in enumerate([(0.8, 0.06, 0.10), (0.05, 0.45, 0.75), (0.85, 0.55, 0.05)])]
    places = [(-2.25, 7.15), (-0.45, 7.55), (1.45, 7.05), (-1.8, 7.2), (-0.15, 7.6), (0.1, 7.55), (1.7, 7.1), (1.95, 7.05), (-2.0, 7.2)]
    marks = {}
    for k, (x, y) in enumerate(places):
        o = rod(0.075, 0.24, (x, y, 1.07), tins[k % 3], sides=20)
        hit = FIRED[k] if k < 3 else FIRED[3 + (k - 3) * 3 // 2]
        marks[hit] = (x, y)
        out = rnd.uniform(-0.8, 0.8)
        key(o, "location", [(hit, (x, y, 1.07)), (hit + 5, (x + out * 0.6, y + 0.9, 1.9)), (hit + 12, (x + out * 1.3, y + 2.2, 0.9)), (hit + 16, (x + out * 1.6, y + 2.9, 0.08))])
        key(o, "rotation_euler", [(hit, (0, 0, 0)), (hit + 16, (rnd.uniform(6, 11), rnd.uniform(3, 7), 0))])
    # the pistol: everything on it moves with the shot
    held = thing("held", None, (0.115, 0.52, -0.135))
    slide = box((0.030, 0.205, 0.032), (0, 0.055, 0.052), paint("gun", (0.05, 0.05, 0.056), 0.28, 0.9), held, 0.004)
    gun = slide.data.materials[0]
    box((0.027, 0.185, 0.020), (0, 0.055, 0.026), BLACK, held, 0.003)
    box((0.028, 0.050, 0.115), (0, -0.035, -0.032), BLACK, held, 0.007, (-0.22, 0, 0))
    box((0.007, 0.055, 0.006), (0, 0.030, -0.014), BLACK, held)
    rod(0.0075, 0.03, (0, 0.165, 0.054), CHROME, (math.pi / 2, 0, 0), held, 16)
    sight = light("sight", (0.1, 1.0, 0.35), 5)
    for x, y in ((-0.009, -0.043), (0.009, -0.043), (0, 0.150)):
        box((0.004, 0.006, 0.006), (x, y, 0.072), gun, held)
        box((0.0028, 0.001, 0.0028), (x, y - 0.0036, 0.073), sight, held)
    for k in range(5):
        box((0.031, 0.003, 0.024), (0, -0.032 + k * 0.007, 0.053), BLACK, held)
    skin, cloth = paint("glove", (0.055, 0.045, 0.05), 0.75, bump=(60, 0.5, 0.002)), paint("sleeve", (0.30, 0.03, 0.13), 0.8, bump=(40, 0.4, 0.003))
    def limb(points, mat):
        """A finger or an arm: a row of balls that melt into each other. `points`: x, y, z, radius."""
        b = bpy.data.metaballs.new("limb")
        b.resolution = b.render_resolution = 0.004
        for (x0, y0, z0, r0), (x1, y1, z1, r1) in zip(points, points[1:]):
            for s in range(7):
                q = s / 6
                el = b.elements.new()
                el.co, el.radius = (x0 + (x1 - x0) * q, y0 + (y1 - y0) * q, z0 + (z1 - z0) * q), (r0 + (r1 - r0) * q) * 1.5
        b.materials.append(mat)
        o = bpy.data.objects.new(f"limb{len(bpy.data.metaballs)}x", b)
        scene.collection.objects.link(o)
        bpy.context.view_layer.update()
        made = bpy.data.meshes.new_from_object(o.evaluated_get(bpy.context.evaluated_depsgraph_get()))
        made.polygons.foreach_set("use_smooth", [True] * len(made.polygons))
        bpy.data.objects.remove(o)
        return thing("limb", made, into=held)
    for k in range(3):  # the right hand's fingers around the grip, and the left hand's over them
        z = -0.020 - k * 0.021
        limb([(0.024, -0.045, z, 0.011), (0.022, -0.008 - k * 0.004, z, 0.011), (-0.006, 0.000 - k * 0.004, z, 0.010)], skin)
        limb([(-0.034, -0.055, z - 0.004, 0.012), (-0.030, 0.006 - k * 0.004, z - 0.004, 0.0115), (0.014, 0.016 - k * 0.004, z - 0.004, 0.0105)], skin)
    limb([(0.022, -0.045, 0.004, 0.011), (0.021, 0.012, 0.004, 0.0095), (0.016, 0.050, 0.010, 0.008)], skin)
    limb([(0.014, -0.066, 0.010, 0.013), (-0.014, -0.040, 0.030, 0.0105), (-0.021, 0.012, 0.028, 0.009)], skin)
    limb([(-0.028, -0.070, -0.004, 0.013), (-0.026, -0.020, 0.014, 0.0115), (-0.025, 0.030, 0.012, 0.0095)], skin)
    limb([(0.010, -0.075, -0.030, 0.029), (0.030, -0.130, -0.060, 0.027)], skin)
    limb([(-0.026, -0.070, -0.040, 0.027), (-0.060, -0.130, -0.075, 0.026)], skin)
    limb([(0.032, -0.135, -0.062, 0.034), (0.095, -0.330, -0.160, 0.046)], cloth)
    limb([(-0.064, -0.135, -0.078, 0.034), (-0.190, -0.330, -0.185, 0.046)], cloth)
    muzzle = bpy.data.materials.new("muzzle")
    t = muzzle.node_tree
    t.nodes.clear()
    do = maths(t)
    out, add, clear, e, ramp, noise, coord, split, join, own = (t.nodes.new(n) for n in ("ShaderNodeOutputMaterial", "ShaderNodeAddShader", "ShaderNodeBsdfTransparent", "ShaderNodeEmission", "ShaderNodeValToRGB", "ShaderNodeTexNoise", "ShaderNodeTexCoord", "ShaderNodeSeparateXYZ", "ShaderNodeCombineXYZ", "ShaderNodeValue"))
    t.links.new(coord.outputs["Object"], split.inputs[0])
    x, z = split.outputs[0], split.outputs[2]
    r = do("ADD", do("SQRT", do("ADD", do("MULTIPLY", x, x), do("MULTIPLY", z, z))), 0.0001)
    for i, v in enumerate((x, z)):  # tongues: how far it reaches depends on the direction alone
        t.links.new(do("DIVIDE", v, r), join.inputs[i])
    t.links.new(own.outputs[0], join.inputs[2])
    t.links.new(join.outputs[0], noise.inputs["Vector"])
    noise.inputs["Scale"].default_value, noise.inputs["Detail"].default_value = 2.6, 3
    far = do("ADD", do("MULTIPLY", do("POWER", noise.outputs["Fac"], 4.0), 0.6), 0.03)
    heat = do("POWER", do("MAXIMUM", do("SUBTRACT", 1.0, do("DIVIDE", r, far)), 0.0), 1.3)
    shades(ramp, [(0.0, (0, 0, 0)), (0.22, (0.9, 0.12, 0.004)), (0.55, (1.0, 0.36, 0.05)), (0.9, (1.0, 0.80, 0.45))])
    t.links.new(heat, ramp.inputs["Fac"])
    t.links.new(ramp.outputs["Color"], e.inputs["Color"])
    e.inputs["Strength"].default_value = 1.9
    t.links.new(clear.outputs[0], add.inputs[0])
    t.links.new(e.outputs[0], add.inputs[1])
    t.links.new(add.outputs[0], out.inputs["Surface"])
    flash = thing("flash", mesh(lambda b: b.faces.new([b.verts.new(v) for v in ((-0.3, 0, -0.3), (0.3, 0, -0.3), (0.3, 0, 0.3), (-0.3, 0, 0.3))])), (0, 0.20, 0.054), into=held, mats=muzzle)
    flash.visible_shadow = flash.visible_diffuse = flash.visible_glossy = False
    near = glow((0, 0.26, 0.10), (1.0, 0.58, 0.22), 0, held, 0.03)
    wide = glow((0.1, 1.6, 1.6), (1.0, 0.58, 0.22), 0, None, 0.3)
    spark = light("spark", (1.0, 0.70, 0.30), 60)
    hits = []
    for f, (x, y) in marks.items():
        for k in range(9):
            a, far = rnd.uniform(0, 6.28), rnd.uniform(0.2, 0.7)
            o = box((0.012, 0.012, 0.05), (x, y - 0.1, 1.1), spark, None, 0, (rnd.uniform(-1, 1), rnd.uniform(-1, 1), 0))
            hits.append((o, f, (x, y - 0.1, 1.1), (math.cos(a) * far, -rnd.uniform(0.1, 0.5), abs(math.sin(a)) * far)))
    shells = [rod(0.0048, 0.017, (0, -9, 0), paint("brass", (0.75, 0.48, 0.12), 0.25, 1.0), sides=12) for _ in FIRED]
    cam, aim = camera((0, 0, 1.62), (0.0, 8, 1.42), 62)
    held.parent = cam
    held.rotation_euler = (-math.pi / 2, 0, 0)  # a camera looks along its own -z
    held.location = (0.085, -0.135, -0.50)
    aims = [(0, (-0.3, 8, 1.30)), (6, (-2.2, 8, 1.30)), (11, (-2.2, 8, 1.30)), (20, (-0.45, 8, 1.30)), (25, (-0.45, 8, 1.30)), (34, (1.5, 8, 1.30)), (40, (1.4, 8, 1.30)), (48, (-1.8, 8, 1.30)), (65, (1.9, 8, 1.30)), (FRAMES, (-0.3, 8, 1.30))]
    key(aim, "location", aims)
    def fired(f):
        """What a shot moves, for one picture."""
        since = min([f - s for s in FIRED if f >= s], default=99)
        lit = since == 0
        flash.scale = (1,) * 3 if lit else (0.0001,) * 3
        own.outputs[0].default_value = f * 1.7
        near.data.energy, wide.data.energy = (0.5, 700) if lit else (0, 0)
        kick = {0: 1.0, 1: 0.75, 2: 0.42, 3: 0.2, 4: 0.08}.get(since, 0)
        held.location = (0.085, -0.135 + 0.012 * kick + 0.003 * math.sin(f * 0.16), -0.50 + 0.035 * kick)
        held.rotation_euler = (-math.pi / 2 + 0.13 * kick, 0.0, 0)
        slide.location.y = 0.055 - (0.034 if since in (0, 1) else 0)
        for o, at, (x, y, z), (dx, dy, dz) in hits:
            q = f - at
            o.scale = (1 - q / 6,) * 3 if 0 <= q < 6 else (0.0001,) * 3
            o.location = (x + dx * q * 0.35, y + dy * q * 0.35, z + dz * q * 0.35 - 0.02 * q * q)
        for o, at in zip(shells, FIRED):
            q = (f - at) / FPS
            o.location = (0.16 + 1.3 * q, 0.55 - 0.2 * q, 1.56 + 1.7 * q - 4.9 * q * q) if 0 < q < 0.8 else (0, -9, 0)
            o.rotation_euler = (q * 31, q * 23, 0)
    exposure = 0.35

# ---- rendering ----------------------------------------------------------------------------------------------
r = scene.render
r.engine = "CYCLES"
r.resolution_x, r.resolution_y = 960, 540
prefs = bpy.context.preferences.addons["cycles"].preferences
prefs.compute_device_type = "OPTIX"
prefs.get_devices()
for d in prefs.devices:
    d.use = d.type == "OPTIX" and GPU in d.name
c = scene.cycles
c.device, c.samples, c.use_adaptive_sampling, c.adaptive_threshold = "GPU", 48, True, 0.04
c.max_bounces, c.diffuse_bounces, c.glossy_bounces, c.transparent_max_bounces = 5, 2, 3, 16
c.caustics_reflective = c.caustics_refractive = False
c.sample_clamp_indirect, c.sample_clamp_direct = 4, 0
c.use_denoising, c.denoiser, c.denoising_use_gpu = True, "OPENIMAGEDENOISE", True
r.use_persistent_data = True
r.use_motion_blur, r.motion_blur_shutter = NAME in ("sunset", "music", "police", "storm"), 0.35
scene.view_settings.view_transform = "Standard"
scene.view_settings.exposure = exposure
r.image_settings.file_format, r.image_settings.color_mode, r.image_settings.color_depth = "PNG", "RGB", "8"
folder = os.path.join(OUT, "game", NAME)
os.makedirs(folder, exist_ok=True)
rains = [o for o in scene.objects if "up" in o]
for f in range(FRAMES) if ONLY is None else [ONLY]:
    file = os.path.join(folder, f"{f:03d}.png")
    if ONLY is None and os.path.exists(file):
        continue
    for o in rains:
        o.location.z = o["up"] - 1.0 * (f % 14)
    scene.frame_set(f)
    if NAME == "shots":
        fired(f)
    r.filepath = file
    bpy.ops.render.render(write_still=True)
print("DONE")
