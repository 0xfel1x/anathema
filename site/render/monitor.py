# the scroll story behind anathema.summyt.net: a studio render of a pc monitor, lit like a
# summyt night (cool moonlight, a warm sun rim), with the summyt sunpeak embossed on its
# ink-blue back. the camera follows one continuous move that the page scrubs with scroll:
#   turn around from the back -> screen powers on (firmware hands off to anathema-xboot)
#   -> push in until the loader's text is readable -> the kernel takes over -> track down the
#   kernel's boot log in close-up -> orbit out to the profile -> settle on the hero shot.
# the screen shows real qemu captures, sampled pixel-exact so the close-ups stay crisp.
#
#   blender -b -P site/render/monitor.py -- KERNEL.png LOADER.png OUTDIR [--frames N] [--samples S]
#       [--size WxH] [--only K[,K...]] [--from K]
#   (captures: site/render/captures/kernel.png and loader.png)
# outputs OUTDIR/frame_000.png ... with a transparent background (the page draws the sky)
import bmesh
import bpy
import math
import os
import sys

argv = sys.argv[sys.argv.index("--") + 1:]
KERNEL, LOADER, OUT = argv[0], argv[1], argv[2]
opt = dict(zip(argv[3::2], argv[4::2]))
FRAMES = int(opt.get("--frames", 160))
SAMPLES = int(opt.get("--samples", 80))
RES = [int(v) for v in opt.get("--size", "1280x720").split("x")]
ONLY = opt.get("--only")
FROM = int(opt.get("--from", 0))

os.makedirs(OUT, exist_ok=True)
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene

# ---------- render ----------
scene.render.engine = "CYCLES"
prefs = bpy.context.preferences.addons["cycles"].preferences
for kind in ("METAL", "OPTIX", "CUDA", "HIP", "ONEAPI"):
    try:
        prefs.compute_device_type = kind
        break
    except TypeError:
        continue
prefs.refresh_devices()
if hasattr(prefs, "kernel_optimization_level"):
    prefs.kernel_optimization_level = "OFF"  # metal background specialisation crashed blender 5.2
for d in prefs.devices:
    d.use = True
scene.cycles.device = "GPU" if any(d.type != "CPU" for d in prefs.devices) else "CPU"
scene.cycles.samples = SAMPLES
scene.cycles.use_adaptive_sampling = True
scene.cycles.adaptive_threshold = 0.02
scene.cycles.use_denoising = True
scene.cycles.denoiser = "OPENIMAGEDENOISE"
scene.cycles.max_bounces = 6
scene.render.resolution_x, scene.render.resolution_y = RES
scene.render.resolution_percentage = 100
scene.render.film_transparent = True
scene.render.image_settings.file_format = "PNG"
scene.render.image_settings.color_mode = "RGBA"
scene.view_settings.view_transform = "AgX"
try:
    scene.view_settings.look = "AgX - Medium High Contrast"
except TypeError:
    pass
world = bpy.data.worlds.new("night")
scene.world = world
world.use_nodes = True
world.node_tree.nodes["Background"].inputs["Color"].default_value = (0.006, 0.009, 0.025, 1)  # night-top, faint


# ---------- materials ----------
def principled(name, **kw):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    p = m.node_tree.nodes["Principled BSDF"]
    for k, v in kw.items():
        p.inputs[k].default_value = v
    return m, p


def srgb(h):
    c = [int(h[i:i + 2], 16) / 255 for i in (1, 3, 5)]
    return tuple(((v + 0.055) / 1.055) ** 2.4 if v > 0.04045 else v / 12.92 for v in c) + (1,)


