#!/usr/bin/env python3
"""Procedural rotoscope-style silhouette frames of a walking woman.

Original drawing for Matrix Dreams: a simple 3D body (stacked elliptical
cross-sections for head, hair, torso and skirt; sphere-swept capsules for
limbs; a few stations for each foot) is posed per frame and projected
orthographically at the frame's yaw.  Units: her height, y up, soles at 0.
"""
import json
import math
import os
import sys

import numpy as np

OUT_JSON = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "assets", "figure", "woman.json")
# Previews go here (contact sheets, GIFs); not part of the repository.
SCRATCH = os.environ.get("FIGURE_PREVIEW", os.path.join(__import__("tempfile").gettempdir(), "matrix-dreams-figure"))
os.makedirs(SCRATCH, exist_ok=True)

D = math.pi / 180.0

# ----------------------------------------------------------------- helpers


def catmull_rom(keys, n, closed=False):
    """keys: list of equal-length vectors (as lists). Returns n samples of a
    Catmull-Rom curve through them (open: from first to last)."""
    P = np.asarray(keys, dtype=float)
    m = len(P)
    if closed:
        idx = lambda i: i % m
        ts = np.linspace(0, m, n, endpoint=False)
    else:
        idx = lambda i: min(max(i, 0), m - 1)
        ts = np.linspace(0, m - 1, n)
    out = []
    for t in ts:
        i = int(math.floor(t))
        if not closed and i >= m - 1:
            i = m - 2
        u = t - i
        p0, p1, p2, p3 = P[idx(i - 1)], P[idx(i)], P[idx(i + 1)], P[idx(i + 2)]
        out.append(
            0.5
            * (
                2 * p1
                + (-p0 + p2) * u
                + (2 * p0 - 5 * p1 + 4 * p2 - p3) * u * u
                + (-p0 + 3 * p1 - 3 * p2 + p3) * u * u * u
            )
        )
    return np.array(out)


def periodic(keys):
    """keys: list of (t in [0,1), value). Returns f(t) periodic Catmull-Rom."""
    keys = sorted(keys)
    ts = np.array([k[0] for k in keys])
    vs = np.array([k[1] for k in keys])
    m = len(keys)

    def f(t):
        t = t % 1.0
        i = int(np.searchsorted(ts, t, side="right") - 1)
        t0, t1 = ts[i], ts[(i + 1) % m] + (1.0 if i + 1 >= m else 0.0)
        u = (t - t0) / (t1 - t0)
        p0, p1, p2, p3 = vs[(i - 1) % m], vs[i], vs[(i + 1) % m], vs[(i + 2) % m]
        return 0.5 * (
            2 * p1
            + (-p0 + p2) * u
            + (2 * p0 - 5 * p1 + 4 * p2 - p3) * u * u
            + (-p0 + 3 * p1 - 3 * p2 + p3) * u * u * u
        )

    return f


def rot_y(v, a):
    c, s = math.cos(a), math.sin(a)
    x, y, z = v
    return np.array([x * c + z * s, y, -x * s + z * c])


def rot_z(v, a):
    c, s = math.cos(a), math.sin(a)
    x, y, z = v
    return np.array([x * c - y * s, x * s + y * c, z])


def pitch_fwd(v, a):
    """Rotate about the x axis so that a hanging vector swings forward (+z)."""
    c, s = math.cos(a), math.sin(a)
    x, y, z = v
    return np.array([x, y * c + z * s, -y * s + z * c])


def unit(v):
    v = np.asarray(v, dtype=float)
    return v / np.linalg.norm(v)


def proj(p, yaw):
    """Orthographic screen position of local point p at body yaw."""
    return np.array([p[0] * math.cos(yaw) + p[2] * math.sin(yaw), p[1]])


def convex_hull(pts):
    pts = sorted(set((round(x, 6), round(y, 6)) for x, y in pts))
    if len(pts) <= 2:
        return pts

    def cross(o, a, b):
        return (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])

    lower = []
    for p in pts:
        while len(lower) >= 2 and cross(lower[-2], lower[-1], p) <= 0:
            lower.pop()
        lower.append(p)
    upper = []
    for p in reversed(pts):
        while len(upper) >= 2 and cross(upper[-2], upper[-1], p) <= 0:
            upper.pop()
        upper.append(p)
    return lower[:-1] + upper[:-1]


def circle_pts(c, r, n=20):
    return [(c[0] + r * math.cos(2 * math.pi * i / n), c[1] + r * math.sin(2 * math.pi * i / n)) for i in range(n)]


def capsule(p1, r1, p2, r2, yaw):
    """Sphere-swept segment -> exact screen outline: hull of two circles."""
    a, b = proj(p1, yaw), proj(p2, yaw)
    return convex_hull(circle_pts(a, r1) + circle_pts(b, r2))


def ellipse_pts(c, a, h, n=16):
    return [(c[0] + a * math.cos(2 * math.pi * i / n), c[1] + h * math.sin(2 * math.pi * i / n)) for i in range(n)]


def stack(stations, yaw, n=36):
    """Vertical body of horizontal elliptical cross-sections.

    stations: list of (y, a, b, cx, cz, dyaw) from bottom to top. a along
    her left, b along her forward. Returns one simple polygon (left side up,
    right side down)."""
    S = catmull_rom([list(s) for s in stations], n)
    left, right = [], []
    for y, a, b, cx, cz, dy in S:
        th = yaw + dy
        a, b = max(a, 1e-4), max(b, 1e-4)
        xc = cx * math.cos(th) + cz * math.sin(th)
        w = math.sqrt((a * math.cos(th)) ** 2 + (b * math.sin(th)) ** 2)
        left.append((xc - w, y))
        right.append((xc + w, y))
    return left + right[::-1]


# ------------------------------------------------------------- the figure

# Proportions (height units). 7.5 heads: head 0.1333.
HEAD_TOP = 1.0
CHIN = 0.8667
SHOULDER_Y = 0.785
SHOULDER_X = 0.094
HIP_Y = 0.50
HIP_X = 0.048
L_UPPER_ARM = 0.180
L_FOREARM = 0.155
L_THIGH = 0.235
L_SHIN = 0.220
HEM_Y = 0.285


def default_pose():
    return dict(
        yaw=0.0,
        head_yaw=0.0,  # extra yaw of head (and hair)
        head_roll=0.0,  # tilt, + = top of head toward her left
        head_shift=0.0,
        pelvis_shift=0.0,
        pelvis_yaw=0.0,
        pelvis_roll=0.0,  # + = her left hip up
        shoulder_shift=0.0,
        shoulder_yaw=0.0,
        shoulder_roll=0.0,
        breath=0.0,
        hem_sway=0.0,
        hem_flare=0.0,
        legs={
            s: dict(hip_pitch=0.0, abduct=3.0, knee=0.0, foot_pitch=0.0) for s in (-1, 1)
        },
        arms={
            s: dict(mode="fk", pitch=0.0, abduct=7.0, flex=8.0, inward=0.0, wrist=None, hint=None, hand_dir=None)
            for s in (-1, 1)
        },
    )


def pelvis_frame(P):
    def xf(v):
        v = rot_z(v, P["pelvis_roll"] * D)
        v = rot_y(v, P["pelvis_yaw"] * D)
        return v + np.array([P["pelvis_shift"], HIP_Y, 0.0])

    return xf


def shoulder_frame(P):
    def xf(v):
        v = rot_z(v, P["shoulder_roll"] * D)
        v = rot_y(v, P["shoulder_yaw"] * D)
        return v + np.array([P["shoulder_shift"], SHOULDER_Y + P["breath"], 0.0])

    return xf


def leg_polys(P, s, yaw):
    """Legs. s=+1 her left (+x), -1 her right."""
    L = P["legs"][s]
    H = pelvis_frame(P)(np.array([s * HIP_X, 0.0, 0.0]))
    ab = s * L["abduct"] * D
    d1 = rot_z(pitch_fwd(np.array([0.0, -1.0, 0.0]), L["hip_pitch"] * D), ab)
    K = H + L_THIGH * d1
    d2 = rot_z(pitch_fwd(np.array([0.0, -1.0, 0.0]), (L["hip_pitch"] - L["knee"]) * D), ab)
    A = K + L_SHIN * d2
    polys = []
    # thigh: hip -> knee, with a fuller top
    polys.append(capsule(H + 0.02 * d1, 0.068, H + 0.12 * d1, 0.058, yaw))
    polys.append(capsule(H + 0.10 * d1, 0.058, K, 0.040, yaw))
    # knee, calf, ankle
    calf = K + 0.075 * d2
    polys.append(capsule(K - 0.005 * d1, 0.037, calf, 0.045, yaw))
    polys.append(capsule(calf, 0.045, K + 0.15 * d2, 0.031, yaw))
    polys.append(capsule(K + 0.15 * d2, 0.031, A, 0.021, yaw))
    # foot: stations along its length (z fwd), ellipses a (width) x h (height)
    fp = L["foot_pitch"] * D
    foot_st = [
        (-0.036, -0.030, 0.015, 0.020),
        (-0.016, -0.027, 0.018, 0.024),
        (0.010, -0.027, 0.018, 0.027),
        (0.040, -0.033, 0.012, 0.031),
        (0.075, -0.038, 0.007, 0.030),
        (0.108, -0.041, 0.004, 0.020),
    ]
    pts = []
    th = yaw
    for z, cy, h, a in foot_st:
        loc = pitch_fwd(np.array([0.0, cy, z]), -fp)  # positive pitch = toes up
        c = proj(A + loc, th)
        pts += ellipse_pts(c, a * abs(math.cos(th)) + 0.004, h)
    # heel / ankle bulge
    pts += circle_pts(proj(A + np.array([0.0, -0.012, -0.010]), th), 0.020)
    polys.append(convex_hull(pts))
    return polys, A