glass, _ = principled("black glass", **{"Base Color": (0.003, 0.003, 0.004, 1), "Roughness": 0.06, "Coat Weight": 1.0, "Coat Roughness": 0.01})
silver, _ = principled("silver aluminium", **{"Base Color": (0.72, 0.73, 0.75, 1), "Metallic": 1.0, "Roughness": 0.24, "Anisotropic": 0.5})
ink, _ = principled("ink anodized", **{"Base Color": srgb("#16234A"), "Metallic": 0.75, "Roughness": 0.4, "Coat Weight": 0.3, "Coat Roughness": 0.25})
vent, _ = principled("vent", **{"Base Color": (0.004, 0.005, 0.008, 1), "Roughness": 0.7})
rubber, _ = principled("cable", **{"Base Color": (0.012, 0.013, 0.016, 1), "Roughness": 0.55, "Coat Weight": 0.2})
felt, _ = principled("felt", **{"Base Color": (0.02, 0.022, 0.03, 1), "Roughness": 1.0})
sun_gold, _ = principled("sun", **{"Base Color": srgb("#FFC15E"), "Metallic": 1.0, "Roughness": 0.22})
zenith, _ = principled("zenith", **{"Base Color": srgb("#2E6BF0"), "Metallic": 0.6, "Roughness": 0.28, "Coat Weight": 0.6})
snow, _ = principled("snow", **{"Base Color": (0.92, 0.94, 0.97, 1), "Roughness": 0.3, "Coat Weight": 0.6})
floor_mat, _ = principled("floor", **{"Base Color": (0.01, 0.01, 0.012, 1), "Roughness": 0.9})

screen_mat, sp = principled("screen", **{"Base Color": (0, 0, 0, 1), "Roughness": 0.5, "Specular IOR Level": 0.0})
tex = screen_mat.node_tree.nodes.new("ShaderNodeTexImage")
tex.interpolation = "Closest"  # the boot text is a pixel font: sample it exactly, never smear it
img_kernel = bpy.data.images.load(KERNEL)
img_loader = bpy.data.images.load(LOADER)
tex.image = img_loader
screen_mat.node_tree.links.new(tex.outputs["Color"], sp.inputs["Emission Color"])
sp.inputs["Emission Strength"].default_value = 0.0


# ---------- geometry helpers ----------
def link(ob, parent):
    scene.collection.objects.link(ob)
    ob.parent = parent
    return ob


def slab(name, w, h, d, corner, edge, mat, loc, rot=(0, 0, 0), parent=None):
    """a w x h plate in the xz plane, d deep along +y from loc, rounded corners, soft edges"""
    bm = bmesh.new()
    vs = [bm.verts.new((x, 0, z)) for x, z in ((-w / 2, -h / 2), (w / 2, -h / 2), (w / 2, h / 2), (-w / 2, h / 2))]
    bm.faces.new(vs)
    if corner > 0:
        bmesh.ops.bevel(bm, geom=vs, offset=min(corner, w / 2 - 1e-4, h / 2 - 1e-4), segments=16, affect="VERTICES", profile=0.5)
    ret = bmesh.ops.extrude_face_region(bm, geom=bm.faces[:])
    bmesh.ops.translate(bm, vec=(0, d, 0), verts=[g for g in ret["geom"] if isinstance(g, bmesh.types.BMVert)])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    ob = link(bpy.data.objects.new(name, me), parent)
    ob.location, ob.rotation_euler = loc, rot
    if edge > 0:
        b = ob.modifiers.new("soft edge", "BEVEL")
        b.width, b.segments, b.limit_method = edge, 4, "ANGLE"
        b.angle_limit = math.radians(40)
        b.harden_normals = True
    for poly in me.polygons:
        poly.use_smooth = True
    me.materials.append(mat)
    return ob


def outline_mesh(name, pts, depth, mat, parent, loc):
    """an extruded n-gon from (x, z) points, raised toward +y"""
    bm = bmesh.new()
    vs = [bm.verts.new((x, 0, z)) for x, z in pts]
    bm.faces.new(vs)
    ret = bmesh.ops.extrude_face_region(bm, geom=bm.faces[:])
    bmesh.ops.translate(bm, vec=(0, depth, 0), verts=[g for g in ret["geom"] if isinstance(g, bmesh.types.BMVert)])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    ob = link(bpy.data.objects.new(name, me), parent)
    ob.location = loc
    b = ob.modifiers.new("soft edge", "BEVEL")
    b.width, b.segments = depth * 0.45, 3
    me.materials.append(mat)
    return ob