def arm_polys(P, s, yaw):
    Aa = P["arms"][s]
    S = shoulder_frame(P)(np.array([s * SHOULDER_X, 0.0, 0.0]))
    if Aa["mode"] == "fk":
        d1 = rot_z(pitch_fwd(np.array([0.0, -1.0, 0.0]), Aa["pitch"] * D), s * Aa["abduct"] * D)
        E = S + L_UPPER_ARM * d1
        d2 = rot_z(
            pitch_fwd(np.array([0.0, -1.0, 0.0]), (Aa["pitch"] + Aa["flex"]) * D),
            s * (Aa["abduct"] - Aa["inward"]) * D,
        )
        W = E + L_FOREARM * d2
    else:
        W = np.asarray(Aa["wrist"], dtype=float)
        hint = unit(Aa["hint"])
        v = W - S
        d = np.linalg.norm(v)
        dmax = L_UPPER_ARM + L_FOREARM - 0.004
        if d > dmax:
            W = S + v * (dmax / d)
            v = W - S
            d = dmax
        ax = v / d
        a = (L_UPPER_ARM**2 - L_FOREARM**2 + d * d) / (2 * d)
        h = math.sqrt(max(L_UPPER_ARM**2 - a * a, 0.0))
        perp = hint - np.dot(hint, ax) * ax
        perp = unit(perp) if np.linalg.norm(perp) > 1e-6 else np.array([s, 0.0, 0.0])
        E = S + a * ax + h * perp
        d2 = unit(W - E)
    hd = unit(Aa["hand_dir"]) if Aa["hand_dir"] is not None else d2
    polys = [
        capsule(S, 0.031, S + 0.09 * (E - S) / L_UPPER_ARM, 0.028, yaw),
        capsule(S + 0.08 * (E - S) / L_UPPER_ARM, 0.028, E, 0.023, yaw),
        capsule(E, 0.023, E + 0.06 * d2, 0.024, yaw),
        capsule(E + 0.06 * d2, 0.024, W, 0.017, yaw),
        capsule(W, 0.017, W + 0.05 * hd, 0.020, yaw),
        capsule(W + 0.045 * hd, 0.019, W + 0.095 * hd, 0.011, yaw),
    ]
    # How far toward the viewer the arm is (forearm and hand), for cutting
    # the dress where the arm passes in front of it.
    mid = (E + W) / 2.0
    depth = -mid[0] * math.sin(yaw) + mid[2] * math.cos(yaw)
    return polys, depth