def quad(p0, p1, p2, n=10):
    return [((1 - t) ** 2 * p0[0] + 2 * (1 - t) * t * p1[0] + t * t * p2[0], (1 - t) ** 2 * p0[1] + 2 * (1 - t) * t * p1[1] + t * t * p2[1]) for t in (i / n for i in range(1, n + 1))]


def sunpeak(parent, cx, cz, y, width):
    """the summyt mark (64 x 56 svg units), seen from behind the monitor: x is mirrored"""
    s = width / 64

    def P(pts):
        return [(-(x - 32) * s, -(yy - 28) * s) for x, yy in pts]

    sun = [(41 + 9.5 * math.cos(a), 15 + 9.5 * math.sin(a)) for a in (i * math.tau / 48 for i in range(48))]
    mountain = [(7, 48)] + quad((7, 48), (4, 48), (5.6, 45.6)) + [(26.2, 15.6)] + quad((26.2, 15.6), (29, 11.6), (31.8, 15.6)) + [(52.4, 45.6)] + quad((52.4, 45.6), (54, 48), (51, 48))
    cap = [(20.43, 24), (26.2, 15.6)] + quad((26.2, 15.6), (29, 11.6), (31.8, 15.6)) + [(37.57, 24), (36.5, 24)]
    cap += quad((36.5, 24), (34.5, 28.5), (31.5, 25.5)) + quad((31.5, 25.5), (28.5, 29.5), (25, 25.8)) + quad((25, 25.8), (23, 28), (20, 24))
    outline_mesh("sunpeak sun", P(sun[::-1]), 0.0007, sun_gold, parent, (cx, y, cz))
    outline_mesh("sunpeak mountain", P(mountain), 0.0011, silver, parent, (cx, y, cz))  # reversed mark, on ink
    outline_mesh("sunpeak snow", P(cap), 0.0014, snow, parent, (cx, y, cz))


# ---------- the monitor ----------
SW, SH = 0.600, 0.3375  # 27 inch 16:9
BEZ, CHIN = 0.006, 0.008
PW, PH = SW + 2 * BEZ, SH + 2 * BEZ + CHIN
PZ = 0.445

rig = bpy.data.objects.new("monitor", None)
scene.collection.objects.link(rig)

slab("cover glass", PW, PH, 0.006, 0.010, 0.0008, glass, (0, -0.006, PZ), parent=rig)
slab("frame", PW + 0.004, PH + 0.004, 0.012, 0.012, 0.0012, silver, (0, -0.0045, PZ), parent=rig)
slab("back cover", PW - 0.002, PH - 0.002, 0.006, 0.011, 0.002, ink, (0, 0.0075, PZ), parent=rig)
BUMP_Y = 0.0135
slab("rear housing", 0.34, 0.21, 0.024, 0.045, 0.007, ink, (0, BUMP_Y, PZ - 0.02), parent=rig)
BACK = BUMP_Y + 0.024
sunpeak(rig, 0.0, PZ + 0.012, BACK - 0.0002, 0.11)
for i in range(22):  # vents along the top of the housing
    x = (i - 10.5) * 0.012
    slab("vent", 0.0065, 0.0022, 0.0012, 0.0011, 0, vent, (x, BACK - 0.0009, PZ + 0.068), parent=rig)
for i, x in enumerate((-0.11, -0.09, 0.09)):  # usb-c and power on the lower back
    slab("port", 0.0095 if i < 2 else 0.012, 0.0034, 0.0014, 0.0017, 0, vent, (x, BACK - 0.0011, PZ - 0.095), parent=rig)