def torso_polys(P, yaw):
    ps, ss, hs = P["pelvis_shift"], P["shoulder_shift"], P["head_shift"]
    py, sy = P["pelvis_yaw"], P["shoulder_yaw"]
    br = P["breath"]

    def mix(y):
        """lateral shift and yaw of the torso at height y"""
        if y <= HIP_Y:
            return ps, py
        if y >= SHOULDER_Y:
            t = min((y - SHOULDER_Y) / (0.84 - SHOULDER_Y), 1.0)
            return ss + (hs - ss) * t, sy
        t = (y - HIP_Y) / (SHOULDER_Y - HIP_Y)
        t = t * t * (3 - 2 * t)
        return ps + (ss - ps) * t, py + (sy - py) * t

    # (y, a, b, cz)
    body = [
        (0.44, 0.094, 0.062, -0.012),
        (0.50, 0.100, 0.066, -0.015),
        (0.55, 0.090, 0.060, -0.012),
        (0.59, 0.075, 0.053, -0.006),
        (0.625, 0.068, 0.050, -0.003),
        (0.66, 0.072, 0.052, 0.000),
        (0.70, 0.073, 0.055, 0.003),
        (0.74, 0.079, 0.066 + br * 0.6, 0.012 + br * 0.5),
        (0.765, 0.082, 0.060, 0.004),
        (0.785, 0.086, 0.052, -0.002),
        (0.80, 0.089, 0.047, -0.004),
        (0.812, 0.087, 0.042, -0.004),
        (0.822, 0.075, 0.038, -0.004),
        (0.832, 0.058, 0.034, -0.003),
        (0.842, 0.040, 0.031, -0.003),
        (0.850, 0.028, 0.029, -0.003),
    ]
    st = []
    for y, a, b, cz in body:
        sh, dy = mix(y)
        yy = y + (br if y > 0.7 else 0.0)
        st.append((yy, a, b, sh, cz, dy * D))
    polys = [stack(st, yaw, 44)]

    # skirt: waist to hem
    sway, flare = P["hem_sway"], P["hem_flare"]
    # Fitted to the hips and down to the knee, a touch narrower at the hem
    # (a fitted cocktail dress, not a flared skirt).
    skirt = SKIRT
    st = []
    for y, a, b, cz in skirt:
        t = max(0.0, (0.62 - y) / (0.62 - HEM_Y))
        sh, dy = mix(min(y, 0.6))
        sh = ps + (sh - ps) * 0.5 + sway * t * t
        st.append((y, a * (1 + flare * t * t), b * (1 + flare * t * t), sh, cz, dy * D))
    polys.append(stack(st, yaw, 40))
    return polys


SKIRT = [
    (HEM_Y, 0.090, 0.068, 0.000),
    (HEM_Y + 0.006, 0.095, 0.071, 0.000),
    (0.33, 0.097, 0.072, -0.003),
    (0.39, 0.100, 0.072, -0.008),
    (0.45, 0.103, 0.070, -0.012),
    (0.50, 0.102, 0.067, -0.015),
    (0.54, 0.094, 0.062, -0.012),
    (0.58, 0.079, 0.055, -0.007),
    (0.61, 0.071, 0.051, -0.004),
    (0.635, 0.070, 0.051, -0.002),
]


def head_polys(P, yaw):
    hy = yaw + P["head_yaw"] * D
    roll = P["head_roll"] * D
    hs = P["head_shift"]
    base_y = 0.845

    def tilt(y):
        return hs + (y - base_y) * math.tan(roll)

    # neck
    neck_bot = np.array([hs, 0.80, 0.0])
    neck_top = np.array([tilt(0.885), 0.885, 0.012])
    polys = [capsule(neck_bot, 0.024, neck_top, 0.022, hy)]
    # head
    head = [
        (0.8667, 0.012, 0.014, 0.030),
        (0.878, 0.030, 0.032, 0.018),
        (0.895, 0.040, 0.046, 0.008),
        (0.925, 0.046, 0.055, -0.002),
        (0.955, 0.047, 0.057, -0.005),
        (0.980, 0.041, 0.050, -0.006),
        (0.995, 0.026, 0.034, -0.006),
        (1.000, 0.008, 0.012, -0.006),
    ]
    polys.append(stack([(y, a, b, tilt(y), cz, 0.0) for y, a, b, cz in head], hy, 36))
    # hair cap (sits on the skull, a touch fuller)
    cap = [
        (0.880, 0.052, 0.062, -0.012),
        (0.905, 0.058, 0.068, -0.012),
        (0.940, 0.057, 0.067, -0.010),
        (0.975, 0.049, 0.058, -0.009),
        (0.998, 0.034, 0.042, -0.008),
        (1.008, 0.018, 0.022, -0.008),
    ]
    polys.append(stack([(y, a, b, tilt(y), cz, 0.0) for y, a, b, cz in cap], hy, 30))
    # back mass of hair (behind the neck) down to the shoulders
    back = [
        (0.785, 0.044, 0.026, -0.040),
        (0.81, 0.056, 0.032, -0.044),
        (0.85, 0.060, 0.036, -0.046),
        (0.89, 0.058, 0.040, -0.038),
        (0.91, 0.050, 0.040, -0.030),
    ]
    polys.append(stack([(y, a, b, tilt(y), cz, 0.0) for y, a, b, cz in back], hy, 24))
    # side strands
    for s in (-1, 1):
        top = np.array([tilt(0.91) + s * 0.048, 0.91, -0.015])
        mid = np.array([tilt(0.85) + s * 0.060, 0.85, -0.028])
        tip = np.array([tilt(0.79) + s * 0.056, 0.79, -0.032])
        polys.append(capsule(top, 0.024, mid, 0.022, hy))
        polys.append(capsule(mid, 0.022, tip, 0.014, hy))
    return polys


def dress_layer(P):
    """The dress: fill polygons and the polygons cut out of it (an arm or
    hair in front). A fitted, sleeveless halter dress: the skirt to the
    knee, the bodice to the bust, a front panel narrowing up to a strap
    around the neck (shoulders bare); from behind it stops low on the back
    and only the neck strap shows."""
    yaw = P["yaw"] * D
    ps, ss, hs = P["pelvis_shift"], P["shoulder_shift"], P["head_shift"]
    py, sy = P["pelvis_yaw"], P["shoulder_yaw"]
    br = P["breath"]
    facing = math.cos(yaw)

    def mix(y):
        if y <= HIP_Y:
            return ps, py
        t = min((y - HIP_Y) / (SHOULDER_Y - HIP_Y), 1.0)
        t = t * t * (3 - 2 * t)
        return ps + (ss - ps) * t, py + (sy - py) * t

    fill = []
    # Skirt, as the body's.
    sway, flare = P["hem_sway"], P["hem_flare"]
    st = []
    for y, a, b, cz in SKIRT:
        t = max(0.0, (0.62 - y) / (0.62 - HEM_Y))
        sh, dy = mix(min(y, 0.6))
        sh = ps + (sh - ps) * 0.5 + sway * t * t
        st.append((y, a * (1 + flare * t * t), b * (1 + flare * t * t), sh, cz, dy * D))
    fill.append(stack(st, yaw, 40))
    # Bodice: the torso from the hips to the bust (a touch proud of the
    # body so it covers it); from behind, to the low back only.
    top = 0.765 if facing > -0.3 else 0.70
    bodice = [
        (0.44, 0.096, 0.064, -0.012),
        (0.50, 0.102, 0.068, -0.015),
        (0.55, 0.092, 0.062, -0.012),
        (0.59, 0.077, 0.055, -0.006),
        (0.625, 0.070, 0.052, -0.003),
        (0.66, 0.074, 0.054, 0.000),
        (0.70, 0.075, 0.057, 0.003),
        (0.74, 0.081, 0.068 + br * 0.6, 0.012 + br * 0.5),
        (0.765, 0.080, 0.061, 0.006),
    ]
    st = []
    for y, a, b, cz in bodice:
        if y > top + 1e-6:
            break
        sh, dy = mix(y)
        st.append((y + (br if y > 0.7 else 0.0), a, b, sh, cz, dy * D))
    if len(st) >= 4:
        fill.append(stack(st, yaw, 30))
    if facing > -0.3:
        # The halter's front panel, narrowing from the bust to the neck.
        panel = [
            (0.75, 0.074, 0.040, 0.030),
            (0.775, 0.058, 0.034, 0.034),
            (0.80, 0.040, 0.028, 0.030),
            (0.82, 0.028, 0.024, 0.024),
            (0.838, 0.024, 0.022, 0.016),
        ]
        st = []
        for y, a, b, cz in panel:
            sh, dy = mix(min(y, SHOULDER_Y))
            st.append((y, a, b, sh + (hs - sh) * max(0.0, (y - 0.8) / 0.04), cz, dy * D))
        fill.append(stack(st, yaw, 20))
    # The strap around the neck.
    fill.append(capsule(np.array([hs - 0.024, 0.834, 0.0]), 0.008, np.array([hs + 0.024, 0.834, 0.0]), 0.008, yaw))
    # Cut: arms in front of the dress; from behind, the hair over the back.
    cut = []
    for s in (-1, 1):
        polys, depth = arm_polys(P, s, yaw)
        if depth > 0.02:
            cut += polys
    if facing < 0.0:
        cut += head_polys(P, yaw)[3:4]
    return fill, cut


def frame_polys(P, with_dress=False):
    yaw = P["yaw"] * D
    polys = []
    polys += head_polys(P, yaw)
    polys += torso_polys(P, yaw)
    ankles = []
    for s in (-1, 1):
        lp, A = leg_polys(P, s, yaw)
        polys += lp
    for s in (-1, 1):
        polys += arm_polys(P, s, yaw)[0]
    # ground: the lowest point of any foot touches y = 0
    ymin = min(y for poly in polys for _, y in poly)
    polys = [[(x, y - ymin) for x, y in poly] for poly in polys]
    # snap near-ground points exactly to 0
    polys = [[(x, 0.0 if y < 0.0015 else y) for x, y in poly] for poly in polys]
    if not with_dress:
        return polys
    fill, cut = dress_layer(P)
    lift = lambda layer: [[(x, max(y - ymin, 0.0)) for x, y in poly] for poly in layer]
    return polys, {"fill": lift(fill), "cut": lift(cut)}