# screen: a plane just in front of the glass, uv mapped to the capture
bpy.ops.mesh.primitive_plane_add(size=1)
scr = bpy.context.active_object
scr.name = "screen"
scr.scale = (SW, SH, 1)
scr.rotation_euler = (math.radians(90), 0, 0)
scr.location = (0, -0.0062, PZ + CHIN / 2)
scr.data.materials.append(screen_mat)
scr.parent = rig

# hinge, neck, base
HINGE_Z = PZ - 0.06
bpy.ops.mesh.primitive_cylinder_add(radius=0.012, depth=0.08, vertices=48, location=(0, 0.046, HINGE_Z), rotation=(0, math.radians(90), 0))
hinge = bpy.context.active_object
hinge.data.materials.append(silver)
hinge.parent = rig
for poly in hinge.data.polygons:
    poly.use_smooth = True
bv = hinge.modifiers.new("soft edge", "BEVEL")
bv.width, bv.segments = 0.0015, 3
neck_h = HINGE_Z - 0.008
slab("neck", 0.062, neck_h, 0.014, 0.008, 0.0025, silver, (0, 0.046, 0.008 + neck_h / 2), parent=rig)
slab("base", 0.25, 0.19, 0.008, 0.05, 0.0028, silver, (0, 0.05, 0.0012), rot=(math.radians(90), 0, 0), parent=rig)
slab("base felt", 0.24, 0.18, 0.0012, 0.046, 0, felt, (0, 0.05, 0.0), rot=(math.radians(90), 0, 0), parent=rig)

# power cable from the back, down behind the neck, off along the floor
cu = bpy.data.curves.new("cable", "CURVE")
cu.dimensions, cu.bevel_depth, cu.bevel_resolution = "3D", 0.0032, 6
spline = cu.splines.new("BEZIER")
pts = [(0.09, BACK + 0.002, PZ - 0.095), (0.07, 0.075, PZ - 0.2), (0.03, 0.085, 0.09), (0.0, 0.17, 0.0035), (-0.6, 2.6, 0.0035)]
spline.bezier_points.add(len(pts) - 1)
for bp, p in zip(spline.bezier_points, pts):
    bp.co = p
    bp.handle_left_type = bp.handle_right_type = "AUTO"
cable = link(bpy.data.objects.new("cable", cu), rig)
cu.materials.append(rubber)

# floor: catches shadow only
bpy.ops.mesh.primitive_plane_add(size=30)
floor = bpy.context.active_object
floor.data.materials.append(floor_mat)
floor.is_shadow_catcher = True

# ---------- light: a summyt night ----------
aim = bpy.data.objects.new("aim", None)
scene.collection.objects.link(aim)
aim.location = (0, 0, 0.36)


def area(name, loc, size, size_y, power, color, spread=180, target=aim):
    li = bpy.data.lights.new(name, "AREA")
    li.shape, li.size, li.size_y, li.energy, li.color = "RECTANGLE", size, size_y, power, color
    li.spread = math.radians(spread)
    ob = bpy.data.objects.new(name, li)
    scene.collection.objects.link(ob)
    ob.location = loc
    c = ob.constraints.new("TRACK_TO")
    c.target, c.track_axis, c.up_axis = target, "TRACK_NEGATIVE_Z", "UP_Y"
    return ob


MOON = (0.62, 0.74, 1.0)
SUN = (1.0, 0.74, 0.36)
area("moon key", (-1.4, -1.5, 1.2), 1.4, 0.8, 190, MOON, 45)
area("moon top", (0, -0.2, 1.6), 1.2, 0.8, 120, (0.85, 0.9, 1.0), 55)
area("sun rim right", (1.2, 0.8, 0.6), 0.1, 1.5, 120, SUN)
area("moon rim left", (-1.2, 0.8, 0.6), 0.1, 1.5, 70, MOON)
area("back fill", (0.6, 1.8, 0.9), 1.4, 0.6, 45, (0.75, 0.82, 1.0), 45)  # lights the back for the opening
area("low fill", (0.2, -1.9, 0.35), 2.0, 0.25, 6, MOON, 35)