# ------------------------------------------------------------------ gait

hip_f = periodic([(0.0, 26), (0.12, 18), (0.3, 2), (0.5, -17), (0.6, -10), (0.7, 8), (0.8, 20), (0.9, 26)])
knee_f = periodic([(0.0, 5), (0.12, 16), (0.3, 5), (0.45, 20), (0.55, 42), (0.66, 60), (0.8, 30), (0.92, 8)])
foot_f = periodic([(0.0, 14), (0.1, 0), (0.35, 0), (0.5, -32), (0.6, -14), (0.72, 2), (0.9, 12)])


def walk_pose(phase, yaw_deg):
    """phase in [0,1): 0 = her right foot contact."""
    P = default_pose()
    P["yaw"] = yaw_deg
    ph = phase * 2 * math.pi
    # her right leg at phase, left leg half a cycle later
    for s, off in ((-1, 0.0), (1, 0.5)):
        t = (phase + off) % 1.0
        L = P["legs"][s]
        L["hip_pitch"] = hip_f(t)
        L["knee"] = knee_f(t)
        L["foot_pitch"] = foot_f(t)
        # swing leg drifts toward the centre line
        swing = max(0.0, math.sin((t - 0.5) * 2 * math.pi)) if t > 0.5 else 0.0
        L["abduct"] = -3.0 - 3.5 * swing
    # pelvis over the stance leg: right stance during phase 0..0.5
    sway = math.sin(ph)
    P["pelvis_shift"] = -0.020 * sway
    P["pelvis_roll"] = -3.5 * sway
    P["pelvis_yaw"] = 6.0 * math.cos(ph)
    P["shoulder_shift"] = -0.010 * sway
    P["shoulder_roll"] = 1.5 * sway
    P["shoulder_yaw"] = -7.0 * math.cos(ph)
    P["head_shift"] = -0.006 * sway
    P["head_roll"] = 1.0 * sway
    # A fitted skirt barely sways (a slightly gathered finish).
    P["hem_sway"] = 0.008 * math.sin(ph - 0.35 * math.pi)
    P["hem_flare"] = 0.01 * abs(math.cos(ph))
    # arms: her right arm forward when her left leg is forward (phase 0.5)
    for s, sign in ((-1, -1.0), (1, 1.0)):
        A = P["arms"][s]
        fwd = sign * math.cos(ph)  # +1 = forward
        A["pitch"] = 20.0 * fwd - 4.0
        A["flex"] = 14.0 + 14.0 * max(0.0, fwd)
        A["abduct"] = 8.5
        A["inward"] = 4.0 * max(0.0, fwd)
    return P


def stand_pose(yaw_deg=0.0, head_lead=0.0):
    P = default_pose()
    P["yaw"] = yaw_deg
    P["head_yaw"] = head_lead
    for s in (-1, 1):
        P["legs"][s].update(hip_pitch=1.0, abduct=3.0, knee=2.0, foot_pitch=0.0)
        P["arms"][s].update(mode="fk", pitch=-3.0, abduct=9.5, flex=8.0, inward=0.0)
    return P


def smooth(t):
    return t * t * (3 - 2 * t)


def hip_pose(t, idle=0.0):
    """t: 0 relaxed .. 1 right hand on right hip. idle: phase in [0,1)."""
    P = stand_pose()
    e = smooth(t)
    ip = idle * 2 * math.pi
    breath = 0.004 * math.sin(ip) * (1 if idle else 0)
    wobble = math.sin(ip + 1.0) * (1 if idle else 0)
    P["breath"] = breath
    P["pelvis_shift"] = -0.024 * e + 0.003 * wobble
    P["pelvis_roll"] = -3.5 * e + 0.5 * wobble
    P["shoulder_shift"] = -0.006 * e + 0.0015 * wobble
    P["shoulder_roll"] = 3.0 * e - 0.4 * wobble
    P["head_shift"] = -0.004 * e + 0.001 * wobble
    P["head_roll"] = -3.0 * e + 1.5 * math.sin(ip + 2.0) * (1 if idle else 0)
    P["head_yaw"] = 4.0 * math.sin(ip + 2.5) * (1 if idle else 0)
    P["pelvis_yaw"] = 4.0 * e
    P["shoulder_yaw"] = -3.0 * e
    # weight on her right leg (straight, foot under her), left leg relaxed
    P["legs"][-1].update(hip_pitch=0.5, abduct=-4.0 * e + 3.0 * (1 - e), knee=1.0, foot_pitch=0.0)
    P["legs"][1].update(
        hip_pitch=1.0 + 9.0 * e,
        abduct=3.0 + 4.0 * e,
        knee=2.0 + 14.0 * e - 1.5 * wobble,
        foot_pitch=-6.0 * e,
    )
    # right arm to the hip
    S = shoulder_frame(P)(np.array([-SHOULDER_X, 0.0, 0.0]))
    hang = S + np.array([-0.028, -0.325, -0.02])
    hip = pelvis_frame(P)(np.array([-0.095, 0.075, 0.012]))
    W = hang + (hip - hang) * e + np.array([-0.06, 0.0, -0.01]) * math.sin(math.pi * e)
    A = P["arms"][-1]
    A["mode"] = "ik"
    A["wrist"] = W
    A["hint"] = np.array([-1.0, -0.1, -0.45 - 0.2 * e])
    hand_hang = unit(np.array([-0.05, -1.0, 0.1]))
    hand_hip = unit(np.array([0.55, -0.35, 0.75]))
    A["hand_dir"] = unit(hand_hang * (1 - e) + hand_hip * e)
    # left arm hangs, a little more relaxed
    P["arms"][1].update(mode="fk", pitch=-4.0 + 1.0 * wobble, abduct=10.0 + 1.5 * e, flex=9.0, inward=0.0)
    return P


def build_poses():
    """The pose of every frame, by set."""
    poses = {}
    poses["walk_front"] = [walk_pose(k / 8.0, 0.0) for k in range(8)]
    poses["walk_back"] = [walk_pose(k / 8.0, 180.0) for k in range(8)]
    poses["turn"] = [stand_pose(30.0 * k, 12.0 * math.sin(math.pi * k / 6.0)) for k in range(7)]
    poses["hip_in"] = [hip_pose(k / 3.0) for k in range(4)]
    poses["idle_hip"] = [hip_pose(1.0, idle=k / 4.0 if k else 0.0) for k in range(4)]
    return poses


def build_sets():
    """The body's frames by set."""
    return {name: [frame_polys(P) for P in ps] for name, ps in build_poses().items()}


def build_dress():
    """The dress's frames (fill and cut) by set, matching `build_sets`."""
    return {name: [frame_polys(P, True)[1] for P in ps] for name, ps in build_poses().items()}


def render_dress(sets, dress):
    """A colour contact sheet: body white, dress red."""
    from PIL import Image, ImageDraw

    W, H, scale, pad_y = 200, 300, 265.0, 10
    maxn = max(len(f) for f in sets.values())
    sheet = Image.new("RGB", (W * maxn, H * len(sets)), (20, 20, 20))
    for row, name in enumerate(sets):
        for col, (frame, dr_) in enumerate(zip(sets[name], dress[name])):
            img = Image.new("RGB", (W, H), (0, 0, 0))
            d = ImageDraw.Draw(img)
            pts = lambda poly: [(W / 2 + x * scale, H - pad_y - y * scale) for x, y in poly]
            for poly in frame:
                d.polygon(pts(poly), fill=(230, 230, 230))
            for poly in dr_["fill"]:
                d.polygon(pts(poly), fill=(210, 30, 30))
            for poly in dr_["cut"]:
                d.polygon(pts(poly), fill=(230, 230, 230))
            sheet.paste(img, (col * W, row * H))
    sheet.save(os.path.join(SCRATCH, "dress_sheet.png"))


# ------------------------------------------------------------------ checks


def seg_intersect(p1, p2, p3, p4):
    def cross(a, b):
        return a[0] * b[1] - a[1] * b[0]

    r = (p2[0] - p1[0], p2[1] - p1[1])
    s = (p4[0] - p3[0], p4[1] - p3[1])
    den = cross(r, s)
    if abs(den) < 1e-14:
        return False
    qp = (p3[0] - p1[0], p3[1] - p1[1])
    t = cross(qp, s) / den
    u = cross(qp, r) / den
    return 1e-9 < t < 1 - 1e-9 and 1e-9 < u < 1 - 1e-9


def poly_area(poly):
    a = 0.0
    n = len(poly)
    for i in range(n):
        x1, y1 = poly[i]
        x2, y2 = poly[(i + 1) % n]
        a += x1 * y2 - x2 * y1
    return a / 2