# ---------- camera ----------
cam_data = bpy.data.cameras.new("camera")
cam_data.sensor_width = 36
cam_data.dof.use_dof = True
cam = bpy.data.objects.new("camera", cam_data)
scene.collection.objects.link(cam)
look = bpy.data.objects.new("look", None)
scene.collection.objects.link(look)
c = cam.constraints.new("TRACK_TO")
c.target, c.track_axis, c.up_axis = look, "TRACK_NEGATIVE_Z", "UP_Y"
cam_data.dof.focus_object = look
scene.camera = cam

# the move: (t, camera, look-at, monitor turn in degrees, lens mm, f-stop)
KEYS = [
    (0.00, (0.34, -2.45, 0.62), (0, 0, 0.40), 200, 60, 8),
    (0.20, (0.10, -2.10, 0.55), (0, 0, 0.42), 0, 60, 8),
    (0.30, (0.00, -1.55, 0.52), (0, 0, 0.47), 0, 65, 8),
    (0.42, (0.00, -0.80, 0.535), (0, 0, 0.535), 0, 70, 5.6),
    (0.48, (0.00, -0.76, 0.535), (0, 0, 0.535), 0, 70, 5.6),
    (0.57, (-0.13, -0.50, 0.565), (-0.13, 0, 0.565), 0, 70, 4),
    (0.71, (0.02, -0.50, 0.475), (0.02, 0, 0.475), 0, 70, 4),
    (0.85, (1.55, -1.75, 0.68), (0, 0.02, 0.33), 0, 60, 8),
    (1.00, (0.00, -2.25, 0.42), (0, 0, 0.40), 0, 60, 8),
]


def ease(u):
    return u * u * u * (u * (u * 6 - 15) + 10)  # smootherstep: each chapter starts and lands softly


def lerp(a, b, u):
    return tuple(x + (y - x) * u for x, y in zip(a, b)) if isinstance(a, tuple) else a + (b - a) * u


def pose(t):
    for k0, k1 in zip(KEYS, KEYS[1:]):
        if k0[0] <= t <= k1[0]:
            u = ease((t - k0[0]) / (k1[0] - k0[0]))
            return [lerp(a, b, u) for a, b in zip(k0[1:], k1[1:])]
    return list(KEYS[-1][1:])


def screen_state(t):
    """emission strength and which capture is on screen"""
    if t < 0.14:
        return 0.0, img_loader
    if t < 0.22:
        return 2.3 * ease((t - 0.14) / 0.08), img_loader
    if t < 0.47:
        return 2.3, img_loader
    if t < 0.50:  # the kernel takes over: a brief dip, then its text
        u = (t - 0.47) / 0.03
        return 2.3 * (1 - 0.8 * math.sin(math.pi * u)), (img_loader if u < 0.5 else img_kernel)
    return 2.3, img_kernel


def frame(i):
    t = i / max(FRAMES - 1, 1)
    cam_loc, look_loc, turn, lens, fstop = pose(t)
    cam.location, look.location = cam_loc, look_loc
    rig.rotation_euler = (0, 0, math.radians(turn))
    cam_data.lens, cam_data.dof.aperture_fstop = lens, fstop
    strength, img = screen_state(t)
    sp.inputs["Emission Strength"].default_value = strength
    tex.image = img
    scene.render.filepath = os.path.join(OUT, ("preview_%03d.png" if ONLY is not None else "frame_%03d.png") % i)
    bpy.ops.render.render(write_still=True)


if ONLY is not None:
    for k in ONLY.split(","):
        frame(int(k))
else:
    for i in range(FROM, FRAMES):
        frame(i)