def check_sets(sets):
    problems = []
    for name, frames in sets.items():
        for fi, frame in enumerate(frames):
            for pi, poly in enumerate(frame):
                n = len(poly)
                if n < 8:
                    problems.append(f"{name}[{fi}] poly {pi}: only {n} points")
                if abs(poly_area(poly)) < 1e-5:
                    problems.append(f"{name}[{fi}] poly {pi}: degenerate area")
                for i in range(n):
                    for j in range(i + 2, n):
                        if i == 0 and j == n - 1:
                            continue
                        if seg_intersect(poly[i], poly[(i + 1) % n], poly[j], poly[(j + 1) % n]):
                            problems.append(f"{name}[{fi}] poly {pi}: self-intersection at edges {i},{j}")
                            break
            ys = [y for poly in frame for _, y in poly]
            xs = [x for poly in frame for x, _ in poly]
            if min(ys) < -1e-6 or min(ys) > 1e-3:
                problems.append(f"{name}[{fi}]: ground at {min(ys):.4f}")
            if max(ys) < 0.99 or max(ys) > 1.03:
                problems.append(f"{name}[{fi}]: top at {max(ys):.4f}")
            if max(abs(min(xs)), abs(max(xs))) > 0.36:
                problems.append(f"{name}[{fi}]: x range {min(xs):.3f}..{max(xs):.3f}")
    return problems


# ----------------------------------------------------------------- render


def render(sets):
    from PIL import Image, ImageDraw

    W, H = 200, 300
    scale = 265.0
    pad_y = 10

    def frame_img(frame, color=255):
        img = Image.new("L", (W, H), 0)
        dr = ImageDraw.Draw(img)
        for poly in frame:
            pts = [(W / 2 + x * scale, H - pad_y - y * scale) for x, y in poly]
            dr.polygon(pts, fill=color)
        return img

    maxn = max(len(f) for f in sets.values())
    sheet = Image.new("L", (W * maxn, H * len(sets)), 20)
    for row, (name, frames) in enumerate(sets.items()):
        for col, frame in enumerate(frames):
            sheet.paste(frame_img(frame), (col * W, row * H))
        d = ImageDraw.Draw(sheet)
        d.text((4, row * H + 4), name, fill=160)
        for col in range(len(frames)):
            d.text((col * W + 4, row * H + 16), str(col), fill=120)
        # guide lines: head top, chin, waist, hips, knee, ground
        for yy in (1.0, CHIN, 0.62, 0.50, 0.265, 0.0):
            py = row * H + H - pad_y - yy * scale
            for xx in range(0, W * maxn, 6):
                sheet.putpixel((xx, int(py)), 70)
    sheet.save(os.path.join(SCRATCH, "sheet.png"))
    # bigger single frames for close looks
    for name in sets:
        frames = sets[name]
        big = Image.new("L", (400 * len(frames), 600), 0)
        for col, frame in enumerate(frames):
            img = Image.new("L", (400, 600), 0)
            dr = ImageDraw.Draw(img)
            for poly in frame:
                pts = [(200 + x * 530, 600 - 20 - y * 530) for x, y in poly]
                dr.polygon(pts, fill=255)
            big.paste(img, (col * 400, 0))
        big.save(os.path.join(SCRATCH, f"big_{name}.png"))
        # gif
        gif_frames = []
        for frame in frames:
            img = frame_img(frame).resize((W * 2, H * 2), Image.NEAREST)
            gif_frames.append(img.convert("P"))
        dur = 140 if name.startswith("walk") else 220
        gif_frames[0].save(
            os.path.join(SCRATCH, f"{name}.gif"), save_all=True, append_images=gif_frames[1:], duration=dur, loop=0
        )


def main():
    sets = build_sets()
    dress = build_dress()
    probs = check_sets(sets)
    for p in probs[:40]:
        print("PROBLEM:", p)
    print(f"{len(probs)} problems")
    out = {
        "units": "height",
        "y_up": True,
        "sets": {
            name: [[[[round(float(x), 4), round(float(y), 4)] for x, y in poly] for poly in frame] for frame in frames]
            for name, frames in sets.items()
        },
        # The dress per frame: polygons to fill, and polygons cut out of
        # it again (an arm or hair in front of it).
        "dress": {
            name: [
                {
                    k: [[[round(float(x), 4), round(float(y), 4)] for x, y in poly] for poly in layer[k]]
                    for k in ("fill", "cut")
                }
                for layer in frames
            ]
            for name, frames in dress.items()
        },
    }
    if "--write" in sys.argv:
        with open(OUT_JSON, "w") as f:
            json.dump(out, f, separators=(",", ":"))
        print("wrote", OUT_JSON, os.path.getsize(OUT_JSON), "bytes")
    render(sets)
    render_dress(sets, dress)
    for name, frames in sets.items():
        print(name, len(frames), "frames,", sum(len(f) for f in frames) // len(frames), "polys/frame")


if __name__ == "__main__":
    main()
